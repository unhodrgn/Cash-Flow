use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::Semaphore;

use crate::{Config, auth::rate_limit::RateLimiter};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub rate_limiter: Arc<RateLimiter>,
    /// For OAuth token and userinfo calls; built without redirects (SSRF).
    pub http: reqwest::Client,
    /// Permits for argon2 hashes and verifies; see `argon2_permits`.
    pub argon2: Arc<Semaphore>,
}

/// One per CPU: each argon2 call holds ~19 MiB and a core, so a login burst must queue, not pile up.
pub fn argon2_permits() -> Arc<Semaphore> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get());
    Arc::new(Semaphore::new(n))
}
