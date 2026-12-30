//! `/metrics`: the request metrics of the app's routes, rendered on the metrics router. A test
//! binary of its own: the recorder is global to the process.

use std::time::Duration;

use anyhow::Result;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use service::{AppState, metrics, routes};
use tower::ServiceExt;

#[tokio::test]
async fn requests_are_counted_by_route_template() -> Result<()> {
    let handle = metrics::install()?;
    let app = routes::router(AppState::new(), Duration::from_secs(5));

    for (method, uri) in [
        ("GET", "/healthz"),
        ("GET", "/healthz"),
        ("GET", "/v1/hello"),
        ("BREW", "/no-such-route"),
    ] {
        app.clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())?,
            )
            .await?;
    }

    let res = metrics::router(handle)
        .oneshot(Request::builder().uri("/metrics").body(Body::empty())?)
        .await?;
    assert_eq!(res.status(), StatusCode::OK);
    let body = String::from_utf8(res.into_body().collect().await?.to_bytes().to_vec())?;
    assert!(
        body.contains(r#"http_requests_total{method="GET",route="/healthz",status="200"} 2"#),
        "{body}"
    );
    assert!(body.contains(r#"route="/v1/hello""#), "{body}");
    assert!(
        body.contains("http_request_duration_seconds_bucket"),
        "{body}"
    );
    // An unknown path or method is counted, but it is no label value: those must stay few.
    assert!(
        body.contains(r#"http_requests_total{method="other",route="unmatched",status="404"} 1"#),
        "{body}"
    );
    assert!(!body.contains("no-such-route"), "{body}");
    assert!(!body.contains("BREW"), "{body}");
    Ok(())
}
