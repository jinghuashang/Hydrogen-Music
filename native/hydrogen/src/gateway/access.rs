use super::{Api, Failure, BUSY, FORBIDDEN};
use axum::{
    extract::{connect_info::Connected, ConnectInfo, Request, State},
    http::{header, uri::Authority, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    serve::IncomingStream,
};
use base64::prelude::{Engine as _, BASE64_STANDARD};
use std::{
    collections::HashMap,
    env,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::Instant,
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

#[derive(Clone)]
pub(super) struct Connection {
    pub(super) local: Option<SocketAddr>,
    pub(super) peer: IpAddr,
}

impl Connected<IncomingStream<'_, TcpListener>> for Connection {
    fn connect_info(stream: IncomingStream<'_, TcpListener>) -> Self {
        Self {
            local: stream.io().local_addr().ok(),
            peer: stream.remote_addr().ip(),
        }
    }
}

pub(super) struct Access {
    basic: Option<Vec<u8>>,
    public_host: Option<Authority>,
    limits: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

fn variable(key: &str) -> crate::Result<Option<String>> {
    match env::var(key) {
        Ok(s) => Ok(Some(s).filter(|s| !s.is_empty())),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(format!("{key} 必须为 UTF-8")),
    }
}

impl Access {
    pub(super) fn from_env(addr: SocketAddr) -> crate::Result<Self> {
        Self::new(
            addr,
            variable("HYDROGEN_WEB_USER")?
                .as_deref()
                .unwrap_or("hydrogen"),
            variable("HYDROGEN_WEB_PASSWORD")?,
            variable("HYDROGEN_WEB_HOST")?,
        )
    }

    pub(super) fn new(
        addr: SocketAddr,
        user: &str,
        password: Option<String>,
        host: Option<String>,
    ) -> crate::Result<Self> {
        let password = password.filter(|s| !s.is_empty());
        if (!addr.ip().is_loopback() || host.is_some()) && password.is_none() {
            return Err("非回环地址或反向代理必须设置 HYDROGEN_WEB_PASSWORD".into());
        }
        if user.is_empty() || user.contains(':') || user.chars().any(char::is_control) {
            return Err("无效的 HYDROGEN_WEB_USER".into());
        }
        let public_host = host
            .map(|s| {
                s.parse::<Authority>()
                    .ok()
                    .filter(|h| {
                        !h.host().is_empty() && !s.contains(['@', '*', '%']) && !s.ends_with(':')
                    })
                    .ok_or("HYDROGEN_WEB_HOST 应为 host[:port]")
            })
            .transpose()?;
        Ok(Self {
            basic: password.map(|p| format!("{user}:{p}").into_bytes()),
            public_host,
            limits: Mutex::default(),
        })
    }

    pub(super) fn authenticated(&self) -> bool {
        self.basic.is_some()
    }

    fn check(&self, req: &Request) -> Api<()> {
        let ConnectInfo(connection) = req
            .extensions()
            .get::<ConnectInfo<Connection>>()
            .ok_or(FORBIDDEN)?;
        let local = connection.local.ok_or(FORBIDDEN)?;
        let headers = req.headers();
        let host = single(headers, "host")?.ok_or(FORBIDDEN)?;
        let external = self
            .public_host
            .as_ref()
            .is_some_and(|h| h.as_str().eq_ignore_ascii_case(host));
        // Compare to the socket's actual destination, including on wildcard binds.
        if !external {
            let authority = host.parse::<Authority>().map_err(|_| FORBIDDEN)?;
            let hostname = authority.host();
            let ip = hostname
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<IpAddr>();
            let valid_host = ip == Ok(local.ip())
                || (local.ip().is_loopback() && hostname.eq_ignore_ascii_case("localhost"));
            let expected = if local.port() == 80 && authority.port().is_none() {
                hostname.len()
            } else {
                hostname.len() + 1 + local.port().to_string().len()
            };
            if !valid_host
                || host.len() != expected
                || authority.port_u16().unwrap_or(80) != local.port()
            {
                return Err(FORBIDDEN);
            }
        }
        if req
            .uri()
            .authority()
            .is_some_and(|a| !host.eq_ignore_ascii_case(a.as_str()))
        {
            return Err(FORBIDDEN);
        }
        if let Some(origin) = single(headers, "origin")? {
            let authority = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://").filter(|_| external));
            if !authority.is_some_and(|h| host.eq_ignore_ascii_case(h)) {
                return Err(FORBIDDEN);
            }
        }
        if !matches!(
            single(headers, "sec-fetch-site")?,
            None | Some("same-origin" | "none")
        ) {
            return Err(FORBIDDEN);
        }
        self.limit(connection.peer)?;
        if let Some(expected) = &self.basic {
            let valid = single(headers, "authorization")?
                .and_then(|s| s.split_once(' '))
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("basic"))
                .and_then(|(_, value)| BASE64_STANDARD.decode(value).ok())
                .is_some_and(|actual| bool::from(expected.as_slice().ct_eq(actual.as_slice())));
            if !valid {
                return Err(Failure(StatusCode::UNAUTHORIZED, "unauthorized"));
            }
        }
        Ok(())
    }

    fn limit(&self, ip: IpAddr) -> Api<()> {
        let mut clients = self.limits.lock().map_err(|_| BUSY)?;
        if clients.len() >= 4096 && !clients.contains_key(&ip) {
            clients.retain(|_, (start, _)| start.elapsed().as_secs() < 60);
            if clients.len() >= 4096 {
                return Err(BUSY);
            }
        }
        let entry = clients.entry(ip).or_insert_with(|| (Instant::now(), 0));
        if entry.0.elapsed().as_secs() >= 60 {
            *entry = (Instant::now(), 0);
        }
        if entry.1 >= 300 {
            return Err(BUSY);
        }
        entry.1 += 1;
        Ok(())
    }
}

fn single<'a>(headers: &'a HeaderMap, key: &'static str) -> Api<Option<&'a str>> {
    let mut values = headers.get_all(key).iter();
    let value = values
        .next()
        .map(HeaderValue::to_str)
        .transpose()
        .map_err(|_| FORBIDDEN)?;
    if values.next().is_some() {
        return Err(FORBIDDEN);
    }
    Ok(value)
}

pub(super) async fn guard(State(access): State<Arc<Access>>, req: Request, next: Next) -> Response {
    let mut response = match access.check(&req) {
        Ok(()) => next.run(req).await,
        Err(error) => error.into_response(),
    };
    if response.status() == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"Hydrogen Music\", charset=\"UTF-8\""),
        );
    }
    let headers = response.headers_mut();
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}
