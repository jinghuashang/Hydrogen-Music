use crate::Result;
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;
const REPO: &str = "https://github.com/jinghuashang/Hydrogen-Music/releases";
// 独立命名空间，避免 Electron 的预览更新器把 Rust 便携版当成安装器。
const TAG_PREFIX: &str = "rust-v";

pub(crate) fn display_version(version: &str) -> String {
    match version.split_once("-preview.") {
        Some((base, build)) => format!("v{base} Preview {build:0>5}"),
        None => format!("v{version}"),
    }
}

#[derive(Clone)]
pub struct Asset {
    pub name: String,
    url: String,
    digest: String,
    pub(crate) size: u64,
}
#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub newer: bool,
    pub asset: Option<Asset>,
}

// 只自动下载独立运行包，不把安装器或其他架构的文件当成当前程序启动。
fn package_name(version: &Version, os: &str, arch: &str) -> Option<String> {
    Some(match (os, arch) {
        ("windows", "x86_64") => format!("Hydrogen.Music.{version}.exe"),
        ("macos", "aarch64") => format!("Hydrogen.Music-{version}-arm64-mac.zip"),
        ("macos", "x86_64") => format!("Hydrogen.Music-{version}-x64-mac.zip"),
        ("linux", "x86_64") => format!("Hydrogen.Music-{version}-linux-x64.AppImage"),
        _ => return None,
    })
}
// 正式通道使用 SemVer；预览通道把同号正式版视为构建 0。
fn compare(a: &Version, b: &Version, preview: bool) -> std::cmp::Ordering {
    if !preview {
        return a.cmp(b);
    }
    let key = |v: &Version| {
        (
            v.major,
            v.minor,
            v.patch,
            v.pre
                .as_str()
                .strip_prefix("preview.")
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0),
        )
    };
    key(a).cmp(&key(b))
}

fn release_asset(release: &Value, version: &Version) -> Option<Asset> {
    let name = package_name(version, std::env::consts::OS, std::env::consts::ARCH)?;
    let url = format!("{REPO}/download/{TAG_PREFIX}{version}/{name}");
    let file = release["assets"]
        .as_array()?
        .iter()
        .find(|file| file["name"] == name && file["browser_download_url"] == url)?;
    let digest = file["digest"].as_str()?.strip_prefix("sha256:")?;
    let size = file["size"].as_u64()?;
    if digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=300 * 1024 * 1024).contains(&size)
    {
        return None;
    }
    Some(Asset {
        name,
        url,
        digest: digest.to_ascii_lowercase(),
        size,
    })
}

fn select(list: &Value, preview: bool) -> Result<Release> {
    let (v, r) = list
        .as_array()
        .ok_or("无效更新清单")?
        .iter()
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.strip_prefix(TAG_PREFIX)?;
            let v = Version::parse(tag).ok()?;
            if r["draft"] == true
                || !v.build.is_empty()
                || (r["prerelease"] == true && !preview)
                || !(v.pre.is_empty()
                    || (preview
                        && v.pre
                            .as_str()
                            .strip_prefix("preview.")
                            .is_some_and(|n| n.parse::<u64>().is_ok())))
            {
                return None;
            }
            Some((v, r))
        })
        .max_by(|a, b| compare(&a.0, &b.0, preview))
        .ok_or("此通道暂无版本")?;
    let asset = release_asset(r, &v);
    Ok(Release {
        newer: compare(
            &v,
            &Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?,
            preview,
        )
        .is_gt(),
        page: format!("{REPO}/tag/{TAG_PREFIX}{v}"),
        version: v.to_string(),
        notes: r["body"].as_str().unwrap_or_default().into(),
        asset,
    })
}
pub async fn check(preview: bool) -> Result<Release> {
    let r = reqwest::Client::builder()
        .https_only(true)
        .user_agent("HydrogenMusic-Rust")
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?
        .get("https://api.github.com/repos/jinghuashang/Hydrogen-Music/releases?per_page=30")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "无法获取版本清单")?
        .json()
        .await
        .map_err(|_| "更新服务响应无效")?;
    select(&r, preview)
}
const MIRRORS: [&str; 5] = [
    "ghfast.top",
    "gh.llkk.cc",
    "github.moeyy.xyz",
    "gh-proxy.com",
    "ghproxy.cc",
];

pub(crate) async fn measure_mirrors() -> Result<Vec<(&'static str, u64)>> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .user_agent("HydrogenMusic-Rust")
        .build()
        .map_err(|e| e.to_string())?;
    let mut tasks = tokio::task::JoinSet::new();
    for host in MIRRORS {
        let request = client.head(format!("https://{host}/https://api.github.com/repos/jinghuashang/Hydrogen-Music/releases/latest"));
        tasks.spawn(async move {
            let start = Instant::now();
            let status = request.send().await.ok()?.status();
            (status.is_success() || status.is_redirection())
                .then(|| (host, start.elapsed().as_millis() as u64))
        });
    }
    let mut results = Vec::new();
    while let Some(task) = tasks.join_next().await {
        if let Ok(Some(probe)) = task {
            results.push(probe);
        }
    }
    results.sort_by_key(|&(_, ms)| ms);
    Ok(results)
}

fn mirror_base(raw: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw).map_err(|_| "镜像地址无效")?;
    if url.scheme() != "https"
        || !url
            .domain()
            .is_some_and(|d| d.contains('.') && !d.ends_with(".local"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || url.path() != "/"
    {
        return Err("镜像地址须为 HTTPS 公网域名根地址".into());
    }
    Ok(url)
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_broadcast()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [198, 18..=19, ..]
                        | [224..=255, ..]
                )
        }
        IpAddr::V6(v) => {
            v.segments()[0] & 0xe000 == 0x2000
                && !matches!(v.segments(), [0x2001, 0xdb8, ..] | [0x2002, ..])
        }
    }
}

pub(crate) fn verified(path: &Path, asset: &Asset) -> Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // 校验到启动之间禁止替换或写入已打开的文件。
        options.share_mode(1);
    }
    let mut file = options.open(path).map_err(|_| "无法读取更新文件")?;
    let mut hash = Sha256::new();
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == asset.size)
        || std::io::copy(&mut file, &mut hash).map_err(|_| "读取更新文件失败")? != asset.size
        || format!("{:x}", hash.finalize()) != asset.digest
    {
        return Err("更新文件校验失败，未覆盖已有文件".into());
    }
    Ok(file)
}

pub(crate) async fn download(
    asset: Asset,
    folder: PathBuf,
    mirror: String,
    progress: Arc<AtomicU64>,
) -> Result<PathBuf> {
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| e.to_string())?;
    let path = folder.join(&asset.name);
    if path.exists() {
        return tokio::task::spawn_blocking(move || {
            verified(&path, &asset)?;
            Ok(path)
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    let mut client = reqwest::Client::builder();
    // 镜像只用于下载；版本、文件名、长度和摘要始终从 GitHub 直连获得。
    let url = if mirror.is_empty() {
        asset.url.clone()
    } else {
        let base = mirror_base(&mirror)?;
        let host = base.domain().ok_or("缺少镜像域名")?;
        let addresses =
            tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)))
                .await
                .map_err(|_| "镜像域名解析超时")?
                .map_err(|_| "镜像域名无法解析")?
                .filter(|addr| public_address(addr.ip()))
                .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err("镜像站没有可用的公网地址".into());
        }
        client = client.no_proxy().resolve_to_addrs(host, &addresses);
        format!("{base}{}", asset.url)
    };
    let mut r = client
        .https_only(true)
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() <= 3
                && matches!(
                    attempt.url().domain(),
                    Some(
                        "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                            | "github.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.error("更新地址不可信")
            }
        }))
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "无法下载更新")?;
    let tmp = tempfile::NamedTempFile::new_in(&folder).map_err(|e| e.to_string())?;
    let mut output = tokio::fs::File::from_std(tmp.reopen().map_err(|e| e.to_string())?);
    let mut hash = Sha256::new();
    let mut size = 0;
    while let Some(bytes) = r.chunk().await.map_err(|_| "更新传输失败")? {
        size += bytes.len() as u64;
        if size > asset.size {
            return Err("更新文件过大".into());
        }
        hash.update(&bytes);
        output.write_all(&bytes).await.map_err(|e| e.to_string())?;
        progress.store(size, Ordering::Relaxed);
    }
    output.flush().await.map_err(|e| e.to_string())?;
    drop(output);
    if size != asset.size || format!("{:x}", hash.finalize()) != asset.digest {
        return Err("更新文件校验失败".into());
    }
    tmp.persist_noclobber(&path)
        .map_err(|e| e.error.to_string())?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_can_advance_from_the_same_stable_version_without_changing_stable_channel() {
        let data = serde_json::json!([{"tag_name":"rust-v0.2.10-preview.31","prerelease":true},{"tag_name":"rust-v0.2.10"}]);
        let preview = select(&data, true).unwrap();
        assert_eq!(preview.version, "0.2.10-preview.31");
        assert!(compare(
            &Version::parse(&preview.version).unwrap(),
            &Version::parse("0.2.10").unwrap(),
            true
        )
        .is_gt());
        assert_eq!(select(&data, false).unwrap().version, "0.2.10");
    }

    #[test]
    fn preview_label_is_padded_but_download_links_use_canonical_semver() {
        let name = filename(&Version::parse("0.3.0-preview.2").unwrap());
        let mut data = serde_json::json!([{
            "tag_name": "rust-v0.3.0-preview.2", "prerelease": true,
            "assets": [{
                "name": name, "size": 1024, "digest": format!("sha256:{}", "ab".repeat(32)),
                "browser_download_url": format!("{REPO}/download/rust-v0.3.0-preview.2/{name}")
            }]
        }]);
        let release = select(&data, true).unwrap();
        assert_eq!(display_version(&release.version), "v0.3.0 Preview 00002");
        assert_eq!(release.page, format!("{REPO}/tag/rust-v0.3.0-preview.2"));
        assert_eq!(release.asset.unwrap().name, name);
        assert!(select(&data, false).is_err());

        // 即使下载目录正确，也不能把上个版本的同平台包当成新版。
        data[0]["tag_name"] = "rust-v0.3.0-preview.3".into();
        data[0]["assets"][0]["browser_download_url"] =
            format!("{REPO}/download/rust-v0.3.0-preview.3/{name}").into();
        assert!(select(&data, true).unwrap().asset.is_none());
        assert_eq!(
            display_version("0.3.0-preview.10057"),
            "v0.3.0 Preview 10057"
        );
        assert_eq!(display_version("0.3.0"), "v0.3.0");
    }

    fn filename(version: &Version) -> String {
        package_name(version, std::env::consts::OS, std::env::consts::ARCH).unwrap()
    }

    #[test]
    fn updates_use_the_portable_package_for_each_supported_platform() {
        let version = Version::parse("0.3.0-preview.2").unwrap();
        for (os, arch, file) in [
            ("windows", "x86_64", "Hydrogen.Music.0.3.0-preview.2.exe"),
            (
                "macos",
                "aarch64",
                "Hydrogen.Music-0.3.0-preview.2-arm64-mac.zip",
            ),
            (
                "macos",
                "x86_64",
                "Hydrogen.Music-0.3.0-preview.2-x64-mac.zip",
            ),
            (
                "linux",
                "x86_64",
                "Hydrogen.Music-0.3.0-preview.2-linux-x64.AppImage",
            ),
        ] {
            assert_eq!(package_name(&version, os, arch).as_deref(), Some(file));
        }
        assert!(package_name(&version, "windows", "aarch64").is_none());
        assert!(package_name(&version, "linux", "aarch64").is_none());
        let setup = format!("Hydrogen.Music.Setup.{version}.exe");
        let release = serde_json::json!({"assets":[{
            "name": setup, "digest": format!("sha256:{}", "12".repeat(32)), "size": 1024,
            "browser_download_url": format!("{REPO}/download/{TAG_PREFIX}{version}/{setup}")
        }]});
        assert!(release_asset(&release, &version).is_none());
    }

    #[test]
    fn mirrors_cannot_target_local_services_or_change_the_release_path() {
        for invalid in [
            "http://ghfast.top/",
            "https://localhost/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://user@ghfast.top/",
            "https://ghfast.top/?url=",
            "https://ghfast.top/else/",
        ] {
            assert!(mirror_base(invalid).is_err(), "{invalid}");
        }
        for addr in [
            "127.0.0.1",
            "172.19.1.2",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
        ] {
            assert!(!public_address(addr.parse().unwrap()));
        }
        assert_eq!(
            mirror_base("https://ghfast.top").unwrap().as_str(),
            "https://ghfast.top/"
        );
    }

    #[test]
    fn local_update_rechecks_digest_even_if_length_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let name = filename(&Version::parse(env!("CARGO_PKG_VERSION")).unwrap());
        let path = dir.path().join(&name);
        let asset = Asset {
            name,
            url: String::new(),
            digest: format!("{:x}", Sha256::digest(b"release")),
            size: 7,
        };
        std::fs::write(&path, b"release").unwrap();
        drop(verified(&path, &asset).unwrap());
        std::fs::write(&path, b"changed").unwrap();
        assert!(verified(&path, &asset).is_err());
    }

    #[test]
    fn channels_ignore_electron_android_and_unverified_assets() {
        let data = serde_json::json!([
            {"tag_name":"v0.9.0-preview.22","prerelease":true},
            {"tag_name":"v0.8.0"},
            {"tag_name":"v0.6.2-android"},
            {"tag_name":"rust-v0.5.1-preview.13","prerelease":true},
            {"tag_name":"rust-v0.5.0","assets":[{"name":filename(&Version::parse("0.5.0").unwrap())}]}
        ]);
        assert_eq!(select(&data, true).unwrap().version, "0.5.1-preview.13");
        let release = select(&data, false).unwrap();
        assert_eq!(release.version, "0.5.0");
        assert!(release.asset.is_none());
    }
}
