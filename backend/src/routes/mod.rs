pub(crate) mod health;

use axum::{Json, Router, routing::get};

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/health", get(health::health)).route(
        "/openapi.json",
        get(|| async { Json(crate::openapi::openapi()) }),
    )
}
