use crate::{
    aggregate::statistics,
    config::Config,
    domain::{DetectedBook, JudgeResponse},
    error::AppError,
    google_books::BooksProvider,
    image_processing,
    openai::AiProvider,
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
    use rand::SeedableRng;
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
}
