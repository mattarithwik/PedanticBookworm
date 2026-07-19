use std::sync::Arc;

use pedantic_bookworm::{
    api, config::Config, google_books::GoogleBooksClient, openai::OpenAiClient, pipeline::Pipeline,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .json()
        .init();
    let config = Config::from_env()?;
    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(20)
        .build()?;
    let pipeline = Arc::new(Pipeline::new(
        Arc::new(OpenAiClient::new(http.clone(), config.clone())),
        Arc::new(GoogleBooksClient::new(http, config.clone())),
        config.clone(),
    ));
    let app = api::router(config, pipeline);
    let listener = TcpListener::bind("0.0.0.0:3000").await?;
    tracing::info!("listening on 0.0.0.0:3000");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
