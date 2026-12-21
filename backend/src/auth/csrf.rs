use axum::{
    extract::Request,
    http::Method,
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::ApiError;

/// Cross-site forms and simple fetches cannot set this header, so requiring it blocks CSRF.
pub async fn require_csrf_header(req: Request, next: Next) -> Response {
    let mutating = req.uri().path().starts_with("/api/v1/")
        && matches!(
            *req.method(),
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        );
    let ok = req
        .headers()
        .get("x-requested-with")
        .is_some_and(|v| v == "cashflow");
    if mutating && !ok {
        return ApiError::forbidden("csrf_header_missing").into_response();
    }
    next.run(req).await
}
