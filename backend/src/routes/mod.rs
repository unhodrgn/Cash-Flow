pub(crate) mod accounts;
pub(crate) mod auth;
pub(crate) mod bills;
pub(crate) mod budgets;
pub(crate) mod categories;
pub(crate) mod counterparties;
pub(crate) mod entries;
pub(crate) mod export;
mod extract;
pub(crate) mod health;
pub(crate) mod import;
pub(crate) mod me;
pub(crate) mod notifications;
pub(crate) mod oauth;
pub(crate) mod parse;
pub(crate) mod planned_items;
pub(crate) mod rates;
pub(crate) mod reports;
pub(crate) mod splits;

pub use extract::{ApiJson, ApiPath, ApiQuery};

use axum::{
    Json, Router,
    routing::{delete, get, patch, post, put},
};

use crate::{ApiError, AppState};

/// `409 name_in_use` if the write broke one of the unique indexes on names.
pub(crate) fn name_in_use(e: sqlx::Error) -> ApiError {
    match e.as_database_error().and_then(|d| d.constraint()) {
        Some("accounts_name_key" | "counterparties_name_key" | "user_categories_name_key") => {
            ApiError::conflict("name_in_use")
        }
        _ => e.into(),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .route(
            "/me",
            get(me::get_me).patch(me::patch_me).delete(me::delete_me),
        )
        .route("/bills", get(bills::list).post(bills::create))
        .route("/bills/{id}", put(bills::update).delete(bills::delete))
        .route("/bills/{id}/pay", post(bills::pay))
        .route("/bills/{id}/skip", post(bills::skip))
        .route(
            "/planned-items",
            get(planned_items::list).post(planned_items::create),
        )
        .route(
            "/planned-items/{id}",
            put(planned_items::update).delete(planned_items::delete),
        )
        .route(
            "/budgets",
            get(budgets::get)
                .put(budgets::upsert)
                .delete(budgets::delete),
        )
        .route("/accounts", get(accounts::list).post(accounts::create))
        .route("/accounts/{id}", patch(accounts::update))
        .route("/entries", get(entries::list).post(entries::create))
        .route("/entries/parse", post(parse::parse_entry))
        .route(
            "/entries/parse-receipt",
            post(parse::parse_receipt).layer(axum::extract::DefaultBodyLimit::max(
                crate::domain::receipt::RECEIPT_BODY_LIMIT,
            )),
        )
        .route("/entries/to-confirm", get(entries::to_confirm))
        .route("/entries/{id}", get(entries::get).put(entries::update))
        .route("/entries/{id}/void", post(entries::void))
        .route(
            "/categories",
            get(categories::list).post(categories::create),
        )
        .route("/categories/{key}", patch(categories::update))
        .route(
            "/counterparties",
            get(counterparties::list).post(counterparties::create),
        )
        .route(
            "/counterparties/link-invites/{code}",
            get(splits::preview_link_invite),
        )
        .route(
            "/counterparties/link-invites/{code}/accept",
            post(splits::accept_link_invite),
        )
        .route("/counterparties/{id}", patch(counterparties::update))
        .route(
            "/counterparties/{id}/link-invite",
            post(splits::create_link_invite),
        )
        .route("/counterparties/{id}/link", delete(splits::delete_link))
        .route("/splits", get(splits::list))
        .route("/splits/{id}/accept", post(splits::accept))
        .route("/splits/{id}/decline", post(splits::decline))
        .route("/splits/{id}/apply-void", post(splits::apply_void))
        .route("/notifications", get(notifications::list))
        .route(
            "/notifications/read-all",
            post(notifications::mark_all_read),
        )
        .route("/notifications/{id}/read", post(notifications::mark_read))
        .route("/rates", get(rates::list))
        .route("/rates/own", get(rates::list_own).put(rates::save_own))
        .route("/rates/own/{id}", delete(rates::delete_own))
        .route("/rates/convert", get(rates::convert))
        .route("/reports/cash-flow", get(reports::cash_flow))
        .route("/reports/consumption", get(reports::consumption))
        .route("/reports/balance-sheet", get(reports::balance_sheet))
        .route("/reports/forecast", get(reports::forecast))
        .route("/export/json", get(export::export_json))
        .route("/export/csv", get(export::export_csv))
        .route(
            "/import",
            post(import::import_json).layer((
                axum::extract::DefaultBodyLimit::max(import::IMPORT_BODY_LIMIT),
                tower_http::timeout::RequestBodyTimeoutLayer::new(import::IMPORT_STALL_TIMEOUT),
            )),
        )
        .route("/auth/config", get(auth::auth_config))
        .route("/auth/signup", post(auth::signup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/logout-all", post(auth::logout_all))
        .route("/auth/verify-email", post(auth::verify_email))
        .route("/auth/resend-verification", post(auth::resend_verification))
        .route("/auth/forgot-password", post(auth::forgot_password))
        .route("/auth/reset-password", post(auth::reset_password))
        .route("/auth/oauth/{provider}/start", get(oauth::start))
        .route("/auth/oauth/{provider}/callback", get(oauth::callback))
        .route(
            "/openapi.json",
            get(|| async { Json(crate::openapi::openapi()) }),
        )
}
