use crate::{config::Config, error::AppError};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, time::Duration};
use uuid::Uuid;

const SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
const EXPECTED_ACTION: &str = "judge-books";
// Cloudflare's documented always-pass secret is used only by the checked-in local example.
const TEST_SECRET: &str = "1x0000000000000000000000000000000AA";

#[async_trait]
pub trait ChallengeVerifier: Send + Sync {
    async fn verify(&self, token: &str, remote_ip: Option<IpAddr>) -> Result<(), AppError>;
}

pub struct TurnstileClient {
    http: reqwest::Client,
    config: Config,
}

impl TurnstileClient {
    pub fn new(http: reqwest::Client, config: Config) -> Self {
        Self { http, config }
    }
}

#[derive(Serialize)]
struct SiteverifyRequest<'a> {
    secret: &'a str,
    response: &'a str,
    idempotency_key: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    remoteip: Option<IpAddr>,
}

#[derive(Deserialize)]
struct SiteverifyResponse {
    success: bool,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    action: String,
}

#[async_trait]
impl ChallengeVerifier for TurnstileClient {
    async fn verify(&self, token: &str, remote_ip: Option<IpAddr>) -> Result<(), AppError> {
        if token.is_empty() || token.len() > 2_048 {
            return Err(AppError::ChallengeFailed(
                "Complete the anti-bot check and try again.",
            ));
        }
        let payload = SiteverifyRequest {
            secret: self.config.turnstile_secret(),
            response: token,
            idempotency_key: Uuid::now_v7(),
            remoteip: remote_ip,
        };
        let mut last_response = None;
        for _ in 0..2 {
            let request = self.http.post(SITEVERIFY_URL).json(&payload);
            match tokio::time::timeout(Duration::from_secs(3), request.send()).await {
                Ok(Ok(response)) if response.status().is_success() => {
                    let verified: SiteverifyResponse = response.json().await.map_err(|_| {
                        AppError::ChallengeUnavailable(
                            "The anti-bot check is temporarily unavailable.",
                        )
                    })?;
                    let is_local_test = self.config.turnstile_secret() == TEST_SECRET;
                    if !verified.success
                        || (!is_local_test
                            && !valid_response(&verified, &self.config.turnstile_expected_hostname))
                    {
                        return Err(AppError::ChallengeFailed(
                            "Complete the anti-bot check and try again.",
                        ));
                    }
                    return Ok(());
                }
                Ok(Ok(response)) => last_response = Some(response.status()),
                Ok(Err(_)) | Err(_) => {}
            }
        }
        tracing::warn!(status = ?last_response, "turnstile verification unavailable");
        Err(AppError::ChallengeUnavailable(
            "The anti-bot check is temporarily unavailable.",
        ))
    }
}

fn valid_response(response: &SiteverifyResponse, expected_hostname: &str) -> bool {
    response.success && response.hostname == expected_hostname && response.action == EXPECTED_ACTION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_success_expected_hostname_and_action() {
        let valid = SiteverifyResponse {
            success: true,
            hostname: "books.example.com".into(),
            action: EXPECTED_ACTION.into(),
        };
        assert!(valid_response(&valid, "books.example.com"));
        assert!(!valid_response(&valid, "other.example.com"));

        let wrong_action = SiteverifyResponse {
            action: "login".into(),
            ..valid
        };
        assert!(!valid_response(&wrong_action, "books.example.com"));
    }

    #[test]
    fn test_secret_is_the_documented_local_always_pass_value() {
        assert_eq!(TEST_SECRET, "1x0000000000000000000000000000000AA");
    }
}
