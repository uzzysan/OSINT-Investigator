//! Service errors rendered as RFC 9457 problem responses. One mapping for
//! the whole REST surface, so every endpoint refuses the same way and the
//! `fix` string the service layer wrote for a self-correcting agent
//! survives to the caller verbatim.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::services::ServiceError;

/// A [`ServiceError`] that knows how to describe itself as an HTTP
/// problem. Handlers return `Result<Json<T>, ApiError>` and never touch
/// status codes themselves.
#[derive(Debug)]
pub(crate) struct ApiError(ServiceError);

impl From<ServiceError> for ApiError {
    fn from(err: ServiceError) -> Self {
        ApiError(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let err = self.0;
        let (status, title) = match &err {
            ServiceError::NotFound { .. } => (StatusCode::NOT_FOUND, "No such resource"),
            ServiceError::Validation { .. } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "The request was understood and refused",
            ),
            ServiceError::Conflict { .. } => (
                StatusCode::CONFLICT,
                "The request clashes with what is stored",
            ),
            ServiceError::ConfirmationRequired { .. } => (
                StatusCode::BAD_REQUEST,
                "A destructive operation was not confirmed",
            ),
            ServiceError::External { .. } => (StatusCode::BAD_GATEWAY, "An external lookup failed"),
            ServiceError::Inconsistent(_) | ServiceError::Store(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "The store failed")
            }
        };
        // `type` names the failure so a client can match on it without
        // parsing titles; the slug mirrors the api_not_found convention in
        // `router.rs`.
        let type_slug = match &err {
            ServiceError::NotFound { .. } => "not-found",
            ServiceError::Validation { .. } => "validation",
            ServiceError::Conflict { .. } => "conflict",
            ServiceError::ConfirmationRequired { .. } => "confirmation-required",
            ServiceError::External { .. } => "external",
            ServiceError::Inconsistent(_) | ServiceError::Store(_) => "internal",
        };
        let field = match &err {
            ServiceError::Validation { field, .. } => Some(field.clone()),
            _ => None,
        };
        let mut body = json!({
            "type": format!("https://osint.invalid/errors/{type_slug}"),
            "title": title,
            "status": status.as_u16(),
            "detail": err.to_string(),
        });
        if let Some(field) = field {
            body["field"] = json!(field);
        }
        if let Some(fix) = err.fix() {
            body["fix"] = json!(fix);
        }
        (status, Json(body)).into_response()
    }
}
