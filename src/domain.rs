use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BookDetection {
    pub is_bookshelf: bool,
    pub total_book_count: u32,
    pub books: Vec<DetectedBook>,
}
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DetectedBook {
    pub title: String,
    pub author: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct GoogleVolume {
    #[serde(rename = "volumeInfo")]
    pub volume_info: VolumeInfo,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub categories: Option<Vec<String>>,
    pub page_count: Option<u32>,
    pub average_rating: Option<f64>,
    pub published_date: Option<String>,
}
#[derive(Debug, Clone)]
pub struct EnrichedBook {
    pub detected: DetectedBook,
    pub volume: VolumeInfo,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LibraryStats {
    pub total_detected: u32,
    pub books_enriched: u32,
    pub sampled: bool,
    pub primary_genre: Option<String>,
    pub genre_distribution: BTreeMap<String, f64>,
    pub average_pages: Option<u32>,
    pub average_rating: Option<f64>,
    pub oldest_published_year: Option<u16>,
}
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct JudgeResponse {
    pub request_id: Uuid,
    pub detected_books: Vec<String>,
    pub library_stats: LibraryStats,
    pub professors_critique: String,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorEnvelope {
    pub error: ApiErrorBody,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    pub request_id: Uuid,
}
