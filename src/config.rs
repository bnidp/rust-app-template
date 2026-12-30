//! Settings from environment variables. Every one is required: a missing or malformed value stops
//! the start-up with the name of the variable, it is never replaced by a default. The values are in
//! `deploy/values.yaml` for the cluster and in the `dev` task of `mise.toml` for a laptop.
//!
//! Any of them can come from a file instead: `<NAME>_FILE` names it. Use that for secrets, and never
//! put a secret into an error.

use std::{fmt::Display, fs, str::FromStr, time::Duration};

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
    #[error("environment variable {name} is not set, and neither is {name}_FILE")]
    Missing { name: &'static str },
    #[error("both {name} and {name}_FILE are set")]
    Ambiguous { name: &'static str },
    #[error("cannot read {path:?}, which {name}_FILE names: {reason}")]
    File {
        name: &'static str,
        path: String,
        reason: String,
    },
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
    match (get(name), get(&format!("{name}_FILE"))) {
        (Some(value), None) => Ok(value),
        (None, Some(path)) => match fs::read_to_string(&path) {
            Ok(content) => Ok(content.trim_end_matches(['\r', '\n']).to_owned()),
            Err(e) => Err(ConfigError::File {
                name,
                path,
                reason: e.to_string(),
            }),
        },
        (None, None) => Err(ConfigError::Missing { name }),
        (Some(_), Some(_)) => Err(ConfigError::Ambiguous { name }),
    }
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
    fn a_value_can_come_from_a_file() -> std::io::Result<()> {
        let path = std::env::temp_dir().join(format!("service-config-{}", std::process::id()));
        fs::write(&path, "warn\n")?;
        let file = path.to_string_lossy().into_owned();
        let mut pairs: Vec<_> = ALL.into_iter().filter(|(k, _)| *k != "LOG_LEVEL").collect();
        pairs.push(("LOG_LEVEL_FILE", &file));
        let level = config(&pairs).map(|c| c.log_level);
        pairs.push(("LOG_LEVEL", "info"));
        let both = config(&pairs).err();
        fs::remove_file(&path)?;
        let unreadable = config(&pairs[..pairs.len() - 1]).err();

        assert_eq!(level, Ok("warn".to_owned()));
        assert_eq!(both, Some(ConfigError::Ambiguous { name: "LOG_LEVEL" }));
        assert!(matches!(
            unreadable,
            Some(ConfigError::File {
                name: "LOG_LEVEL",
                ..
            })
        ));
        Ok(())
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
