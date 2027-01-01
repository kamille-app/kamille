//! The addresses of posters. TMDB says where its pictures are and in which sizes, and a
//! job stores that. Nothing here asks TMDB.
use crate::database::record;
use sqlx::{PgPool, types::Json};

pub struct Posters {
    prefix: String,
}

type Stored = (String, Json<Vec<String>>);

impl Posters {
    /// As it was last stored, or the usual address.
    pub async fn load(pool: &PgPool) -> sqlx::Result<Self> {
        let sql = "SELECT secure_base_url, poster_sizes FROM public.tmdb_configuration
                    WHERE id = 'images'";
        let stored: Option<Stored> = record(sql).fetch_optional(pool).await?;
        Ok(stored.map_or_else(
            || Self::new("https://image.tmdb.org/t/p/".into(), &[]),
            |(base, sizes)| Self::new(base, &sizes),
        ))
    }

    /// Nothing if it was stored more than 30 days ago, or never.
    pub async fn fresh(pool: &PgPool) -> sqlx::Result<Option<Self>> {
        let sql = "SELECT secure_base_url, poster_sizes FROM public.tmdb_configuration
                    WHERE id = 'images' AND fetched_at >= $1::timestamp - interval '30 days'";
        let stored: Option<Stored> = record(sql)
            .bind(chrono::Utc::now().naive_utc())
            .fetch_optional(pool)
            .await?;
        Ok(stored.map(|(base, sizes)| Self::new(base, &sizes)))
    }

    fn new(mut base: String, sizes: &[String]) -> Self {
        let size = ["w342", "w185", "original"]
            .into_iter()
            .find(|size| sizes.iter().any(|s| s == size))
            .or_else(|| sizes.last().map(String::as_str))
            .unwrap_or("w342");
        if !base.ends_with('/') {
            base.push('/');
        }
        base.push_str(size);
        Self { prefix: base }
    }

    pub fn url(&self, path: Option<&str>) -> Option<String> {
        let path = path.filter(|path| !path.is_empty())?;
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(format!("{}{slash}{path}", self.prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poster_has_the_best_size_that_is_offered() {
        let url = |sizes: &[&str], path| {
            let sizes: Vec<_> = sizes.iter().map(|s| s.to_string()).collect();
            Posters::new("https://pictures.test/p".into(), &sizes).url(Some(path))
        };
        for (sizes, size) in [
            (&["w185", "w342", "original"][..], "w342"),
            (&["w92", "original", "w185"], "w185"),
            (&["w92", "w780"], "w780"),
            (&[], "w342"),
        ] {
            let expected = format!("https://pictures.test/p/{size}/a.jpg");
            assert_eq!(url(sizes, "/a.jpg"), Some(expected.clone()));
            assert_eq!(url(sizes, "a.jpg"), Some(expected));
        }
        assert_eq!(url(&[], ""), None);
    }
}
