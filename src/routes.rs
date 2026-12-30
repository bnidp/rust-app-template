use std::{sync::atomic::Ordering, time::Duration};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, StatusCode, header::CONNECTION},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::timeout::TimeoutLayer;

use crate::{AppState, metrics};

/// A larger body is refused with 413.
const MAX_BODY_BYTES: usize = 1 << 20;

/// All routes. `/healthz` and `/readyz` are for the kubelet; replace `/v1/hello` with the app's own.
pub fn router(state: AppState, request_timeout: Duration) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/v1/hello", get(hello).post(greet))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // 503, not 408: the app was too slow, and a canary has to see that.
        .layer(TimeoutLayer::with_status_code(
            StatusCode::SERVICE_UNAVAILABLE,
            request_timeout,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            leave_while_draining,
        ))
        .layer(middleware::from_fn(metrics::track))
        .with_state(state)
}

/// Once the app shuts down a connection ends with its answer, so that clients that keep theirs, like
/// the gateway, are gone before the listener is.
async fn leave_while_draining(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    if !state.ready.load(Ordering::Relaxed) {
        res.headers_mut()
            .insert(CONNECTION, HeaderValue::from_static("close"));
    }
    res
}

/// Liveness: the process answers.
async fn healthz() -> &'static str {
    "ok"
}

/// Readiness: fails while shutting down so the endpoint leaves the Service.
async fn readyz(State(state): State<AppState>) -> (StatusCode, &'static str) {
    if state.ready.load(Ordering::Relaxed) {
        (StatusCode::OK, "ready")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "shutting down")
    }
}

async fn not_found() -> (StatusCode, Json<Value>) {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}

async fn hello() -> Json<Value> {
    Json(json!({ "message": "hello" }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Greeting {
    name: String,
}

async fn greet(Json(greeting): Json<Greeting>) -> Json<Value> {
    Json(json!({ "message": format!("hello {}", greeting.name) }))
}
