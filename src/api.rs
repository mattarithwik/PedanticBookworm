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
#[utoipa::path(post, path="/judge-my-books", request_body(content = String, content_type = "multipart/form-data"), responses((status=200, body=crate::domain::JudgeResponse),(status=400, body=crate::domain::ErrorEnvelope)))]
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
