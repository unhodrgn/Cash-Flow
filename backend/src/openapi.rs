use utoipa::OpenApi;

use crate::routes::{
    accounts, auth, bills, budgets, categories, counterparties, entries, export, health, import,
    me, notifications, oauth, parse, planned_items, rates, reports, splits,
};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Cash Flow API",
        version = "0.1.0",
        description = "JSON API for the Cash Flow app"
    ),
    paths(
        health::health,
        me::get_me,
        me::patch_me,
        me::delete_me,
        accounts::create,
        accounts::list,
        accounts::update,
        entries::create,
        entries::list,
        parse::parse_entry,
        parse::parse_receipt,
        entries::to_confirm,
        entries::get,
        entries::update,
        entries::void,
        counterparties::create,
        counterparties::list,
        counterparties::update,
        splits::create_link_invite,
        splits::preview_link_invite,
        splits::accept_link_invite,
        splits::delete_link,
        splits::list,
        splits::accept,
        splits::decline,
        splits::apply_void,
        categories::list,
        categories::create,
        categories::update,
        budgets::get,
        budgets::upsert,
        budgets::delete,
        bills::list,
        bills::create,
        bills::update,
        bills::delete,
        bills::pay,
        bills::skip,
        planned_items::list,
        planned_items::create,
        planned_items::update,
        planned_items::delete,
        notifications::list,
        notifications::mark_read,
        notifications::mark_all_read,
        rates::list,
        rates::list_own,
        rates::save_own,
        rates::delete_own,
        rates::convert,
        reports::cash_flow,
        reports::consumption,
        reports::balance_sheet,
        reports::forecast,
        export::export_json,
        export::export_csv,
        import::import_json,
        auth::auth_config,
        auth::signup,
        auth::login,
        auth::logout,
        auth::logout_all,
        auth::verify_email,
        auth::resend_verification,
        auth::forgot_password,
        auth::reset_password,
        oauth::start,
        oauth::callback
    )
)]
struct ApiDoc;

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = ApiDoc::openapi();
    // utoipa copies the license from Cargo.toml, which has none (the owner has not chosen one).
    doc.info.license = None;
    doc
}
