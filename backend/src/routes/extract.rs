use std::error::Error;

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Path, Query, Request},
    http::{StatusCode, request::Parts},
};
use serde::de::DeserializeOwned;
use tower_http::timeout::TimeoutError;

use crate::ApiError;

/// `axum::Json` whose rejections (bad JSON, wrong content type, wrong shape) are `400 invalid_body` JSON,
/// `413 payload_too_large` past the body limit, or `408 upload_timeout` past a body timeout layer.
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(v)| ApiJson(v))
            .map_err(|e| {
                if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    ApiError::payload_too_large()
                } else if is_timeout(&e) {
                    ApiError::upload_timeout()
                } else {
                    ApiError::bad_request("invalid_body")
                }
            })
    }
}

fn is_timeout(e: &(dyn Error + 'static)) -> bool {
    e.is::<TimeoutError>() || e.source().is_some_and(is_timeout)
}

/// `axum::extract::Query` whose rejections are `400 invalid_query` JSON.
pub struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(v)| ApiQuery(v))
            .map_err(|_| ApiError::bad_request("invalid_query"))
    }
}

/// `axum::extract::Path` whose rejections are `404 not_found` JSON: a malformed id names nothing.
pub struct ApiPath<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for ApiPath<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(v)| ApiPath(v))
            .map_err(|_| ApiError::not_found())
    }
}
