use crate::domain::{ApiErrorBody, ErrorEnvelope};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(&'static str),
    #[error("{0}")]
    NonBook(&'static str),
    #[error("{0}")]
    Unauthorized(&'static str),
    #[error("{0}")]
    PayloadTooLarge(&'static str),
    #[error("{0}")]
    UnsupportedMedia(&'static str),
    #[error("{0}")]
    Unprocessable(&'static str),
    #[error("{0}")]
    RateLimited(&'static str),
    #[error("{0}")]
    ChallengeFailed(&'static str),
    #[error("{0}")]
    ChallengeUnavailable(&'static str),
    #[error("{0}")]
    Upstream(&'static str),
    #[error("{0}")]
    UpstreamTimeout(&'static str),
    #[error("internal error")]
    Internal,
}
impl AppError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest(_) | Self::NonBook(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::PayloadTooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMedia(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::ChallengeFailed(_) => StatusCode::FORBIDDEN,
            Self::ChallengeUnavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Upstream(_) => StatusCode::BAD_GATEWAY,
            Self::UpstreamTimeout(_) => StatusCode::GATEWAY_TIMEOUT,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "bad_request",
            Self::NonBook(_) => "non_book_image",
            Self::Unauthorized(_) => "unauthorized",
            Self::PayloadTooLarge(_) => "image_too_large",
            Self::UnsupportedMedia(_) => "invalid_image_format",
            Self::Unprocessable(_) => "invalid_image",
            Self::RateLimited(_) => "rate_limited",
            Self::ChallengeFailed(_) => "challenge_failed",
            Self::ChallengeUnavailable(_) => "challenge_unavailable",
            Self::Upstream(_) => "upstream_error",
            Self::UpstreamTimeout(_) => "upstream_timeout",
            Self::Internal => "internal_error",
        }
    }
}
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let request_id = Uuid::now_v7();
        let status = self.status();
        let message = self.to_string();
        let mut response = (
            status,
            Json(ErrorEnvelope {
                error: ApiErrorBody {
                    code: self.code().into(),
                    message,
                    request_id,
                },
            }),
        )
            .into_response();
        if matches!(self, Self::RateLimited(_)) {
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("60"),
            );
        }
        response
    }
}
