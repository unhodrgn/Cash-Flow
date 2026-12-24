use axum::{Json, extract::State, http::StatusCode};
use uuid::Uuid;

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{
        self,
        notifications::{NotificationList, NotificationView},
    },
    error::{ErrorBody, InternalError},
    routes::ApiPath,
};

#[utoipa::path(
    get,
    operation_id = "list_notifications",
    path = "/api/v1/notifications",
    responses(
        (status = 200, description = "Latest in-app notifications and unread count", body = NotificationList),
        (status = 401, description = "Not signed in", body = ErrorBody),
        InternalError,
    )
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<NotificationList>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::notifications::sync_for_user(&mut tx, user.id).await?;
    let list = db::notifications::list(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(list))
}

#[utoipa::path(
    post,
    operation_id = "mark_notification_read",
    path = "/api/v1/notifications/{id}/read",
    params(("id" = Uuid, Path)),
    responses(
        (status = 200, description = "The notification marked as read", body = NotificationView),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        (status = 404, description = "not_found", body = ErrorBody),
        InternalError,
    )
)]
pub async fn mark_read(
    State(state): State<AppState>,
    user: CurrentUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<NotificationView>, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    let view = db::notifications::mark_read(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(view))
}

#[utoipa::path(
    post,
    operation_id = "mark_all_notifications_read",
    path = "/api/v1/notifications/read-all",
    responses(
        (status = 204, description = "All unread notifications marked as read"),
        (status = 401, description = "Not signed in", body = ErrorBody),
        (status = 403, description = "csrf_header_missing", body = ErrorBody),
        InternalError,
    )
)]
pub async fn mark_all_read(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<StatusCode, ApiError> {
    let mut tx = db::user_tx(&state.pool, user.id).await?;
    db::notifications::mark_all_read(&mut tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
