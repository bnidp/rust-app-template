//! The HTTP surface, through the router without a socket.

use std::{sync::atomic::Ordering, time::Duration};

use anyhow::Result;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::Value;
use service::{AppState, routes};
use tower::ServiceExt;

async fn get(app: &Router, uri: &str) -> Result<(StatusCode, String)> {
    let res = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty())?)
        .await?;
    let status = res.status();
    let bytes = res.into_body().collect().await?.to_bytes();
    Ok((status, String::from_utf8(bytes.to_vec())?))
}

#[tokio::test]
async fn health_and_readiness() -> Result<()> {
    let state = AppState::new();
    let app = routes::router(state.clone(), Duration::from_secs(5));
    assert_eq!(get(&app, "/healthz").await?.0, StatusCode::OK);
    assert_eq!(get(&app, "/readyz").await?.0, StatusCode::OK);
    state.ready.store(false, Ordering::Relaxed);
    assert_eq!(
        get(&app, "/readyz").await?.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(get(&app, "/healthz").await?.0, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn connections_end_with_their_answer_while_draining() -> Result<()> {
    let state = AppState::new();
    let app = routes::router(state.clone(), Duration::from_secs(5));
    for (ready, connection) in [(true, None), (false, Some("close"))] {
        state.ready.store(ready, Ordering::Relaxed);
        for uri in ["/readyz", "/v1/hello", "/no-such-route"] {
            let request = Request::builder().uri(uri).body(Body::empty())?;
            let res = app.clone().oneshot(request).await?;
            let got = res.headers().get("connection").map(|v| v.to_str());
            assert_eq!(got.transpose()?, connection, "{uri}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn example_route() -> Result<()> {
    let app = routes::router(AppState::new(), Duration::from_secs(5));
    let (status, body) = get(&app, "/v1/hello").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&body)?["message"], "hello");

    let too_large = format!(r#"{{"name":"{}"}}"#, "a".repeat(1 << 20));
    for (body, status) in [
        (r#"{"name":"Ada"}"#, StatusCode::OK),
        (r#"{""#, StatusCode::BAD_REQUEST),
        (r#"{"name":1}"#, StatusCode::UNPROCESSABLE_ENTITY),
        (&too_large, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let request = Request::post("/v1/hello")
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))?;
        assert_eq!(app.clone().oneshot(request).await?.status(), status);
    }
    Ok(())
}
