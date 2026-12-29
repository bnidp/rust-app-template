//! Settings from environment variables. Every one is required: a missing or malformed value stops
//! the start-up with the name of the variable, it is never replaced by a default. The values are in
//! `deploy/values.yaml` for the cluster and in the `dev` task of `mise.toml` for a laptop.

use std::{fmt::Display, str::FromStr, time::Duration};

#[derive(Debug, Clone)]
pub struct Config {
    /// Port of the application listener.
    pub port: u16,
    /// Port of the `/metrics` listener.
    pub metrics_port: u16,
    /// A `tracing` filter directive, e.g. `info`.
    pub log_level: String,
    /// How long to keep serving after SIGTERM with `/readyz` failing, so that the endpoint is
    /// removed from the Service before connections are refused.
    pub shutdown_delay: Duration,
    /// Upper bound of a request.
    pub request_timeout: Duration,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("environment variable {name} is not set")]
    Missing { name: &'static str },
    #[error("environment variable {name}={value:?} is invalid: {reason}")]
    Invalid {
        name: &'static str,
        value: String,
        reason: String,
    },
    #[error("PORT and METRICS_PORT are both {port}: the two listeners need different ports")]
    SamePort { port: u16 },
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads settings through `get`; tests pass a map.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let port: u16 = parse(&get, "PORT")?;
        let metrics_port: u16 = parse(&get, "METRICS_PORT")?;
        if port == metrics_port {
            return Err(ConfigError::SamePort { port });
        }
        Ok(Self {
            port,
            metrics_port,
            log_level: require(&get, "LOG_LEVEL")?,
            shutdown_delay: Duration::from_secs(parse(&get, "SHUTDOWN_DELAY_SECS")?),
            request_timeout: Duration::from_secs(parse(&get, "REQUEST_TIMEOUT_SECS")?),
        })
    }
}

fn require(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<String, ConfigError> {
    get(name).ok_or(ConfigError::Missing { name })
}

fn parse<T>(get: &impl Fn(&str) -> Option<String>, name: &'static str) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: Display,
{
    let value = require(get, name)?;
    value.parse().map_err(|e: T::Err| ConfigError::Invalid {
        name,
        reason: e.to_string(),
        value,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const ALL: [(&str, &str); 5] = [
        ("PORT", "8080"),
        ("METRICS_PORT", "9090"),
        ("LOG_LEVEL", "info"),
        ("SHUTDOWN_DELAY_SECS", "2"),
        ("REQUEST_TIMEOUT_SECS", "30"),
    ];

    fn config(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn complete() -> Result<(), ConfigError> {
        let c = config(&ALL)?;
        assert_eq!((c.port, c.metrics_port), (8080, 9090));
        assert_eq!(c.shutdown_delay, Duration::from_secs(2));
        Ok(())
    }

    #[test]
    fn every_variable_is_required() {
        for (name, _) in ALL {
            let rest: Vec<_> = ALL.iter().copied().filter(|(k, _)| *k != name).collect();
            assert_eq!(config(&rest).err(), Some(ConfigError::Missing { name }));
        }
    }

    #[test]
    fn malformed_value_names_the_variable() {
        let pairs: Vec<_> = ALL
            .iter()
            .map(|&(k, v)| if k == "PORT" { (k, "http") } else { (k, v) })
            .collect();
        assert!(matches!(
            config(&pairs),
            Err(ConfigError::Invalid { name: "PORT", .. })
        ));
    }

    #[test]
    fn listeners_need_different_ports() {
        let pairs: Vec<_> = ALL
            .iter()
            .map(|&(k, v)| {
                if k == "METRICS_PORT" {
                    (k, "8080")
                } else {
                    (k, v)
                }
            })
            .collect();
        assert_eq!(
            config(&pairs).err(),
            Some(ConfigError::SamePort { port: 8080 })
        );
    }
}
