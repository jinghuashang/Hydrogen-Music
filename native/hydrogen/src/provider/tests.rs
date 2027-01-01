use super::*;
#[test]
fn rejects_untrusted_media_and_upgrades_legacy_urls() {
    for link in [
        "https://music.126.net.example.org/a",
        "file:///a",
        "http://localhost/music",
        "https://user@a.music.126.net/track",
    ] {
        assert!(trusted_url(link, &["music.126.net"]).is_err());
    }
    assert_eq!(
        trusted_url("http://a.music.126.net/song", &["music.126.net"])
            .unwrap()
            .scheme(),
        "https"
    );
}
#[test]
fn official_preview_plays_without_granting_full_track_access() {
    let response = |trial| ApiResponse {
        status: 200,
        body: json!({"code":200,"data":[{"code":200,"url":"http://m802.music.126.net/song.mp3","freeTrialInfo":trial}]}),
        cookie: vec![],
    };
    for (trial, expected) in [
        (Value::Null, None),
        (json!({"end":30}), Some(0..30_000)),
        (json!({"start":0,"end":30}), Some(0..30_000)),
        (json!({"start":42,"end":72}), Some(42_000..72_000)),
    ] {
        let check = normalize("/check/music", response(trial.clone())).unwrap();
        assert_eq!(check["success"], expected.is_none());
        let mut data = normalize("/song/url/v1", response(trial)).unwrap();
        let stream = stream_from_item(&mut data["data"][0]).unwrap();
        assert_eq!(stream.url, "https://m802.music.126.net/song.mp3");
        assert_eq!(stream.trial_ms, expected);
    }
    for mut item in [
        json!({"code":403,"url":"https://m801.music.126.net/no.mp3"}),
        json!({"code":200,"url":null}),
        json!({"code":200,"url":"https://m801.music.126.net/bad.mp3","freeTrialInfo":{"start":30,"end":20}}),
    ] {
        assert!(stream_from_item(&mut item).is_err());
    }
}

#[test]
fn qr_wait_does_not_expose_response_cookies() {
    let r = normalize(
        "/login/qr/check",
        ApiResponse {
            status: 200,
            body: json!({"code":801,"cookie":"not a session"}),
            cookie: vec![],
        },
    )
    .unwrap();
    assert_eq!(r, json!({"code":801}));
    assert!(!supported("/api"));
    assert!(!supported("/ncm/login"));
    let q = routes::query(
        "/song/detail",
        json!({"ids":[123,456],"proxy":"ignored","domain":"ignored"}),
        "",
    )
    .unwrap();
    assert_eq!(q.get("ids"), Some("123,456"));
    assert!(q.domain.is_none() && q.proxy.is_none());
}
