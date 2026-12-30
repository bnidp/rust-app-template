//! Prometheus metrics. `/metrics` is served on `METRICS_PORT` only, by a listener of its own: the
//! application port never serves it, so it is not reachable through the Service or the Gateway.
//!
//! Record the app's own metrics with the `metrics` macros (`metrics::counter!`, `gauge!`,
//! `histogram!`).

use std::time::Instant;

use anyhow::{Context, Result};
use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::{HeaderMap, Method},
    middleware::Next,
    response::Response,
    routing::get,
};
use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use tracing::Instrument;
use uuid::Uuid;

use crate::traces;

/// Latency buckets of `http_request_duration_seconds`, in seconds.
const BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

/// Installs the global recorder and returns the handle `/metrics` renders.
pub fn install() -> Result<PrometheusHandle> {
    PrometheusBuilder::new()
        .set_buckets_for_metric(
            Matcher::Full("http_request_duration_seconds".to_owned()),
            BUCKETS,
        )
        .context("setting histogram buckets")?
        .install_recorder()
        .context("installing the metrics recorder")
}

/// The router of the metrics listener: `/metrics` only.
pub fn router(handle: PrometheusHandle) -> Router {
    Router::new().route("/metrics", get(move || std::future::ready(handle.render())))
}

/// Around all routes and layers: counts, measures and logs every answer, also those of the layers.
/// The labels are the method, the route template and the status, never what a client can make up.
pub async fn track(req: Request, next: Next) -> Response {
    let start = Instant::now();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |p| p.as_str().to_owned());
    let method = method_label(req.method());
    let request_id = request_id(req.headers());
    // A probe has none.
    let trace = (!is_probe(&route)).then(|| traces::start_request(method, &route, req.headers()));
    let trace_id = trace.as_ref().and_then(traces::trace_id);
    // Every line logged while the request is handled has the span with its IDs, whatever LOG_LEVEL is.
    let span = tracing::error_span!("request", request_id, trace_id);
    let res = next.run(req).instrument(span).await;

    let status = res.status().as_u16();
    let seconds = start.elapsed().as_secs_f64();
    let labels = [
        ("method", method.to_owned()),
        ("route", route.clone()),
        ("status", status.to_string()),
    ];
    metrics::counter!("http_requests_total", &labels).increment(1);
    metrics::histogram!("http_request_duration_seconds", &labels).record(seconds);
    if let Some(trace) = &trace {
        traces::end_request(trace, status);
    }
    // The path and the query are the client's and can hold secrets: only the template is logged.
    if status >= 500 && route != "/readyz" {
        tracing::error!(
            request_id, trace_id, method, route, status, seconds, "request"
        );
    } else if is_probe(&route) {
        tracing::debug!(request_id, method, route, status, seconds, "request");
    } else {
        tracing::info!(
            request_id, trace_id, method, route, status, seconds, "request"
        );
    }
    res
}

fn is_probe(route: &str) -> bool {
    route == "/healthz" || route == "/readyz"
}

/// HTTP allows any word as a method.
fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "other",
    }
}

/// The ID the gateway gave the request, or a new one when there is none fit for a log.
fn request_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .filter(|id| (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_graphic()))
        .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned)
}
