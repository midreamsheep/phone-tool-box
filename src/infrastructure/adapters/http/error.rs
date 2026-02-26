use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::domain::AppError;

/// HTTP 错误信封：统一输出错误码、可读消息与 trace_id。
pub struct HttpError(pub AppError);

impl From<AppError> for HttpError {
    fn from(value: AppError) -> Self {
        Self(value)
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let trace_id = new_trace_id();
        let (status, code) = match &self.0 {
            AppError::PairNotFound(_) => (StatusCode::NOT_FOUND, "PAIR_NOT_FOUND"),
            AppError::PairCodeInvalid => (StatusCode::BAD_REQUEST, "PAIR_CODE_INVALID"),
            AppError::PairExpired => (StatusCode::GONE, "PAIR_EXPIRED"),
            AppError::PairRejected => (StatusCode::FORBIDDEN, "PAIR_REJECTED"),
            AppError::SessionInvalid => (StatusCode::UNAUTHORIZED, "SESSION_INVALID"),
            AppError::SessionExpired => (StatusCode::UNAUTHORIZED, "SESSION_EXPIRED"),
            AppError::SessionBoundConflict { .. } => {
                (StatusCode::CONFLICT, "SESSION_BOUND_CONFLICT")
            }
            AppError::PluginNotFound(_) => (StatusCode::NOT_FOUND, "PLUGIN_NOT_FOUND"),
            AppError::PluginDisabled(_) => (StatusCode::FORBIDDEN, "PLUGIN_DISABLED"),
            AppError::PluginPermissionDenied { .. } => {
                (StatusCode::FORBIDDEN, "PLUGIN_PERMISSION_DENIED")
            }
            AppError::PluginInstallFailed { .. } => {
                (StatusCode::BAD_REQUEST, "PLUGIN_INSTALL_FAILED")
            }
            AppError::InvalidAction { .. } => (StatusCode::BAD_REQUEST, "INVALID_ACTION"),
            AppError::CapabilityNotAvailable { .. } => {
                (StatusCode::BAD_REQUEST, "CAPABILITY_NOT_AVAILABLE")
            }
            AppError::CapabilityActionNotAllowed { .. } => {
                (StatusCode::FORBIDDEN, "CAPABILITY_ACTION_NOT_ALLOWED")
            }
            AppError::HotkeyConflict { .. } => (StatusCode::CONFLICT, "HOTKEY_CONFLICT"),
            AppError::InvalidHotkey { .. } => (StatusCode::BAD_REQUEST, "INVALID_HOTKEY"),
            AppError::PluginExecutableMissing { .. } => {
                (StatusCode::BAD_REQUEST, "PLUGIN_EXECUTABLE_MISSING")
            }
            AppError::PluginExecutionFailed { .. } => {
                (StatusCode::BAD_GATEWAY, "PLUGIN_EXECUTION_FAILED")
            }
            AppError::PluginProtocolInvalid { .. } => {
                (StatusCode::BAD_GATEWAY, "PLUGIN_PROTOCOL_INVALID")
            }
            AppError::MissingField(_) => (StatusCode::BAD_REQUEST, "MISSING_FIELD"),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
        };

        let body = Json(json!({
            "code": code,
            "message": self.0.to_string(),
            "trace_id": trace_id
        }));
        (status, body).into_response()
    }
}

fn new_trace_id() -> String {
    static TRACE_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = TRACE_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("t{ts:x}{seq:x}")
}
