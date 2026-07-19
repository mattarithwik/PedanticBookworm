use crate::{
    config::Config,
    domain::{DetectedBook, EnrichedBook, GoogleVolume, VolumeInfo},
};
use async_trait::async_trait;
use futures::future::join_all;
use rand::Rng;
use reqwest::{Client, StatusCode};
use secrecy::ExposeSecret;
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;

#[async_trait]
pub trait BooksProvider: Send + Sync {
    async fn enrich(&self, books: Vec<DetectedBook>) -> Vec<EnrichedBook>;
}
pub struct GoogleBooksClient {
    http: Client,
    config: Config,
}
impl GoogleBooksClient {
    pub fn new(http: Client, config: Config) -> Self {
        Self { http, config }
    }
}
#[async_trait]
impl BooksProvider for GoogleBooksClient {
    async fn enrich(&self, books: Vec<DetectedBook>) -> Vec<EnrichedBook> {
        join_all(books.into_iter().map(|book| async move {
            self.lookup(book.clone()).await.map(|volume| EnrichedBook {
                detected: book,
                volume,
            })
        }))
        .await
        .into_iter()
        .flatten()
        .collect()
    }
}
impl GoogleBooksClient {
    async fn lookup(&self, book: DetectedBook) -> Option<VolumeInfo> {
        let q = match &book.author {
            Some(author) => format!("intitle:{} inauthor:{}", book.title, author),
            None => format!("intitle:{}", book.title),
        };
        for attempt in 0..3 {
            let response = self
                .http
                .get("https://www.googleapis.com/books/v1/volumes")
                .query(&[
                    ("q", q.as_str()),
                    ("key", self.config.google_books_api_key.expose_secret()),
                    ("printType", "books"),
                    ("maxResults", "5"),
                ])
                .timeout(Duration::from_secs(self.config.google_timeout_seconds))
                .send()
                .await;
            match response {
                Ok(response) if response.status().is_success() => {
                    let body: serde_json::Value = response.json().await.ok()?;
                    let volumes = body.get("items")?.as_array()?;
                    return volumes
                        .iter()
                        .filter_map(|value| {
                            serde_json::from_value::<GoogleVolume>(value.clone()).ok()
                        })
                        .map(|v| v.volume_info)
                        .max_by(|a, b| score(&book, a).total_cmp(&score(&book, b)))
                        .filter(|v| passes(&book, v));
                }
                Ok(response)
                    if response.status() == StatusCode::TOO_MANY_REQUESTS
                        || response.status().is_server_error() =>
                {
                    if attempt == 2 {
                        return None;
                    }
                    let retry_after = response
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                        .map(|seconds| seconds.saturating_mul(1000));
                    let delay = retry_after.unwrap_or_else(|| {
                        [100, 250, 500][attempt] + rand::rng().random_range(0..50)
                    });
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                _ => {
                    if attempt == 2 {
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis([100, 250, 500][attempt])).await;
                }
            }
        }
        None
    }
}
pub fn score(book: &DetectedBook, volume: &VolumeInfo) -> f64 {
    let title = similarity(&book.title, volume.title.as_deref().unwrap_or(""));
    let author = book.author.as_deref().map(|a| {
        volume
            .authors
            .as_ref()
            .map(|authors| authors.iter().map(|x| similarity(a, x)).fold(0.0, f64::max))
            .unwrap_or(0.0)
    });
    author.map_or(title, |a| title * 0.75 + a * 0.25)
}
pub fn passes(book: &DetectedBook, volume: &VolumeInfo) -> bool {
    let title = similarity(&book.title, volume.title.as_deref().unwrap_or(""));
    match book.author.as_ref() {
        Some(_) => score(book, volume) >= 0.80,
        None => title >= 0.88,
    }
}
pub fn similarity(left: &str, right: &str) -> f64 {
    let l = normalize(left);
    let r = normalize(right);
    if l.is_empty() || r.is_empty() {
        return 0.0;
    }
    strsim::normalized_levenshtein(&l, &r)
}
pub fn normalize(value: &str) -> String {
    let folded: String = value
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    let lowercase = folded.to_lowercase();
    let words: Vec<_> = lowercase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let words = if matches!(words.first().copied(), Some("a" | "an" | "the")) {
        &words[1..]
    } else {
        &words[..]
    };
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(title: &str, authors: &[&str]) -> VolumeInfo {
        VolumeInfo {
            title: Some(title.into()),
            authors: Some(authors.iter().map(|author| (*author).into()).collect()),
            categories: None,
            page_count: None,
            average_rating: None,
            published_date: None,
        }
    }

    #[test]
    fn normalization_removes_articles_punctuation_and_diacritics() {
        assert_eq!(normalize("The Cité of Brass!"), "cite of brass");
    }

    #[test]
    fn title_only_matching_uses_the_stricter_threshold() {
        let detected = DetectedBook {
            title: "Dune".into(),
            author: None,
        };
        assert!(passes(&detected, &volume("Dune", &["Frank Herbert"])));
        assert!(!passes(
            &detected,
            &volume("Dune Messiah", &["Frank Herbert"])
        ));
    }

    #[test]
    fn title_and_author_scores_are_weighted() {
        let detected = DetectedBook {
            title: "Dune".into(),
            author: Some("Frank Herbert".into()),
        };
        let exact = volume("Dune", &["Frank Herbert"]);
        let wrong_author = volume("Dune", &["Brian Herbert"]);
        assert!(score(&detected, &exact) > score(&detected, &wrong_author));
        assert!(passes(&detected, &exact));
    }
}
