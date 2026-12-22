pub(crate) mod accounts;
pub(crate) mod auth;
pub(crate) mod categories;
pub(crate) mod counterparties;
pub(crate) mod entries;
mod extract;
pub(crate) mod health;
pub(crate) mod me;
pub(crate) mod oauth;

pub use extract::ApiJson;

use axum::{
    Json, Router,
    routing::{get, post},
};

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .route("/me", get(me::get_me).patch(me::patch_me))
        .route("/accounts", get(accounts::list).post(accounts::create))
        .route("/entries", post(entries::create))
        .route("/categories", get(categories::list))
        .route(
            "/counterparties",
            get(counterparties::list).post(counterparties::create),
        )
        .route("/auth/signup", post(auth::signup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/logout-all", post(auth::logout_all))
        .route("/auth/oauth/{provider}/start", get(oauth::start))
        .route("/auth/oauth/{provider}/callback", get(oauth::callback))
        .route(
            "/openapi.json",
            get(|| async { Json(crate::openapi::openapi()) }),
        )
}
