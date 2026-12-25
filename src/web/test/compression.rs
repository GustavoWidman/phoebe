//! what the api answers with, as small as the browser can take it

use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::simulated;

/// the encoding and the size of what `path` answers a browser that takes
/// `encodings`
async fn answered(path: &str, encodings: &str) -> (Option<String>, usize) {
    let request = Request::get(path)
        .header("accept-encoding", encodings)
        .body(Body::empty())
        .unwrap();
    let response = simulated().oneshot(request).await.unwrap();
    let encoding = response.headers().get("content-encoding");
    let encoding = encoding.map(|value| value.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (encoding, bytes.len())
}

#[tokio::test]
async fn an_answer_goes_out_compressed_to_a_browser_that_takes_it() {
    let path = "/api/charts?of=fleet&range=1h";
    let (none, plain) = answered(path, "identity").await;
    assert_eq!(none, None);
    for (encodings, encoding) in [("gzip, br", "br"), ("gzip", "gzip")] {
        let (sent, size) = answered(path, encodings).await;
        assert_eq!(sent.as_deref(), Some(encoding));
        assert!(size * 2 < plain, "{size} of {plain} bytes as {encoding}");
    }
}

/// a compressed stream would hold events back until it has a block of them
#[tokio::test]
async fn an_event_stream_is_left_as_it_is() {
    let request = Request::get("/api/stream")
        .header("accept-encoding", "gzip, br")
        .body(Body::empty())
        .unwrap();
    let response = simulated().oneshot(request).await.unwrap();
    assert_eq!(response.headers().get("content-encoding"), None);
}
