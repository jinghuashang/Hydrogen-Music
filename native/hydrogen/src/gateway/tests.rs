use super::*;
use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::Request,
};
use tower::ServiceExt;
fn request(path: &str) -> axum::http::request::Builder {
    Request::builder()
        .uri(path)
        .header("host", "127.0.0.1:37890")
        .extension(ConnectInfo(Connection {
            local: Some("127.0.0.1:37890".parse().unwrap()),
            peer: "127.0.0.1".parse().unwrap(),
        }))
}
#[tokio::test]
async fn local_service_confines_files_and_handles_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("test.wav");
    let mut wav=b"RIFF\x0c\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\xe8\0\0\0".to_vec();
    wav.extend([128; 232]);
    std::fs::write(&path, wav).unwrap();
    let access = Access::new("127.0.0.1:37890".parse().unwrap(), "hydrogen", None, None).unwrap();
    let app = router(tmp.path().join("data"), None, Some(root), access).unwrap();
    let res = app
        .clone()
        .oneshot(request("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let html =
        String::from_utf8(to_bytes(res.into_body(), 100_000).await.unwrap().to_vec()).unwrap();
    assert!(html.contains("test"));
    assert!(!html.contains(tmp.path().to_str().unwrap()));
    let track = crate::library::read_track(&path).unwrap();
    let new_path = path.with_file_name("second.wav");
    std::fs::copy(&path, &new_path).unwrap();
    for (url, visible) in [
        ("/?q=second", false),
        ("/?q=second&refresh=true", true),
        ("/?q=second", true),
    ] {
        let res = app
            .clone()
            .oneshot(request(url).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body =
            String::from_utf8(to_bytes(res.into_body(), 100_000).await.unwrap().to_vec()).unwrap();
        assert_eq!(body.contains("<strong>second</strong>"), visible);
        assert!(!body.contains("<strong>test</strong>"));
    }
    let res = app
        .clone()
        .oneshot(
            request(&format!("/music/audio/{}", track.id))
                .header("range", "bytes=0-3")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 206);
    assert_eq!(to_bytes(res.into_body(), 16).await.unwrap(), "RIFF");
    let other = app
        .clone()
        .oneshot(
            request("/api/invoke")
                .method("POST")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name":"get-local-music-lyric","args":[tmp.path().join("outside.wav")]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other.status(), 403);
    let cross = app
        .oneshot(
            request("/")
                .header("origin", "https://example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross.status(), 403);
}
#[test]
fn external_bind_requires_authentication() {
    assert!(Access::new("0.0.0.0:37890".parse().unwrap(), "hydrogen", None, None).is_err());
}
