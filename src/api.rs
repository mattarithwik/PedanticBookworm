use crate::{auth, config::Config, error::AppError, pipeline::Pipeline};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, State},
    http::StatusCode,
    middleware,
    routing::{get, post},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use utoipa::OpenApi;
#[derive(Clone)]
struct AppState {
    pipeline: Arc<Pipeline>,
    rate: Arc<Mutex<Vec<Instant>>>,
    config: Config,
    requests: Arc<AtomicU64>,
    errors: Arc<AtomicU64>,
}
#[derive(OpenApi)]
#[openapi(
    paths(judge),
    components(schemas(
        crate::domain::JudgeResponse,
        crate::domain::LibraryStats,
        crate::domain::ErrorEnvelope
    ))
)]
struct ApiDoc;
pub fn router(config: Config, pipeline: Arc<Pipeline>) -> Router {
    let body_limit = config.max_image_bytes.saturating_add(32_768);
    let state = AppState {
        pipeline,
        rate: Arc::new(Mutex::new(Vec::new())),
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
        .route("/health/live", get(|| async { StatusCode::NO_CONTENT }))
        .route("/health/ready", get(|| async { StatusCode::NO_CONTENT }))
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        .layer(DefaultBodyLimit::max(body_limit))
        .with_state(state)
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
    mut multipart: Multipart,
) -> Result<Json<crate::domain::JudgeResponse>, AppError> {
    state.requests.fetch_add(1, Ordering::Relaxed);
    let result = async {
        {
            let mut rate = state.rate.lock().await;
            let now = Instant::now();
            rate.retain(|at| now.duration_since(*at) < Duration::from_secs(60));
            if rate.len() >= state.config.rate_limit_per_minute as usize + 5 {
                return Err(AppError::RateLimited("Rate limit exceeded."));
            }
            rate.push(now);
        }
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
    .await;
    if result.is_err() {
        state.errors.fetch_add(1, Ordering::Relaxed);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        domain::{BookDetection, DetectedBook, EnrichedBook, LibraryStats},
        google_books::BooksProvider,
        openai::AiProvider,
    };
    use async_trait::async_trait;
    use axum::{
        body::Body,
        http::{Request, header},
    };
    use http_body_util::BodyExt;
    use secrecy::SecretString;
    use tower::ServiceExt;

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
            openai_api_key: SecretString::from("openai"),
            google_books_api_key: SecretString::from("google"),
            service_api_key: SecretString::from("service"),
            vision_model: "vision".into(),
            persona_model: "persona".into(),
            max_image_bytes: 10_485_760,
            max_image_pixels: 40_000_000,
            max_books_to_enrich: 10,
            request_timeout_seconds: 30,
            google_timeout_seconds: 3,
            rate_limit_per_minute: 30,
            max_in_flight_requests: 20,
        }
    }

    fn app() -> Router {
        let config = config();
        let pipeline = Arc::new(Pipeline::new(
            Arc::new(FakeAi),
            Arc::new(EmptyBooks),
            config.clone(),
        ));
        router(config, pipeline)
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
