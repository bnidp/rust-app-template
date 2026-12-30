//! Sends spans to where `OTEL_EXPORTER_OTLP_ENDPOINT` says, which the platform sets. Without it, as on a laptop, there
//! are none. The SDK reads the other variables `OTEL_*` itself. A trace is never a reason to fail: what goes wrong is
//! logged, and the app goes on without.

use std::time::Duration;

use axum::http::HeaderMap;
use opentelemetry::{
    Context, KeyValue, global,
    propagation::Extractor,
    trace::{SpanKind, Status, TraceContextExt, Tracer},
};
use opentelemetry_otlp::SpanExporter;
use opentelemetry_sdk::{propagation::TraceContextPropagator, trace::SdkTracerProvider};

/// How long the last spans may hold up the end of the app.
const LAST_SPANS_TIMEOUT: Duration = Duration::from_secs(1);

/// None when nothing is sent. Hand it to [`stop`].
pub fn start(endpoint: Option<String>) -> Option<SdkTracerProvider> {
    endpoint?;
    match SpanExporter::builder().with_http().build() {
        Ok(exporter) => {
            let provider = SdkTracerProvider::builder()
                .with_batch_exporter(exporter)
                .build();
            global::set_tracer_provider(provider.clone());
            global::set_text_map_propagator(TraceContextPropagator::new());
            Some(provider)
        }
        Err(e) => {
            tracing::warn!("no traces: {e}");
            None
        }
    }
}

pub fn stop(provider: &SdkTracerProvider) {
    if let Err(e) = provider.shutdown_with_timeout(LAST_SPANS_TIMEOUT) {
        tracing::warn!("the last spans are lost: {e}");
    }
}

/// The span of a request, which continues the trace of who calls. The path and the query are the client's and can hold
/// secrets: only the template is in it.
pub fn start_request(method: &'static str, route: &str, headers: &HeaderMap) -> Context {
    let caller = global::get_text_map_propagator(|p| p.extract(&Headers(headers)));
    let tracer = global::tracer("service");
    let span = tracer
        .span_builder(format!("{method} {route}"))
        .with_kind(SpanKind::Server)
        .with_attributes([
            KeyValue::new("http.request.method", method),
            KeyValue::new("http.route", route.to_owned()),
        ])
        .start_with_context(&tracer, &caller);
    caller.with_span(span)
}

pub fn end_request(request: &Context, status: u16) {
    let span = request.span();
    span.set_attribute(KeyValue::new(
        "http.response.status_code",
        i64::from(status),
    ));
    if status >= 500 {
        span.set_status(Status::error(""));
    }
    span.end();
}

/// For the log. None when nothing is sent.
pub fn trace_id(request: &Context) -> Option<String> {
    let span = request.span().span_context().clone();
    span.is_valid().then(|| span.trace_id().to_string())
}

struct Headers<'a>(&'a HeaderMap);

impl Extractor for Headers<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|value| value.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(|name| name.as_str()).collect()
    }
}
