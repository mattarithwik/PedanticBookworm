use std::{env, num::ParseIntError};

use secrecy::{ExposeSecret, SecretString};
use thiserror::Error;

#[derive(Clone)]
pub struct Config {
    pub openai_api_key: SecretString,
    pub google_books_api_key: SecretString,
    pub service_api_key: SecretString,
    pub vision_model: String,
    pub persona_model: String,
    pub max_image_bytes: usize,
    pub max_image_pixels: u64,
    pub max_books_to_enrich: usize,
    pub request_timeout_seconds: u64,
    pub google_timeout_seconds: u64,
    pub rate_limit_per_minute: u32,
    pub max_in_flight_requests: usize,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("required environment variable {0} is not set")]
    Missing(&'static str),
    #[error("invalid numeric value for {name}: {source}")]
    Number {
        name: &'static str,
        source: ParseIntError,
    },
    #[error("configuration value {0} must be greater than zero")]
    Zero(&'static str),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let config = Self {
            openai_api_key: SecretString::from(required("OPENAI_API_KEY")?),
            google_books_api_key: SecretString::from(required("GOOGLE_BOOKS_API_KEY")?),
            service_api_key: SecretString::from(required("SERVICE_API_KEY")?),
            vision_model: optional("OPENAI_VISION_MODEL", "gpt-5.6-terra"),
            persona_model: optional("OPENAI_PERSONA_MODEL", "gpt-5.6-luna"),
            max_image_bytes: number("MAX_IMAGE_BYTES", 10_485_760)?,
            max_image_pixels: number("MAX_IMAGE_PIXELS", 40_000_000)?,
            max_books_to_enrich: number("MAX_BOOKS_TO_ENRICH", 10)?,
            request_timeout_seconds: number("REQUEST_TIMEOUT_SECONDS", 30)?,
            google_timeout_seconds: number("GOOGLE_TIMEOUT_SECONDS", 3)?,
            rate_limit_per_minute: number("RATE_LIMIT_PER_MINUTE", 30)?,
            max_in_flight_requests: number("MAX_IN_FLIGHT_REQUESTS", 20)?,
        };
        for (name, value) in [
            ("MAX_IMAGE_BYTES", config.max_image_bytes),
            ("MAX_BOOKS_TO_ENRICH", config.max_books_to_enrich),
            ("MAX_IN_FLIGHT_REQUESTS", config.max_in_flight_requests),
        ] {
            if value == 0 {
                return Err(ConfigError::Zero(name));
            }
        }
        for (name, value) in [
            ("MAX_IMAGE_PIXELS", config.max_image_pixels),
            ("REQUEST_TIMEOUT_SECONDS", config.request_timeout_seconds),
            ("GOOGLE_TIMEOUT_SECONDS", config.google_timeout_seconds),
        ] {
            if value == 0 {
                return Err(ConfigError::Zero(name));
            }
        }
        if config.rate_limit_per_minute == 0 {
            return Err(ConfigError::Zero("RATE_LIMIT_PER_MINUTE"));
        }
        Ok(config)
    }

    pub fn service_key(&self) -> &str {
        self.service_api_key.expose_secret()
    }
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    env::var(name).map_err(|_| ConfigError::Missing(name))
}
fn optional(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.into())
}
fn number<T: std::str::FromStr<Err = ParseIntError>>(
    name: &'static str,
    default: T,
) -> Result<T, ConfigError> {
    match env::var(name) {
        Ok(value) => value
            .parse()
            .map_err(|source| ConfigError::Number { name, source }),
        Err(_) => Ok(default),
    }
}
