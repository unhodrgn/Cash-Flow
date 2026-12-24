use std::{convert::Infallible, time::Duration};

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Request, State},
    http::request::Parts,
};
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, import::ImportDbError},
    domain::{export::ExportDocument, import::ImportSummary},
    error::{ErrorBody, InternalError, JsonBodyErrors},
    routes::ApiJson,
};

/// About 100,000 entries at 450 bytes each, compact (overrides Axum's 2 MB default).
pub const IMPORT_BODY_LIMIT: usize = 50 * 1024 * 1024;

/// Each import can hold ~100 MiB and one pool connection for a minute or more, so others queue.
static IMPORT_PERMITS: Semaphore = Semaphore::const_new(2);

/// Time without any data: a stalled upload gives its permit back.
pub const IMPORT_STALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Time for the whole upload, so that a trickle cannot keep a permit: 50 MiB at about 60 kB/s.
const IMPORT_UPLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Autovacuum refreshes the planner statistics only about a minute after an import. Until then
/// reports on 20,000 new entries take seconds; a smaller import than this stays fast without it.
const ANALYZE_MIN_ENTRIES: usize = 1_000;

/// An extractor, so that the wait comes before the body is read into memory.
pub struct ImportPermit(#[allow(dead_code)] SemaphorePermit<'static>);

impl<S: Sync> FromRequestParts<S> for ImportPermit {
    type Rejection = Infallible;

    async fn from_request_parts(_: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let permit = IMPORT_PERMITS.acquire().await;
        Ok(Self(permit.expect("the semaphore is never closed")))
    }
}

/// `ApiJson` within `IMPORT_UPLOAD_TIMEOUT`. Not a tower layer: its clock would also count the wait
/// for a permit.
pub struct ImportBody(ExportDocument);

impl<S: Send + Sync> FromRequest<S> for ImportBody {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        tokio::time::timeout(IMPORT_UPLOAD_TIMEOUT, ApiJson::from_request(req, state))
            .await
            .map_err(|_| ApiError::upload_timeout())?
            .map(|ApiJson(doc)| Self(doc))
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/import",
    request_body = ExportDocument,
    responses(
        JsonBodyErrors,
        InternalError,
        (status = 200, description = "Import summary (imported and skipped counts)", body = ImportSummary),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 408, description = "upload_timeout", body = ErrorBody),
        (status = 409, description = "import_conflict", body = ErrorBody),
        (status = 422, description = "validation", body = ErrorBody),
    )
)]
pub async fn import_json(
    State(state): State<AppState>,
    user: CurrentUser,
    _permit: ImportPermit,
    ImportBody(doc): ImportBody,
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
    if summary.entries.imported >= ANALYZE_MIN_ENTRIES
        && let Err(e) = db::import::analyze_ledger(&state.pool).await
    {
        tracing::warn!(error = %e, "analyze after import failed");
    }
    Ok(Json(summary))
}
