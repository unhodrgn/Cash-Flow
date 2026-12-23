use axum::{Json, extract::State};

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, import::ImportDbError},
    domain::{export::ExportDocument, import::ImportSummary},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::ApiJson,
};

/// Allow up to 10 MB for multi-year JSON backups (overrides Axum's 2 MB default).
pub const IMPORT_BODY_LIMIT: usize = 10 * 1024 * 1024;

#[utoipa::path(
    post,
    path = "/api/v1/import",
    request_body = ExportDocument,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Import summary (imported and skipped counts)", body = ImportSummary),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 409, description = "import_conflict", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn import_json(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiJson(doc): ApiJson<ExportDocument>,
) -> Result<Json<ImportSummary>, ApiError> {
    let validated = crate::domain::import::validate(doc)?;
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let summary = db::import::import_ledger(&mut tx, user.id, &validated)
        .await
        .map_err(|e| match e {
            ImportDbError::Conflict => ApiError::conflict("import_conflict"),
            ImportDbError::Validation(field, reason) => {
                ApiError::validation([(field, reason)].into())
            }
            ImportDbError::Sqlx(sqlx_err) => sqlx_err.into(),
        })?;
    tx.commit().await?;
    Ok(Json(summary))
}
