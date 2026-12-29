//! A Rust service for the bnidp platform.
//!
//! - [`config`]: settings from the environment, all required
//! - [`metrics`]: Prometheus metrics, served on a port of their own
//! - [`routes`]: the HTTP routes; `/healthz` and `/readyz` are for the kubelet

pub mod config;
pub mod metrics;
pub mod routes;
pub mod state;

pub use state::AppState;
