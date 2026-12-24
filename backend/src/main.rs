use std::{net::SocketAddr, sync::Arc, time::Duration};

use cashflow_api::{
    AppState, Config, app, auth::rate_limit::RateLimiter, fx, notifications, state::argon2_permits,
};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let config = Config::from_env()?;
    // Lazy pools so the server starts even when the database is down; short
    // acquire timeout so /health answers 503 quickly instead of hanging 30 s.
    let pool_options = || PgPoolOptions::new().acquire_timeout(Duration::from_secs(3));

    // Migrations run as the owner; the API itself runs as the non-owner cashflow_app.
    let owner_pool = pool_options().connect_lazy(&config.database_url)?;
    if let Err(e) = sqlx::migrate!().run(&owner_pool).await {
        tracing::error!(error = %e, "database migrations failed");
    }
    let pool = pool_options().connect_lazy(&config.app_database_url)?;

    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "listening");
    let state = AppState {
        pool,
        config: Arc::new(config),
        rate_limiter: Arc::new(RateLimiter::default()),
        // Following redirects would let a provider response steer requests elsewhere (SSRF).
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()?,
        argon2: argon2_permits(),
    };
    tokio::spawn(fx::run(state.pool.clone(), state.http.clone()));
    tokio::spawn(notifications::run(state.pool.clone()));
    axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

/// Ctrl-C locally; SIGTERM from `docker stop` in production.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutting down");
}
