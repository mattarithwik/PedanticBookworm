use crate::{
    aggregate::statistics,
    config::Config,
    domain::{DetectedBook, JudgeResponse},
    error::AppError,
    gemini::AiProvider,
    google_books::BooksProvider,
    image_processing,
};
use rand::{Rng, seq::SliceRandom};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::sync::Semaphore;
pub struct Pipeline {
    ai: Arc<dyn AiProvider>,
    books: Arc<dyn BooksProvider>,
    config: Config,
    permits: Arc<Semaphore>,
}
impl Pipeline {
    pub fn new(ai: Arc<dyn AiProvider>, books: Arc<dyn BooksProvider>, config: Config) -> Self {
        let permits = Arc::new(Semaphore::new(config.max_in_flight_requests));
        Self {
            ai,
            books,
            config,
            permits,
        }
    }
    pub async fn judge(&self, bytes: Vec<u8>) -> Result<JudgeResponse, AppError> {
        let _permit = self
            .permits
            .clone()
            .try_acquire_owned()
            .map_err(|_| AppError::RateLimited("The service is busy; please retry shortly."))?;
        tokio::time::timeout(
            Duration::from_secs(self.config.request_timeout_seconds),
            self.judge_inner(bytes),
        )
        .await
        .map_err(|_| AppError::UpstreamTimeout("The request exceeded its safety timeout."))?
    }
    async fn judge_inner(&self, bytes: Vec<u8>) -> Result<JudgeResponse, AppError> {
        let image = image_processing::normalize(
            &bytes,
            self.config.max_image_bytes,
            self.config.max_image_pixels,
        )?;
        let detection = self.ai.extract(&image.data_url).await?;
        if !detection.is_bookshelf {
            return Err(AppError::NonBook(
                "That is not a bookshelf; even my spectacles can see that.",
            ));
        }
        let books = deduplicate(detection.books);
        let titles = books.iter().map(|b| b.title.clone()).collect::<Vec<_>>();
        let sampled = books.len() > self.config.max_books_to_enrich;
        let sample = sample_books(&books, self.config.max_books_to_enrich);
        let enriched = self.books.enrich(sample).await;
        let stats = statistics(
            detection.total_book_count.max(titles.len() as u32),
            sampled,
            &enriched,
        );
        let critique = self
            .ai
            .critique(&titles, &enriched, &stats, sampled)
            .await?;
        Ok(JudgeResponse {
            request_id: uuid::Uuid::now_v7(),
            detected_books: titles,
            library_stats: stats,
            professors_critique: critique,
        })
    }
}
pub fn deduplicate(books: Vec<DetectedBook>) -> Vec<DetectedBook> {
    let mut seen = HashSet::new();
    books
        .into_iter()
        .filter_map(|mut book| {
            book.title = book.title.split_whitespace().collect::<Vec<_>>().join(" ");
            book.author = book
                .author
                .map(|a| a.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|a| !a.is_empty());
            let key = format!(
                "{}\0{}",
                book.title.to_lowercase(),
                book.author.as_deref().unwrap_or("").to_lowercase()
            );
            (!book.title.is_empty() && seen.insert(key)).then_some(book)
        })
        .collect()
}
pub fn sample_books(books: &[DetectedBook], maximum: usize) -> Vec<DetectedBook> {
    sample_books_with_rng(books, maximum, &mut rand::rng())
}
pub fn sample_books_with_rng<R: Rng + ?Sized>(
    books: &[DetectedBook],
    maximum: usize,
    rng: &mut R,
) -> Vec<DetectedBook> {
    if books.len() <= maximum {
        return books.to_vec();
    }
    let mut indices: Vec<_> = (0..books.len()).collect();
    indices.shuffle(rng);
    indices.truncate(maximum);
    indices.sort_unstable();
    indices.into_iter().map(|i| books[i].clone()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        domain::{BookDetection, EnrichedBook, LibraryStats},
        gemini::AiProvider,
        google_books::BooksProvider,
    };
    use async_trait::async_trait;
    use rand::SeedableRng;
    use secrecy::SecretString;

    struct FakeAi;

    #[async_trait]
    impl AiProvider for FakeAi {
        async fn extract(&self, image: &str) -> Result<BookDetection, AppError> {
            assert!(image.starts_with("data:image/png;base64,"));
            Ok(BookDetection {
                is_bookshelf: true,
                total_book_count: 2,
                books: vec![
                    DetectedBook {
                        title: "Dune".into(),
                        author: Some("Frank Herbert".into()),
                    },
                    DetectedBook {
                        title: "Dune".into(),
                        author: Some("Frank Herbert".into()),
                    },
                ],
            })
        }

        async fn critique(
            &self,
            books: &[String],
            _enriched: &[EnrichedBook],
            stats: &LibraryStats,
            _sampled: bool,
        ) -> Result<String, AppError> {
            assert_eq!(books, ["Dune"]);
            assert_eq!(stats.total_detected, 2);
            Ok("A tolerable shelf; read Ulysses.".into())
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
    #[test]
    fn removes_whitespace_and_case_duplicates() {
        let found = deduplicate(vec![
            DetectedBook {
                title: " Dune ".into(),
                author: Some(" Frank  Herbert ".into()),
            },
            DetectedBook {
                title: "dune".into(),
                author: Some("frank herbert".into()),
            },
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Dune");
    }
    #[test]
    fn seeded_sampling_is_reproducible() {
        let books = (0..20)
            .map(|i| DetectedBook {
                title: i.to_string(),
                author: None,
            })
            .collect::<Vec<_>>();
        let mut first = rand::rngs::StdRng::seed_from_u64(7);
        let mut second = rand::rngs::StdRng::seed_from_u64(7);
        assert_eq!(
            sample_books_with_rng(&books, 10, &mut first)
                .iter()
                .map(|b| &b.title)
                .collect::<Vec<_>>(),
            sample_books_with_rng(&books, 10, &mut second)
                .iter()
                .map(|b| &b.title)
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn pipeline_deduplicates_and_continues_after_google_misses() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let pipeline = Pipeline::new(Arc::new(FakeAi), Arc::new(EmptyBooks), config());
        let response = pipeline.judge(png).await.unwrap();
        assert_eq!(response.detected_books, ["Dune"]);
        assert_eq!(response.library_stats.books_enriched, 0);
        assert_eq!(
            response.professors_critique,
            "A tolerable shelf; read Ulysses."
        );
    }
}
