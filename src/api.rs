use crate::{
    auth, config::Config, error::AppError, pipeline::Pipeline, turnstile::ChallengeVerifier,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Multipart, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use utoipa::OpenApi;

const TURNSTILE_HEADER: &str = "x-turnstile-token";

#[derive(Clone)]
struct AppState {
    pipeline: Arc<Pipeline>,
    verifier: Arc<dyn ChallengeVerifier>,
    global_rate: Arc<Mutex<Vec<Instant>>>,
    client_rate: Arc<Mutex<HashMap<IpAddr, Vec<Instant>>>>,
    config: Config,
    requests: Arc<AtomicU64>,
    errors: Arc<AtomicU64>,
}
#[derive(OpenApi)]
#[openapi(
    paths(judge, web_judge, web_config),
    components(schemas(
        crate::domain::JudgeResponse,
        crate::domain::LibraryStats,
        crate::domain::ErrorEnvelope,
        WebConfig
    ))
)]
struct ApiDoc;

#[derive(serde::Serialize, utoipa::ToSchema)]
struct WebConfig {
    turnstile_site_key: String,
    max_image_bytes: usize,
    accepted_image_types: [&'static str; 3],
}

pub fn router(
    config: Config,
    pipeline: Arc<Pipeline>,
    verifier: Arc<dyn ChallengeVerifier>,
) -> Router {
    let body_limit = config.max_image_bytes.saturating_add(32_768);
    let state = AppState {
        pipeline,
        verifier,
        global_rate: Arc::new(Mutex::new(Vec::new())),
        client_rate: Arc::new(Mutex::new(HashMap::new())),
        config: config.clone(),
        requests: Arc::new(AtomicU64::new(0)),
        errors: Arc::new(AtomicU64::new(0)),
    };
    let protected = Router::new()
        .route("/judge-my-books", post(judge))
        .route("/metrics", get(metrics))
        .layer(middleware::from_fn(move |request, next| {
            auth::bearer_auth(config.clone(), request, next)
        }));
    Router::new()
        .merge(protected)
        .route("/api/judge-my-books", post(web_judge))
        .route("/api/web-config", get(web_config))
        .route("/health/live", get(|| async { StatusCode::NO_CONTENT }))
        .route("/health/ready", get(|| async { StatusCode::NO_CONTENT }))
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        .fallback(get(static_file))
        .layer(middleware::from_fn(security_headers))
        .layer(DefaultBodyLimit::max(body_limit))
        .with_state(state)
}

async fn static_file(uri: Uri) -> Response {
    let relative = match uri.path() {
        "/" => "index.html",
        path if path.starts_with("/assets/") => path.trim_start_matches('/'),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if relative.contains("..") || relative.contains('\\') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let path = std::path::Path::new("public").join(relative);
    let Ok(bytes) = std::fs::read(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content_type = match std::path::Path::new(relative)
        .extension()
        .and_then(|value| value.to_str())
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, content_type)], bytes).into_response()
}

async fn security_headers(request: axum::extract::Request, next: middleware::Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self' https://challenges.cloudflare.com; frame-src https://challenges.cloudflare.com; connect-src 'self' https://challenges.cloudflare.com; img-src 'self' blob: data:; style-src 'self'; font-src 'self'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'",
        ),
    );
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(self), microphone=(), geolocation=()"),
    );
    response
}

#[utoipa::path(get, path = "/api/web-config", responses((status = 200, body = WebConfig)))]
async fn web_config(State(state): State<AppState>) -> Json<WebConfig> {
    Json(WebConfig {
        turnstile_site_key: state.config.turnstile_site_key.clone(),
        max_image_bytes: state.config.max_image_bytes,
        accepted_image_types: ["image/jpeg", "image/png", "image/webp"],
    })
}
async fn metrics(State(state): State<AppState>) -> String {
    format!(
        "# TYPE pedantic_bookworm_requests_total counter\npedantic_bookworm_requests_total {}\n# TYPE pedantic_bookworm_errors_total counter\npedantic_bookworm_errors_total {}\n",
        state.requests.load(Ordering::Relaxed),
        state.errors.load(Ordering::Relaxed)
    )
}
#[utoipa::path(
    post,
    path = "/judge-my-books",
    request_body(content = String, content_type = "multipart/form-data"),
    responses(
        (status = 200, body = crate::domain::JudgeResponse),
        (status = 400, body = crate::domain::ErrorEnvelope),
        (status = 401, body = crate::domain::ErrorEnvelope),
        (status = 413, body = crate::domain::ErrorEnvelope),
        (status = 415, body = crate::domain::ErrorEnvelope),
        (status = 422, body = crate::domain::ErrorEnvelope),
        (status = 429, body = crate::domain::ErrorEnvelope),
        (status = 502, body = crate::domain::ErrorEnvelope),
        (status = 504, body = crate::domain::ErrorEnvelope),
        (status = 500, body = crate::domain::ErrorEnvelope)
    )
)]
async fn judge(
    State(state): State<AppState>,
    multipart: Multipart,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    track_result(&state, judge_trusted(&state, multipart).await)
}

async fn judge_trusted(
    state: &AppState,
    multipart: Multipart,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    check_global_rate(state).await?;
    process_image(state, multipart).await
}

#[utoipa::path(
    post,
    path = "/api/judge-my-books",
    params(("X-Turnstile-Token" = String, Header, description = "Single-use Cloudflare Turnstile token")),
    request_body(content = String, content_type = "multipart/form-data"),
    responses(
        (status = 200, body = crate::domain::JudgeResponse),
        (status = 400, body = crate::domain::ErrorEnvelope),
        (status = 403, body = crate::domain::ErrorEnvelope),
        (status = 413, body = crate::domain::ErrorEnvelope),
        (status = 415, body = crate::domain::ErrorEnvelope),
        (status = 422, body = crate::domain::ErrorEnvelope),
        (status = 429, body = crate::domain::ErrorEnvelope),
        (status = 503, body = crate::domain::ErrorEnvelope),
        (status = 504, body = crate::domain::ErrorEnvelope)
    )
)]
async fn web_judge(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    state.requests.fetch_add(1, Ordering::Relaxed);
    let result = async {
        let ip = client_ip(&state.config, &headers, Some(peer));
        check_client_rate(&state, ip).await?;
        let token = headers
            .get(TURNSTILE_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        state.verifier.verify(token, Some(ip)).await?;
        check_global_rate(&state).await?;
        process_image(&state, multipart).await
    }
    .await;
    if result.is_err() {
        state.errors.fetch_add(1, Ordering::Relaxed);
    }
    result
}

fn track_result(
    state: &AppState,
    result: Result<Json<crate::domain::JudgeResponse>, AppError>,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    state.requests.fetch_add(1, Ordering::Relaxed);
    if result.is_err() {
        state.errors.fetch_add(1, Ordering::Relaxed);
    }
    result
}

async fn check_global_rate(state: &AppState) -> Result<(), AppError> {
    let mut rate = state.global_rate.lock().await;
    let now = Instant::now();
    rate.retain(|at| now.duration_since(*at) < Duration::from_secs(60));
    if rate.len() >= state.config.rate_limit_per_minute as usize + 5 {
        return Err(AppError::RateLimited("Rate limit exceeded."));
    }
    rate.push(now);
    Ok(())
}

async fn check_client_rate(state: &AppState, ip: IpAddr) -> Result<(), AppError> {
    let mut clients = state.client_rate.lock().await;
    let now = Instant::now();
    clients.retain(|_, attempts| {
        attempts.retain(|at| now.duration_since(*at) < Duration::from_secs(60));
        !attempts.is_empty()
    });
    let attempts = clients.entry(ip).or_default();
    let limit = state.config.public_rate_limit_per_minute + state.config.public_rate_limit_burst;
    if attempts.len() >= limit as usize {
        return Err(AppError::RateLimited(
            "Too many judgments from this visitor; try again shortly.",
        ));
    }
    attempts.push(now);
    Ok(())
}

fn client_ip(config: &Config, headers: &HeaderMap, peer: Option<SocketAddr>) -> IpAddr {
    let forwarded = config.client_ip_header.as_ref().and_then(|name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .and_then(|value| value.trim().parse().ok())
    });
    forwarded
        .or_else(|| peer.map(|address| address.ip()))
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
}

async fn process_image(
    state: &AppState,
    mut multipart: Multipart,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    let mut image = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::BadRequest("Malformed multipart request."))?
    {
        if field.name() != Some("bookshelf_image") || image.is_some() {
            return Err(AppError::BadRequest(
                "Provide exactly one bookshelf_image field.",
            ));
        }
        let mut bytes = Vec::new();
        let mut field = field;
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|_| AppError::BadRequest("Malformed multipart request."))?
        {
            if bytes.len() + chunk.len() > state.config.max_image_bytes {
                return Err(AppError::PayloadTooLarge(
                    "The image exceeds the upload limit.",
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        image = Some(bytes);
    }
    let image = image.ok_or(AppError::BadRequest("A bookshelf_image field is required."))?;
    state.pipeline.judge(image).await.map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        domain::{BookDetection, DetectedBook, EnrichedBook, LibraryStats},
        gemini::AiProvider,
        google_books::BooksProvider,
    };
    use async_trait::async_trait;
    use axum::{
        body::Body,
        http::{Request, header},
    };
    use http_body_util::BodyExt;
    use secrecy::SecretString;
    use tower::ServiceExt;

    struct ValidChallenge;

    #[async_trait]
    impl ChallengeVerifier for ValidChallenge {
        async fn verify(&self, token: &str, _remote_ip: Option<IpAddr>) -> Result<(), AppError> {
            if token == "valid-token" {
                Ok(())
            } else {
                Err(AppError::ChallengeFailed("Challenge failed."))
            }
        }
    }

    struct FakeAi;

    #[async_trait]
    impl AiProvider for FakeAi {
        async fn extract(&self, _image: &str) -> Result<BookDetection, AppError> {
            Ok(BookDetection {
                is_bookshelf: true,
                total_book_count: 1,
                books: vec![DetectedBook {
                    title: "Dune".into(),
                    author: Some("Frank Herbert".into()),
                }],
            })
        }

        async fn critique(
            &self,
            _books: &[String],
            _enriched: &[EnrichedBook],
            _stats: &LibraryStats,
            _sampled: bool,
        ) -> Result<String, AppError> {
            Ok("Read Ulysses.".into())
        }
    }

    struct EmptyBooks;

    #[async_trait]
    impl BooksProvider for EmptyBooks {
        async fn enrich(&self, _books: Vec<DetectedBook>) -> Vec<EnrichedBook> {
            Vec::new()
        }
    }

    fn config() -> Config {
        Config {
            gemini_api_key: SecretString::from("gemini"),
            google_books_api_key: SecretString::from("google"),
            service_api_key: SecretString::from("service"),
            turnstile_site_key: "test-site-key".into(),
            turnstile_secret_key: SecretString::from("test-secret"),
            turnstile_expected_hostname: "localhost".into(),
            vision_model: "vision".into(),
            persona_model: "persona".into(),
            max_image_bytes: 10_485_760,
            max_image_pixels: 40_000_000,
            max_books_to_enrich: 10,
            request_timeout_seconds: 30,
            google_timeout_seconds: 3,
            rate_limit_per_minute: 30,
            public_rate_limit_per_minute: 3,
            public_rate_limit_burst: 2,
            max_in_flight_requests: 20,
            client_ip_header: None,
        }
    }

    fn app_with_config(config: Config) -> Router {
        let pipeline = Arc::new(Pipeline::new(
            Arc::new(FakeAi),
            Arc::new(EmptyBooks),
            config.clone(),
        ));
        router(config, pipeline, Arc::new(ValidChallenge)).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.1:1234".parse::<SocketAddr>().unwrap(),
            ),
        )
    }

    fn app() -> Router {
        app_with_config(config())
    }

    fn valid_png() -> Vec<u8> {
        let mut png = Vec::new();
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    fn multipart_body(image: &[u8]) -> (String, Vec<u8>) {
        let boundary = "pedantic-bookworm-test";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"bookshelf_image\"; filename=\"shelf.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(image);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (boundary.into(), body)
    }

    fn duplicate_multipart_body(image: &[u8]) -> (String, Vec<u8>) {
        let (boundary, mut body) = multipart_body(image);
        body.truncate(body.len() - format!("\r\n--{boundary}--\r\n").len());
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"bookshelf_image\"; filename=\"again.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(image);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (boundary, body)
    }

    fn multipart_request(boundary: &str, body: Vec<u8>) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/judge-my-books")
            .header(header::AUTHORIZATION, "Bearer service")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    }

    fn public_multipart_request(
        boundary: &str,
        body: Vec<u8>,
        token: Option<&str>,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/judge-my-books")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            );
        if let Some(token) = token {
            builder = builder.header(TURNSTILE_HEADER, token);
        }
        builder.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    async fn authenticated_multipart_request_returns_a_judgment() {
        let (boundary, body) = multipart_body(&valid_png());
        let request = multipart_request(&boundary, body);
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload = response.into_body().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(value["detected_books"], serde_json::json!(["Dune"]));
        assert_eq!(value["library_stats"]["books_enriched"], 0);
    }

    #[tokio::test]
    async fn missing_bearer_credential_is_rejected() {
        let request = Request::builder()
            .method("POST")
            .uri("/judge-my-books")
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn public_request_requires_a_valid_challenge() {
        let (boundary, body) = multipart_body(&valid_png());
        let response = app()
            .oneshot(public_multipart_request(&boundary, body, None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn public_request_returns_a_judgment_after_challenge() {
        let (boundary, body) = multipart_body(&valid_png());
        let response = app()
            .oneshot(public_multipart_request(
                &boundary,
                body,
                Some("valid-token"),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
    }

    #[tokio::test]
    async fn web_config_contains_only_public_settings() {
        let request = Request::builder()
            .uri("/api/web-config")
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload = response.into_body().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(value["turnstile_site_key"], "test-site-key");
        assert!(value.get("turnstile_secret_key").is_none());
    }

    #[tokio::test]
    async fn public_rate_limit_is_per_client_and_sets_retry_after() {
        let mut limited = config();
        limited.public_rate_limit_per_minute = 1;
        limited.public_rate_limit_burst = 0;
        let app = app_with_config(limited);

        let (boundary, body) = multipart_body(&valid_png());
        let first = app
            .clone()
            .oneshot(public_multipart_request(
                &boundary,
                body,
                Some("valid-token"),
            ))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);

        let (boundary, body) = multipart_body(&valid_png());
        let second = app
            .oneshot(public_multipart_request(
                &boundary,
                body,
                Some("valid-token"),
            ))
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(second.headers().get(header::RETRY_AFTER).unwrap(), "60");
    }

    #[tokio::test]
    async fn duplicate_image_field_is_rejected() {
        let (boundary, body) = duplicate_multipart_body(&valid_png());
        let request = multipart_request(&boundary, body);
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn unsupported_image_bytes_are_rejected() {
        let (boundary, body) = multipart_body(b"not an image");
        let response = app()
            .oneshot(multipart_request(&boundary, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }

    #[tokio::test]
    async fn missing_image_field_is_rejected() {
        let boundary = "pedantic-bookworm-test";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nhello\r\n--{boundary}--\r\n"
        )
        .into_bytes();
        let response = app()
            .oneshot(multipart_request(boundary, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
