pub mod ai;
pub mod auth;
pub mod config;
pub mod db;
pub mod domain;
pub mod email;
pub mod error;
pub mod fx;
pub mod notifications;
pub mod openapi;
pub mod routes;
pub mod state;

use axum::http::{HeaderName, HeaderValue, Method, header};
use tower_http::cors::CorsLayer;

pub use config::Config;
pub use error::ApiError;
pub use state::AppState;

pub fn app(state: AppState) -> axum::Router {
    let origin: HeaderValue = state
        .config
        .frontend_origin
        .parse()
        .expect("APP_FRONTEND_ORIGIN is validated by Config::from_env");
    let cors = CorsLayer::new()
        .allow_origin([origin]) // list, not exact: exact echoes the origin to every caller
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("x-requested-with"),
            HeaderName::from_static("idempotency-key"),
        ]);

    axum::Router::new()
        .nest("/api/v1", routes::router())
        .fallback(|| async { ApiError::not_found() })
        .method_not_allowed_fallback(|| async { ApiError::method_not_allowed() })
        // Outside the nest, so it runs before method matching (a 405 would otherwise win).
        .layer(axum::middleware::from_fn(auth::csrf::require_csrf_header))
        .layer(cors)
        .with_state(state)
}
