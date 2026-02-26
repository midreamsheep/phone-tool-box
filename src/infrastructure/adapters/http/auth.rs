use axum::http::{HeaderMap, header};

use crate::{application::AppService, domain::AppError};

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ").map(str::trim)
}

fn non_empty_token(token: Option<&str>) -> Option<&str> {
    token.map(str::trim).filter(|it| !it.is_empty())
}

pub fn resolve_access_token(
    headers: &HeaderMap,
    body_token: Option<&str>,
    query_token: Option<&str>,
) -> Option<String> {
    non_empty_token(body_token)
        .or_else(|| non_empty_token(query_token))
        .or_else(|| bearer_token(headers))
        .map(ToOwned::to_owned)
}

/// 统一鉴权入口：
/// - 从 body/query/header 解析 access token；
/// - 验证 token 有效性。
pub async fn require_valid_access_token(
    service: &AppService,
    headers: &HeaderMap,
    body_token: Option<&str>,
    query_token: Option<&str>,
) -> Result<String, AppError> {
    let access_token =
        resolve_access_token(headers, body_token, query_token).ok_or(AppError::SessionInvalid)?;
    service.ensure_valid_access_token(&access_token).await?;
    Ok(access_token)
}
