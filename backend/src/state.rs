use std::sync::Arc;

use sqlx::PgPool;

use crate::{Config, auth::rate_limit::RateLimiter};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub rate_limiter: Arc<RateLimiter>,
    /// For OAuth token and userinfo calls; built without redirects (SSRF).
    pub http: reqwest::Client,
}
