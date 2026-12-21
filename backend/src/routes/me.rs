use axum::{Json, extract::State};

use crate::{
    ApiError, AppState,
    auth::session::CurrentUser,
    db::{self, users::Me},
};

#[utoipa::path(
    get,
    path = "/api/v1/me",
    responses(
        (status = 200, description = "The signed-in user", body = Me),
        (status = 401, description = "Not signed in"),
    )
)]
pub async fn get_me(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Me>, ApiError> {
    let mut tx = db::app_tx(&state.pool).await?;
    Ok(Json(db::users::me(&mut tx, user.id).await?))
}
