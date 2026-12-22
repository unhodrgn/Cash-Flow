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
    /// `None` when the client id is empty: the provider is disabled.
    pub google: Option<ProviderConfig>,
    pub kakao: Option<ProviderConfig>,
}

#[derive(Clone)]
pub struct ProviderConfig {
    pub client_id: String,
    /// Empty: none is sent (allowed for Kakao).
    pub client_secret: String,
    pub auth_url: String,
    pub token_url: String,
    pub userinfo_url: String,
    pub scopes: Vec<String>,
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("auth_url", &self.auth_url)
            .field("token_url", &self.token_url)
            .field("userinfo_url", &self.userinfo_url)
            .field("scopes", &self.scopes)
            .finish()
    }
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
            .field("google", &self.google)
            .field("kakao", &self.kakao)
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
        let trust_proxy = trust_proxy(&env_or("APP_TRUST_PROXY", "false"))?;
        let google = provider(
            "GOOGLE",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://openidconnect.googleapis.com/v1/userinfo",
            &["openid", "email", "profile"],
        );
        let kakao = provider(
            "KAKAO",
            "https://kauth.kakao.com/oauth/authorize",
            "https://kauth.kakao.com/oauth/token",
            "https://kapi.kakao.com/v2/user/me",
            &["profile_nickname", "account_email"],
        );
        Ok(Config {
            database_url,
            app_database_url,
            bind_addr,
            frontend_origin,
            trust_proxy,
            google,
            kakao,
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

/// From `{prefix}_CLIENT_ID` / `{prefix}_CLIENT_SECRET`; `None` when the id is empty or unset.
fn provider(
    prefix: &str,
    auth_url: &str,
    token_url: &str,
    userinfo_url: &str,
    scopes: &[&str],
) -> Option<ProviderConfig> {
    let var = |name: &str| std::env::var(format!("{prefix}_{name}")).unwrap_or_default();
    let client_id = var("CLIENT_ID");
    (!client_id.is_empty()).then(|| ProviderConfig {
        client_id,
        client_secret: var("CLIENT_SECRET"),
        auth_url: auth_url.into(),
        token_url: token_url.into(),
        userinfo_url: userinfo_url.into(),
        scopes: scopes.iter().map(|s| s.to_string()).collect(),
    })
}

/// Empty (`APP_TRUST_PROXY=` as in `.env.example`) means the default, `false`.
fn trust_proxy(value: &str) -> Result<bool, ConfigError> {
    if value.is_empty() {
        return Ok(false);
    }
    value
        .parse()
        .map_err(|_| ConfigError::Invalid("APP_TRUST_PROXY", "must be true or false".into()))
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
            database_url: "postgres://cashflow:pw-owner@db/cashflow".into(),
            app_database_url: "postgres://cashflow_app:pw-app@db/cashflow".into(),
            bind_addr: "127.0.0.1:8080".parse().unwrap(),
            frontend_origin: "http://localhost:5173".into(),
            trust_proxy: false,
            google: Some(ProviderConfig {
                client_id: "google-id".into(),
                client_secret: "gsecret-x".into(),
                auth_url: String::new(),
                token_url: String::new(),
                userinfo_url: String::new(),
                scopes: vec![],
            }),
            kakao: None,
        };
        let printed = format!("{config:?}");
        for secret in ["pw-owner", "pw-app", "gsecret-x"] {
            assert!(!printed.contains(secret), "{printed}");
        }
        assert!(printed.contains("google-id"), "{printed}");
        assert!(printed.contains("http://localhost:5173"), "{printed}");
    }

    #[test]
    fn trust_proxy_empty_is_false() {
        assert!(!trust_proxy("").unwrap());
        assert!(trust_proxy("true").unwrap());
        assert!(!trust_proxy("false").unwrap());
        assert!(trust_proxy("yes").is_err());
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
