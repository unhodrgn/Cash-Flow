use axum::{
    extract::State,
    http::{HeaderValue, StatusCode, header},
};

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db,
    domain::export::{ExportDocument, format_csv},
    error::{ErrorBody, InternalError},
};

fn attachment(filename: String) -> HeaderValue {
    HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .expect("date-based filename is a valid header value")
}

#[utoipa::path(
    get,
    path = "/api/v1/export/json",
    responses(
        (status = 200, description = "Full ledger backup in JSON format (excludes fx_rates and secrets)", body = ExportDocument),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn export_json(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 3], Vec<u8>), ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let (today, doc) = db::export::export_json(&mut tx, user.id).await?;
    tx.commit().await?;

    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| {
        tracing::error!(error = %e, "failed to serialize export json");
        ApiError::internal()
    })?;

    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (
                header::CONTENT_DISPOSITION,
                attachment(format!("cashflow-export-{today}.json")),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/export/csv",
    responses(
        (status = 200, description = "Read-only entries spreadsheet in CSV format", content_type = "text/csv", body = String),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn export_csv(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 3], String), ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let (today, rows) = db::export::csv_rows(&mut tx, user.id).await?;
    tx.commit().await?;

    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                attachment(format!("cashflow-entries-{today}.csv")),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        format_csv(&rows),
    ))
}
