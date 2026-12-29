use std::{
    net::{Ipv6Addr, SocketAddr},
    sync::atomic::Ordering,
};

use anyhow::{Context, Result, bail};
use rust_app_template::{AppState, config::Config, metrics, routes};
use tokio::{
    net::TcpListener,
    signal::{self, unix::SignalKind},
};
use tracing_subscriber::{EnvFilter, fmt};

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::from_env().context("reading the configuration")?;
    // JSON logs on stdout.
    fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_new(&config.log_level)
                .with_context(|| format!("LOG_LEVEL={:?}", config.log_level))?,
        )
        .with_current_span(false)
        .init();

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
        tokio::time::sleep(delay).await;
    });
    let metrics_server = axum::serve(metrics_listener, metrics::router(metrics_handle));

    // The metrics listener stops with the process: scrapes need no draining. If it dies first the
    // process exits with an error instead of running blind.
    tokio::select! {
        result = app_server => result.context("serving")?,
        result = metrics_server => {
            result.context("serving metrics")?;
            bail!("the metrics listener stopped");
        }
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
