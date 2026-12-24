use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use utoipa::{IntoResponses, ToSchema};

use crate::domain::RuleError;

/// Body of every error response, for the OpenAPI document; `ApiError::into_response` writes this shape.
#[derive(ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(ToSchema)]
pub struct ErrorDetail {
    /// snake_case; the frontend shows `errors.<code>` from i18n.
    pub code: String,
    /// English, for logs and developers; never shown to users.
    pub message: String,
    /// Field name → snake_case reason; present only when non-empty, never `null`.
    #[schema(nullable = false)]
    pub fields: Option<BTreeMap<String, String>>,
}

/// Errors any JSON `POST`/`PATCH`/`PUT` can return, for `responses(...)` in `#[utoipa::path]`.
/// List endpoint-specific responses after it: a later entry with the same status wins.
#[derive(IntoResponses)]
pub enum JsonBodyErrors {
    #[response(status = 400, description = "invalid_body")]
    InvalidBody(ErrorBody),
    #[response(status = 403, description = "csrf_header_missing")]
    CsrfHeaderMissing(ErrorBody),
    #[response(status = 413, description = "payload_too_large")]
    PayloadTooLarge(ErrorBody),
}

/// The 500 every endpoint can return, for `responses(...)` in `#[utoipa::path]`.
#[derive(IntoResponses)]
#[response(status = 500, description = "internal")]
pub struct InternalError(pub ErrorBody);

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// Field name → snake_case reason; serialized only when non-empty.
    pub fields: BTreeMap<&'static str, &'static str>,
    /// Seconds for the `Retry-After` header (429 only).
    pub retry_after: Option<u64>,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: &str) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            fields: BTreeMap::new(),
            retry_after: None,
        }
    }

    pub fn not_found() -> Self {
        Self::not_found_code("not_found")
    }

    pub fn not_found_code(code: &'static str) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, "Not found")
    }

    pub fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "Method not allowed",
        )
    }

    /// Generic 500. Log the underlying error before returning this; it never reaches the client.
    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Internal server error",
        )
    }

    pub fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "Authentication required",
        )
    }

    pub fn validation(fields: BTreeMap<&'static str, &'static str>) -> Self {
        Self {
            fields,
            ..Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation",
                "Validation failed",
            )
        }
    }

    pub fn conflict(code: &'static str) -> Self {
        Self::new(StatusCode::CONFLICT, code, "Conflict")
    }

    pub fn bad_request(code: &'static str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, "Bad request")
    }

    pub fn forbidden(code: &'static str) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, "Forbidden")
    }

    pub fn unauthorized(code: &'static str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, "Unauthorized")
    }

    pub fn payload_too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Payload too large",
        )
    }

    pub fn upload_timeout() -> Self {
        Self::new(
            StatusCode::REQUEST_TIMEOUT,
            "upload_timeout",
            "Upload took too long",
        )
    }

    pub fn too_many_requests(code: &'static str) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, code, "Too many requests")
    }

    pub fn bad_gateway(code: &'static str) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, code, "Upstream service error")
    }

    pub fn service_unavailable(code: &'static str) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, code, "Service unavailable")
    }

    /// `Retry-After` is whole seconds, rounded up, at least 1.
    pub fn rate_limited(retry_after: Duration) -> Self {
        Self {
            retry_after: Some(
                (retry_after.as_secs() + u64::from(retry_after.subsec_nanos() > 0)).max(1),
            ),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Too many requests",
            )
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "database error");
        Self::internal()
    }
}

impl From<RuleError> for ApiError {
    fn from(e: RuleError) -> Self {
        Self::validation(BTreeMap::from([(e.field, e.reason)]))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = json!({ "code": self.code, "message": self.message });
        if !self.fields.is_empty() {
            error["fields"] = json!(self.fields);
        }
        let mut res = (self.status, Json(json!({ "error": error }))).into_response();
        if let Some(secs) = self.retry_after {
            res.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        res
    }
}
