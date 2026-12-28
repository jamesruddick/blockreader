use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chain::ChainError;
use index::SqlError;
use notes::{Entry, NotesError};
use serde_json::json;

pub type Result<T> = std::result::Result<T, ApiError>;

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    current: Option<Box<Entry>>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), current: None }
    }

    pub fn not_found(message: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid", message)
    }

    pub fn internal(message: &str) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }
}

impl From<SqlError> for ApiError {
    fn from(error: SqlError) -> Self {
        crate::log!("Index error: {error}");
        Self::internal(&crate::scanner::describe_sql(&error))
    }
}

impl From<ChainError> for ApiError {
    fn from(error: ChainError) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "unreadable", error.to_string())
    }
}

impl From<NotesError> for ApiError {
    fn from(error: NotesError) -> Self {
        let message = error.to_string();
        match error {
            NotesError::Conflict(current) => {
                Self { current: Some(current), ..Self::new(StatusCode::CONFLICT, "conflict", message) }
            }
            NotesError::NotFound => Self::new(StatusCode::NOT_FOUND, "not_found", message),
            NotesError::CannotUndo(_) => Self::new(StatusCode::CONFLICT, "cannot_undo", message),
            NotesError::TooLong | NotesError::Full => Self::invalid(message),
            _ => {
                crate::log!("Notes error: {message}");
                Self::internal(&message)
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let error = json!({ "code": self.code, "message": self.message, "current": self.current });
        (self.status, Json(json!({ "error": error }))).into_response()
    }
}
