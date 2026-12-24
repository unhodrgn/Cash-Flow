use std::{fmt, net::SocketAddr};

use axum::http::HeaderValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SignupMode {
    InviteOnly,
    Public,
}

#[derive(Clone)]
pub struct EmailConfig {
    pub api_url: String,
    pub api_key: String,
    pub from: String,
}

impl fmt::Debug for EmailConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmailConfig")
            .field("api_url", &self.api_url)
            .field("api_key", &"<redacted>")
            .field("from", &self.from)
            .finish()
    }
}

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub app_database_url: String,
    pub bind_addr: SocketAddr,
    pub frontend_origin: String,
    /// True only behind a trusted reverse proxy (Caddy): the client IP then comes from `X-Forwarded-For`.
    pub trust_proxy: bool,
    pub signup_mode: SignupMode,
    /// `None` when the client id is empty: the provider is disabled.
    pub google: Option<ProviderConfig>,
    pub kakao: Option<ProviderConfig>,
    /// `None` when `AI_API_KEY` is empty: natural-language entry uses the local parser only.
    pub ai: Option<AiConfig>,
    /// `None` when `RESEND_API_KEY` is empty: verification and reset emails are disabled.
    pub email: Option<EmailConfig>,
}

#[derive(Clone)]
pub struct AiConfig {
    pub api_url: String,
    pub api_key: String,
    pub model: String,
    pub daily_limit: i32,
}

impl fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiConfig")
            .field("api_url", &self.api_url)
            .field("api_key", &"<redacted>")
            .field("model", &self.model)
            .field("daily_limit", &self.daily_limit)
            .finish()
    }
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
            .field("signup_mode", &self.signup_mode)
            .field("google", &self.google)
            .field("kakao", &self.kakao)
            .field("ai", &self.ai)
            .field("email", &self.email)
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
        let signup_mode = signup_mode(&env_or("APP_SIGNUP_MODE", "invite_only"))?;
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
        let ai = ai_config(
            &env_or("AI_API_KEY", ""),
            &env_or("AI_API_URL", DEFAULT_AI_API_URL),
            &env_or("AI_MODEL", DEFAULT_AI_MODEL),
            &env_or("AI_DAILY_LIMIT", "30"),
        )?;
        let email = email_config(
            &env_or("RESEND_API_KEY", ""),
            &env_or("EMAIL_FROM", ""),
            &env_or("RESEND_API_URL", DEFAULT_RESEND_API_URL),
        )?;
        Ok(Config {
            database_url,
            app_database_url,
            bind_addr,
            frontend_origin,
            trust_proxy,
            signup_mode,
            google,
            kakao,
            ai,
            email,
        })
    }
}

const DEFAULT_AI_API_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
const DEFAULT_AI_MODEL: &str = "gemini-2.5-flash-lite";
const DEFAULT_RESEND_API_URL: &str = "https://api.resend.com/emails";

fn signup_mode(value: &str) -> Result<SignupMode, ConfigError> {
    match value.trim() {
        "" | "invite_only" => Ok(SignupMode::InviteOnly),
        "public" => Ok(SignupMode::Public),
        _ => Err(ConfigError::Invalid(
            "APP_SIGNUP_MODE",
            "must be invite_only or public".into(),
        )),
    }
}

fn check_http_url(url: &str) -> Result<(), &'static str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or("must start with http:// or https://")?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || url.contains(char::is_whitespace) {
        return Err("must have a non-empty host and no whitespace");
    }
    HeaderValue::from_str(url).map_err(|_| "contains invalid header characters")?;
    Ok(())
}

fn email_config(
    raw_key: &str,
    raw_from: &str,
    raw_url: &str,
) -> Result<Option<EmailConfig>, ConfigError> {
    let api_key = raw_key.trim();
    if api_key.is_empty() {
        return Ok(None);
    }
    let from = raw_from.trim();
    if from.is_empty()
        || !from.contains('@')
        || from.chars().count() > 254
        || from.contains(['\r', '\n', '\0'])
    {
        return Err(ConfigError::Invalid(
            "EMAIL_FROM",
            "must be a valid sender address without CR/LF".into(),
        ));
    }
    let api_url = if raw_url.trim().is_empty() {
        DEFAULT_RESEND_API_URL
    } else {
        raw_url.trim()
    };
    check_http_url(api_url).map_err(|e| ConfigError::Invalid("RESEND_API_URL", e.into()))?;
    Ok(Some(EmailConfig {
        api_url: api_url.into(),
        api_key: api_key.into(),
        from: from.into(),
    }))
}

fn ai_config(
    raw_key: &str,
    raw_url: &str,
    raw_model: &str,
    raw_limit: &str,
) -> Result<Option<AiConfig>, ConfigError> {
    let api_key = raw_key.trim();
    if api_key.is_empty() {
        return Ok(None);
    }
    let api_url = if raw_url.trim().is_empty() {
        DEFAULT_AI_API_URL
    } else {
        raw_url.trim()
    };
    check_http_url(api_url).map_err(|e| ConfigError::Invalid("AI_API_URL", e.into()))?;
    let model = if raw_model.trim().is_empty() {
        DEFAULT_AI_MODEL
    } else {
        raw_model.trim()
    };
    let daily_limit: i32 = if raw_limit.trim().is_empty() {
        30
    } else {
        raw_limit
            .trim()
            .parse()
            .map_err(|_| ConfigError::Invalid("AI_DAILY_LIMIT", "must be an integer".into()))?
    };
    if !(1..=1000).contains(&daily_limit) {
        return Err(ConfigError::Invalid(
            "AI_DAILY_LIMIT",
            "must be between 1 and 1000".into(),
        ));
    }
    Ok(Some(AiConfig {
        api_url: api_url.into(),
        api_key: api_key.into(),
        model: model.into(),
        daily_limit,
    }))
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
            signup_mode: SignupMode::InviteOnly,
            google: Some(ProviderConfig {
                client_id: "google-id".into(),
                client_secret: "gsecret-x".into(),
                auth_url: String::new(),
                token_url: String::new(),
                userinfo_url: String::new(),
                scopes: vec![],
            }),
            kakao: None,
            ai: Some(AiConfig {
                api_url: "https://example.test/v1/chat/completions".into(),
                api_key: "sk-secret-ai-key".into(),
                model: "gemini-2.5-flash-lite".into(),
                daily_limit: 30,
            }),
            email: Some(EmailConfig {
                api_url: "https://api.resend.com/emails".into(),
                api_key: "re_secret_key".into(),
                from: "Cash Flow <noreply@example.com>".into(),
            }),
        };
        let printed = format!("{config:?}");
        for secret in [
            "pw-owner",
            "pw-app",
            "gsecret-x",
            "sk-secret-ai-key",
            "re_secret_key",
        ] {
            assert!(!printed.contains(secret), "{printed}");
        }
        assert!(printed.contains("google-id"), "{printed}");
        assert!(printed.contains("http://localhost:5173"), "{printed}");
        assert!(printed.contains("gemini-2.5-flash-lite"), "{printed}");
        assert!(printed.contains("30"), "{printed}");
    }

    #[test]
    fn ai_config_validation_and_empty_key_disables() {
        assert!(
            ai_config("", DEFAULT_AI_API_URL, DEFAULT_AI_MODEL, "")
                .unwrap()
                .is_none()
        );
        assert!(ai_config("   ", "bad-url", "", "9999").unwrap().is_none());

        let default_cfg = ai_config("key-1", "", "", "").unwrap().unwrap();
        assert_eq!(default_cfg.api_url, DEFAULT_AI_API_URL);
        assert_eq!(default_cfg.model, DEFAULT_AI_MODEL);
        assert_eq!(default_cfg.daily_limit, 30);

        assert_eq!(
            ai_config("key-1", "http://127.0.0.1:9999/chat", "m", "1")
                .unwrap()
                .unwrap()
                .daily_limit,
            1
        );
        assert_eq!(
            ai_config("key-1", "https://api.example/chat", "m", "1000")
                .unwrap()
                .unwrap()
                .daily_limit,
            1000
        );

        for bad_limit in ["0", "-1", "1001", "abc"] {
            assert!(
                ai_config("key-1", DEFAULT_AI_API_URL, DEFAULT_AI_MODEL, bad_limit).is_err(),
                "{bad_limit}"
            );
        }
        for bad_url in [
            "ftp://example.com",
            "https://",
            "https://api.example/chat completions",
        ] {
            assert!(
                ai_config("key-1", bad_url, DEFAULT_AI_MODEL, "30").is_err(),
                "{bad_url}"
            );
        }
    }

    #[test]
    fn signup_mode_parsing() {
        assert_eq!(signup_mode("").unwrap(), SignupMode::InviteOnly);
        assert_eq!(signup_mode("invite_only").unwrap(), SignupMode::InviteOnly);
        assert_eq!(signup_mode("public").unwrap(), SignupMode::Public);
        assert!(signup_mode("open").is_err());
    }

    #[test]
    fn email_config_validation() {
        assert!(email_config("", "", "").unwrap().is_none());
        assert!(email_config("   ", "bad", "ftp://bad").unwrap().is_none());

        let cfg = email_config("re_123", "Cash Flow <no-reply@example.com>", "")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.api_url, DEFAULT_RESEND_API_URL);
        assert_eq!(cfg.from, "Cash Flow <no-reply@example.com>");

        for bad_from in ["", "no-at", "a@b.com\r\nBcc: evil@x.com", "a@b.com\0"] {
            assert!(
                email_config("re_123", bad_from, "").is_err(),
                "{bad_from:?}"
            );
        }
        assert!(email_config("re_123", "a@b.com", "ftp://bad").is_err());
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
