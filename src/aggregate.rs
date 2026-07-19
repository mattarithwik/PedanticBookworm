use crate::domain::{EnrichedBook, LibraryStats};
use std::collections::BTreeMap;

pub fn statistics(total_detected: u32, sampled: bool, books: &[EnrichedBook]) -> LibraryStats {
    let pages: Vec<u32> = books
        .iter()
        .filter_map(|b| b.volume.page_count)
        .filter(|p| *p > 0)
        .collect();
    let ratings: Vec<f64> = books
        .iter()
        .filter_map(|b| b.volume.average_rating)
        .collect();
    let years: Vec<u16> = books
        .iter()
        .filter_map(|b| b.volume.published_date.as_deref())
        .filter_map(year)
        .collect();
    let mut votes: BTreeMap<String, f64> = BTreeMap::new();
    for book in books {
        if let Some(categories) = &book.volume.categories {
            if !categories.is_empty() {
                let share = 1.0 / categories.len() as f64;
                for category in categories {
                    *votes.entry(category.clone()).or_default() += share;
                }
            }
        }
    }
    let total_votes: f64 = votes.values().sum();
    let genre_distribution = if total_votes > 0.0 {
        votes
            .into_iter()
            .map(|(g, n)| (g, round_one(n * 100.0 / total_votes)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let primary_genre = genre_distribution
        .iter()
        .max_by(|(left_name, left), (right_name, right)| {
            left.total_cmp(right)
                .then_with(|| right_name.cmp(left_name))
        })
        .map(|(name, _)| name.clone());
    LibraryStats {
        total_detected,
        books_enriched: books.len() as u32,
        sampled,
        primary_genre,
        genre_distribution,
        average_pages: average_u32(&pages),
        average_rating: average_f64(&ratings),
        oldest_published_year: years.into_iter().min(),
    }
}
fn average_u32(values: &[u32]) -> Option<u32> {
    (!values.is_empty()).then(|| {
        (values.iter().map(|x| *x as f64).sum::<f64>() / values.len() as f64).round() as u32
    })
}
fn average_f64(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| round_one(values.iter().sum::<f64>() / values.len() as f64))
}
fn round_one(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
fn year(value: &str) -> Option<u16> {
    value
        .get(0..4)?
        .parse()
        .ok()
        .filter(|year: &u16| (1000..=9999).contains(year))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DetectedBook, EnrichedBook, VolumeInfo};
    #[test]
    fn tie_breaks_genres_alphabetically() {
        let books = vec![
            book(&["Z"], Some(100), Some(4.25), "2001"),
            book(&["A"], Some(101), Some(4.35), "1999-01"),
        ];
        let stats = statistics(2, false, &books);
        assert_eq!(stats.primary_genre.as_deref(), Some("A"));
        assert_eq!(stats.average_pages, Some(101));
        assert_eq!(stats.average_rating, Some(4.3));
        assert_eq!(stats.oldest_published_year, Some(1999));
    }

    #[test]
    fn categories_split_votes_evenly_and_ignore_missing_values() {
        let books = vec![
            book(&["Fiction", "Fantasy"], None, None, "not a date"),
            book(&["Fantasy"], None, None, "2020"),
        ];
        let stats = statistics(3, true, &books);
        assert_eq!(stats.primary_genre.as_deref(), Some("Fantasy"));
        assert_eq!(stats.genre_distribution.get("Fantasy"), Some(&75.0));
        assert_eq!(stats.genre_distribution.get("Fiction"), Some(&25.0));
        assert_eq!(stats.oldest_published_year, Some(2020));
        assert!(stats.sampled);
    }
    fn book(
        categories: &[&str],
        pages: Option<u32>,
        rating: Option<f64>,
        date: &str,
    ) -> EnrichedBook {
        EnrichedBook {
            detected: DetectedBook {
                title: "x".into(),
                author: None,
            },
            volume: VolumeInfo {
                title: None,
                authors: None,
                categories: Some(categories.iter().map(|x| (*x).into()).collect()),
                page_count: pages,
                average_rating: rating,
                published_date: Some(date.into()),
            },
        }
    }
}
