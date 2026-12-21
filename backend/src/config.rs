use std::{fmt, net::SocketAddr};

use axum::http::HeaderValue;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub app_database_url: String,
    pub bind_addr: SocketAddr,
    pub frontend_origin: String,
    /// True only behind a trusted reverse proxy (Caddy): the client IP then comes from `X-Forwarded-For`.
    pub trust_proxy: bool,
}

// Hand-written so the password inside the database URLs never reaches a log line.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("app_database_url", &"<redacted>")
            .field("bind_addr", &self.bind_addr)
            .field("frontend_origin", &self.frontend_origin)
            .field("trust_proxy", &self.trust_proxy)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {0} is not set")]
    Missing(&'static str),
    #[error("environment variable {0} is invalid: {1}")]
    Invalid(&'static str, String),
}

impl Config {
    pub fn from_env() -> Result<Config, ConfigError> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| ConfigError::Missing("DATABASE_URL"))?;
        let app_database_url = std::env::var("APP_DATABASE_URL")
            .map_err(|_| ConfigError::Missing("APP_DATABASE_URL"))?;
        let bind_addr = env_or("APP_BIND_ADDR", "127.0.0.1:8080").parse().map_err(
            |e: std::net::AddrParseError| ConfigError::Invalid("APP_BIND_ADDR", e.to_string()),
        )?;
        let frontend_origin = env_or("APP_FRONTEND_ORIGIN", "http://localhost:5173");
        check_origin(&frontend_origin)
            .map_err(|e| ConfigError::Invalid("APP_FRONTEND_ORIGIN", e.into()))?;
        let trust_proxy = env_or("APP_TRUST_PROXY", "false")
            .parse()
            .map_err(|_| ConfigError::Invalid("APP_TRUST_PROXY", "must be true or false".into()))?;
        Ok(Config {
            database_url,
            app_database_url,
            bind_addr,
            frontend_origin,
            trust_proxy,
        })
    }
}

/// CORS compares origins byte for byte, so a trailing slash or a path would silently never match.
fn check_origin(origin: &str) -> Result<(), &'static str> {
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .ok_or("must start with http:// or https://")?;
    if host.is_empty() || host.contains('/') || host.contains(char::is_whitespace) {
        return Err("must be scheme://host[:port], without path or trailing slash");
    }
    HeaderValue::from_str(origin).map_err(|_| "contains characters not allowed in a header")?;
    Ok(())
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_database_url() {
        let config = Config {
            database_url: "postgres://cashflow:s3cret@db/cashflow".into(),
            app_database_url: "postgres://cashflow_app:s3cret2@db/cashflow".into(),
            bind_addr: "127.0.0.1:8080".parse().unwrap(),
            frontend_origin: "http://localhost:5173".into(),
            trust_proxy: false,
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains("s3cret"), "{printed}");
        assert!(!printed.contains("s3cret2"), "{printed}");
        assert!(printed.contains("http://localhost:5173"), "{printed}");
    }

    #[test]
    fn frontend_origin_must_be_scheme_and_host_only() {
        for ok in ["http://localhost:5173", "https://cashflow.example"] {
            assert!(check_origin(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://localhost:5173/",
            "https://cashflow.example/app",
            "localhost:5173",
            "https://",
            "http://local host",
        ] {
            assert!(check_origin(bad).is_err(), "{bad}");
        }
    }
}
