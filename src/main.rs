use std::{
    net::{Ipv6Addr, SocketAddr},
    process::ExitCode,
    sync::atomic::Ordering,
};

use anyhow::{Context, Result, bail};
use service::{AppState, config::Config, metrics, routes, traces};
use tokio::{
    net::TcpListener,
    signal::{self, unix::SignalKind},
    sync::oneshot,
    time::sleep,
};
use tracing::{
    Subscriber,
    subscriber::{set_global_default, with_default},
};
use tracing_subscriber::{EnvFilter, fmt};

#[tokio::main]
async fn main() -> ExitCode {
    let Err(e) = run().await else {
        return ExitCode::SUCCESS;
    };
    // Whatever LOG_LEVEL is, or when it is what is wrong.
    with_default(logs(EnvFilter::new("error")), || {
        tracing::error!("{e:#}");
    });
    ExitCode::FAILURE
}

/// JSON lines on stdout, with `timestamp`, `level` and `message` at the top.
fn logs(filter: EnvFilter) -> impl Subscriber + Send + Sync {
    fmt()
        .json()
        .with_env_filter(filter)
        .flatten_event(true)
        .with_span_list(false)
        .finish()
}

async fn run() -> Result<()> {
    let config = Config::from_env().context("reading the configuration")?;
    // Its lines about lost spans have no message. The exporter writes one for every failure.
    let filter = EnvFilter::try_new(format!("{},opentelemetry_sdk=off", config.log_level))
        .with_context(|| format!("LOG_LEVEL={:?}", config.log_level))?;
    set_global_default(logs(filter)).context("installing the logger")?;

    let spans = traces::start(std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").ok());

    // Installed before serving: a failure here stops the start-up.
    let mut sigterm =
        signal::unix::signal(SignalKind::terminate()).context("installing the SIGTERM handler")?;

    let metrics_handle = metrics::install()?;
    let state = AppState::new();
    let ready = state.ready.clone();
    let app = routes::router(state, config.request_timeout);

    let app_listener = bind(config.port).await?;
    let metrics_listener = bind(config.metrics_port).await?;

    let delay = config.shutdown_delay;
    let (draining, drain_started) = oneshot::channel();
    let app_server = axum::serve(app_listener, app).with_graceful_shutdown(async move {
        tokio::select! {
            result = signal::ctrl_c() => {
                if let Err(e) = result {
                    tracing::error!(error = %e, "waiting for Ctrl-C failed");
                }
            }
            _ = sigterm.recv() => {}
        }
        tracing::info!("shutting down: not ready, draining");
        ready.store(false, Ordering::Relaxed);
        sleep(delay).await;
        // The receiver is gone only when the process ends anyway.
        let _ = draining.send(());
    });
    let drain_overdue = async move {
        // An error means that the server stopped by itself: the branch for it decides.
        if drain_started.await.is_err() {
            std::future::pending::<()>().await;
        }
        sleep(config.request_timeout).await;
    };
    let metrics_server = axum::serve(metrics_listener, metrics::router(metrics_handle));

    // The metrics listener stops with the process: scrapes need no draining. If it dies first the
    // process exits with an error instead of running blind.
    tokio::select! {
        result = app_server => result.context("serving")?,
        result = metrics_server => {
            result.context("serving metrics")?;
            bail!("the metrics listener stopped");
        }
        () = drain_overdue => bail!("requests were still open {:?} after the drain began", config.request_timeout),
    }
    if let Some(spans) = spans {
        traces::stop(&spans);
    }
    tracing::info!("stopped");
    Ok(())
}

/// `[::]`: IPv6 and, with the Linux default bindv6only=0, IPv4 too, so the kubelet probes work on
/// the pod address of either family.
async fn bind(port: u16) -> Result<TcpListener> {
    let addr = SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "listening");
    Ok(listener)
}
