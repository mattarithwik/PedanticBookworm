use crate::{config::Config, error::AppError};
use axum::{extract::Request, http::header, middleware::Next, response::Response};
use subtle::ConstantTimeEq;
pub async fn bearer_auth(
    config: Config,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .unwrap_or("");
    if supplied
        .as_bytes()
        .ct_eq(config.service_key().as_bytes())
        .into()
    {
        Ok(next.run(request).await)
    } else {
        Err(AppError::Unauthorized(
            "A valid bearer credential is required.",
        ))
    }
}
