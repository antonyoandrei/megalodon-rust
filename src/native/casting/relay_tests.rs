use super::*;
use crate::jellyfin::{Config, Item};

async fn fixture(direct: bool) -> (Arc<Library>, data::Playback, tokio::task::JoinHandle<()>) {
    async fn video(headers: HeaderMap, uri: axum::http::Uri) -> Response {
        assert!(
            headers
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap()
                .contains("test-session")
        );
        assert!(!uri.to_string().contains("api_key"));
        if uri.path().ends_with(".m3u8") {
            return ([("content-type", "application/vnd.apple.mpegurl")],
                "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4?api_key=test-session\"\n#EXTINF:4,\nsegment.ts?api_key=test-session\n#EXT-X-ENDLIST\n").into_response();
        }
        if headers.get("range").is_some_and(|v| v == "bytes=2-5") {
            return (
                StatusCode::PARTIAL_CONTENT,
                [
                    ("content-range", "bytes 2-5/10"),
                    ("accept-ranges", "bytes"),
                ],
                "CDEF",
            )
                .into_response();
        }
        ([("content-type", "video/mp4")], "ABCDEFGHIJ").into_response()
    }
    let router = Router::new()
        .route(
            "/Items/movie/PlaybackInfo",
            post(move |headers: HeaderMap| async move {
                assert!(
                    headers
                        .get("authorization")
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .contains("test-session")
                );
                axum::Json(json!({"PlaySessionId":"remote-session","MediaSources":[{
                    "Id":"source", "SupportsDirectPlay":direct,
                    "TranscodingUrl":"/Videos/movie/master.m3u8?api_key=test-session"
                }]}))
            }),
        )
        .route("/Videos/movie/{*path}", get(video))
        .route(
            "/Videos/ActiveEncodings",
            axum::routing::delete(|| async { StatusCode::NO_CONTENT }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let library = Arc::new(
        Library::new(Config {
            base_url: format!("http://{address}"),
            token: "test-session".into(),
            user_id: Some("profile".into()),
            port: 3210,
        })
        .unwrap(),
    );
    let playback = data::Playback {
        item: serde_json::from_value::<Item>(
            json!({"Id":"movie", "Name":"A & B", "Type":"Movie", "RunTimeTicks":1200000000_u64}),
        )
        .unwrap(),
        url: String::new(),
        headers: String::new(),
        source_id: "source".into(),
        session_id: "local-session".into(),
        start: 0.0,
        subtitles: vec![],
    };
    (library, playback, task)
}

#[tokio::test]
async fn relay_forwards_ranges_and_revokes_its_ticket_on_close() {
    let (library, playback, server) = fixture(true).await;
    let mut relay = Relay::start(
        Origin::Jellyfin(library, "profile".into()),
        &playback,
        Ipv4Addr::LOCALHOST,
        Some(Ipv4Addr::LOCALHOST),
        0.0,
    )
    .await
    .unwrap();
    let url = relay.media_url();
    assert!(!url.contains("test-session"));
    let client = reqwest::Client::new();
    let response = client
        .get(&url)
        .header("Range", "bytes=2-5")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
    assert_eq!(response.text().await.unwrap(), "CDEF");
    let wrong = url.replace(&relay.state.ticket, "wrong-ticket");
    assert_eq!(
        client.get(wrong).send().await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        client.get(relay.watch_url()).send().await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    relay.close();
    if let Ok(response) = client.get(url).send().await {
        assert!(!response.status().is_success());
    }
    server.abort();
}

#[tokio::test]
async fn hls_rewrites_manifest_and_segment_urls_without_exporting_auth() {
    let (library, playback, server) = fixture(false).await;
    let mut relay = Relay::start(
        Origin::Jellyfin(library, "profile".into()),
        &playback,
        Ipv4Addr::LOCALHOST,
        Some(Ipv4Addr::LOCALHOST),
        0.0,
    )
    .await
    .unwrap();
    let client = reqwest::Client::new();
    let manifest = client
        .get(relay.media_url())
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(manifest.starts_with("#EXTM3U"));
    assert!(!manifest.contains("test-session"));
    assert!(!manifest.contains("api_key"));
    let segment = manifest
        .lines()
        .find(|line| line.starts_with("http"))
        .unwrap();
    assert!(segment.starts_with(&relay.state.public));
    assert_eq!(
        client
            .get(segment)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "ABCDEFGHIJ"
    );
    let init = manifest
        .lines()
        .find(|line| line.starts_with("#EXT-X-MAP"))
        .unwrap()
        .split('"')
        .nth(1)
        .unwrap();
    assert_eq!(
        client.get(init).send().await.unwrap().status(),
        StatusCode::OK
    );
    relay.close();
    server.abort();
}

fn file_playback(url: String, headers: &str) -> data::Playback {
    data::Playback {
        item: serde_json::from_value::<Item>(
            json!({"Id":"episode", "Name":"Episodio", "Type":"Episode"}),
        )
        .unwrap(),
        url,
        headers: headers.into(),
        source_id: String::new(),
        session_id: String::new(),
        start: 0.0,
        subtitles: vec![],
    }
}

#[tokio::test]
async fn drive_originals_reach_the_receiver_without_their_password() {
    async fn rclone(headers: HeaderMap) -> Response {
        if headers
            .get("authorization")
            .is_none_or(|v| v != "Basic c2VjcmV0")
        {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        assert_eq!(headers["range"], "bytes=2-5");
        (
            StatusCode::PARTIAL_CONTENT,
            [
                ("content-range", "bytes 2-5/10"),
                ("content-type", "application/octet-stream"),
            ],
            "CDEF",
        )
            .into_response()
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let router = Router::new().route("/{*path}", get(rclone));
        axum::serve(listener, router).await.unwrap();
    });
    let playback = file_playback(
        format!("http://{address}/Serie/Cap%C3%ADtulo%2001.mkv"),
        "Authorization: Basic c2VjcmV0",
    );
    let here = Ipv4Addr::LOCALHOST;
    let relay = Relay::start(Origin::File, &playback, here, Some(here), 0.0)
        .await
        .unwrap();
    assert_eq!(relay.mime, "video/x-matroska");
    assert!(!relay.transcoding);
    assert!(!relay.media_url().contains("Serie"));
    let response = reqwest::Client::new()
        .get(relay.media_url())
        .header("Range", "bytes=2-5")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()["content-type"], "video/x-matroska");
    assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
    assert!(response.headers().contains_key("contentfeatures.dlna.org"));
    assert!(!format!("{:?}", response.headers()).contains("c2VjcmV0"));
    assert_eq!(response.text().await.unwrap(), "CDEF");
    server.abort();
}

#[tokio::test]
async fn files_on_this_computer_are_served_by_range_and_revoked_on_close() {
    let path = std::env::temp_dir().join(format!("megalodon-relay-{}.mp4", std::process::id()));
    std::fs::write(&path, "ABCDEFGHIJ").unwrap();
    let playback = file_playback(path.to_string_lossy().into_owned(), "");
    assert!(sendable(&playback));
    assert!(!sendable(&file_playback(
        "https://example.com/a.mp4".into(),
        ""
    )));
    let here = Ipv4Addr::LOCALHOST;
    let mut relay = Relay::start(Origin::File, &playback, here, Some(here), 0.0)
        .await
        .unwrap();
    let client = reqwest::Client::new();
    let url = relay.media_url();
    let head = client.head(&url).send().await.unwrap();
    assert_eq!(head.headers()["content-length"], "10");
    let all = client.get(&url).send().await.unwrap();
    assert_eq!(all.status(), StatusCode::OK);
    assert_eq!(all.text().await.unwrap(), "ABCDEFGHIJ");
    let end = client.get(&url).header("Range", "bytes=7-").send().await;
    let end = end.unwrap();
    assert_eq!(end.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(end.headers()["content-range"], "bytes 7-9/10");
    assert_eq!(end.text().await.unwrap(), "HIJ");
    let outside = client.get(&url).header("Range", "bytes=10-").send().await;
    assert_eq!(outside.unwrap().status(), StatusCode::RANGE_NOT_SATISFIABLE);
    relay.close();
    if let Ok(response) = client.get(url).send().await {
        assert!(!response.status().is_success());
    }
    let _ = std::fs::remove_file(path);
}
