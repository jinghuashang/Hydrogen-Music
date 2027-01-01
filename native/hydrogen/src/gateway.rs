//! Native gateway and the legacy Web client's JSON/SSE bridge.
mod access;
mod downloads;
mod local;
mod ncm;
mod store;
#[cfg(test)]
mod tests;
mod video;

use crate::provider::Provider;
use access::{Access, Connection};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    middleware,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{convert::Infallible, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::{
    net::TcpListener,
    sync::{broadcast, Semaphore},
};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};
use tower_http::services::ServeDir;

pub async fn serve(
    addr: SocketAddr,
    data_dir: PathBuf,
    web_dir: Option<PathBuf>,
) -> crate::Result<()> {
    let access = Access::from_env(addr)?;
    let music = std::env::var_os("HYDROGEN_MUSIC_DIR").map(PathBuf::from);
    let app = router(data_dir, web_dir, music, access)?;
    let listener = TcpListener::bind(addr).await.map_err(|e| e.to_string())?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<Connection>(),
    )
    .await
    .map_err(|e| e.to_string())
}

struct Gateway {
    provider: Provider,
    store: store::Store,
    events: broadcast::Sender<Event>,
    downloads: downloads::Queue,
    uploads: Semaphore,
    video: video::Video,
}

type Shared = Arc<Gateway>;
type Api<T, E = Failure> = Result<T, E>;

#[derive(Debug)]
struct Failure(StatusCode, &'static str);
const INVALID: Failure = Failure(StatusCode::BAD_REQUEST, "invalid request");
const FORBIDDEN: Failure = Failure(StatusCode::FORBIDDEN, "not allowed");
const INTERNAL: Failure = Failure(StatusCode::INTERNAL_SERVER_ERROR, "internal error");
const UPSTREAM: Failure = Failure(StatusCode::BAD_GATEWAY, "upstream error");
const MISSING: Failure = Failure(StatusCode::NOT_FOUND, "not found");
const BUSY: Failure = Failure(StatusCode::TOO_MANY_REQUESTS, "too many requests");

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"ok":false,"error":self.1}))).into_response()
    }
}

fn router(
    data_dir: PathBuf,
    web_dir: Option<PathBuf>,
    music: Option<PathBuf>,
    access: Access,
) -> crate::Result<Router> {
    let store = store::Store::open(data_dir, music, access.authenticated())?;
    let provider = Provider::new();
    let backend = match web_dir {
        Some(dir) => {
            let dir = store.static_dir(dir)?;
            Router::new().fallback_service(ServeDir::new(dir))
        }
        None => crate::web::router(provider.clone(), store.roots.clone()),
    };
    let state = Arc::new(Gateway {
        provider,
        store,
        events: broadcast::channel(128).0,
        downloads: downloads::Queue::default(),
        uploads: Semaphore::new(1),
        video: video::Video::new()?,
    });
    let api = Router::new()
        .route(
            "/api/health",
            get(|| async { Json(json!({"ok":true,"service":"hydrogen-music-web-gateway"})) }),
        )
        .route("/api/events", get(events))
        .route("/api/local/{file}", get(local::audio))
        .route("/api/bili-cdn", get(video::cdn))
        .route("/api/invoke", post(invoke))
        .route("/api/send", post(send))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .route(
            "/ncm/cloud",
            post(ncm::upload).layer(DefaultBodyLimit::max(ncm::UPLOAD_LIMIT)),
        )
        .route("/ncm/{*route}", get(ncm::request).post(ncm::request))
        .with_state(state);
    // Apply after both merges: static fallback, HTML, media and APIs share one gate.
    Ok(api.merge(backend).layer(middleware::from_fn_with_state(
        Arc::new(access),
        access::guard,
    )))
}

impl Gateway {
    fn emit(&self, name: &'static str, data: impl Serialize) {
        if self.events.receiver_count() == 0 {
            return;
        }
        if let Ok(event) = Event::default().event(name).json_data(data) {
            let _ = self.events.send(event);
        }
    }
}

async fn events(State(state): State<Shared>) -> impl IntoResponse {
    let stream = BroadcastStream::new(state.events.subscribe()).filter_map(Result::ok);
    let start = tokio_stream::once(Event::default().comment("ok"));
    let sse =
        Sse::new(start.chain(stream).map(Ok::<_, Infallible>)).keep_alive(KeepAlive::default());
    ([("x-accel-buffering", "no")], sse)
}

#[derive(Deserialize)]
struct Invocation {
    name: String,
    #[serde(default)]
    args: Vec<Value>,
}

#[derive(Serialize)]
struct Reply {
    ok: bool,
    result: Value,
}

async fn invoke(State(state): State<Shared>, Json(request): Json<Invocation>) -> Api<Json<Reply>> {
    let name = request.name;
    let arg = request.args.into_iter().next().unwrap_or_default();
    let result = match name.as_str() {
        "get-app-version" => json!(env!("CARGO_PKG_VERSION")),
        "get-request-data" => ncm::invoke(&state, arg).await?,
        "get-bili-fetch"
        | "get-bili-request-data"
        | "get-bili-video"
        | "music-video-isexists"
        | "delete-music-video" => video::invoke(&state, &name, arg).await?,
        "dialog:openFile" => {
            json!({"__web":true,"kind":"directory","message":"仅可使用管理员在服务器启动时配置的音乐目录"})
        }
        "get-image-base64" | "get-local-music-lyric" => {
            tokio::task::spawn_blocking(move || local::metadata(&state.store, &name, arg))
                .await
                .map_err(|_| INTERNAL)??
        }
        _ => tokio::task::spawn_blocking(move || state.store.invoke(&name, arg))
            .await
            .map_err(|_| INTERNAL)??,
    };
    Ok(Json(Reply { ok: true, result }))
}

#[derive(Deserialize)]
struct Message {
    event: String,
    #[serde(default)]
    payload: Value,
}

async fn send(
    State(state): State<Shared>,
    Json(Message { event, payload }): Json<Message>,
) -> Api<Json<Value>> {
    match event.as_str() {
        "scan-local-music" => local::start(state, payload)?,
        "download-start" | "download" | "download-pause" | "download-resume"
        | "download-cancel" => downloads::dispatch(state, &event, payload).await?,
        _ => tokio::task::spawn_blocking(move || state.store.send(&event, payload))
            .await
            .map_err(|_| INTERNAL)??,
    }
    Ok(Json(json!({"ok":true})))
}
