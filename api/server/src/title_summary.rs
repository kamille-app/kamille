//! A film or a show in a few lines, as the website and the assistants show it, with the addresses
//! of its pictures.
use crate::{ApiError, database::PREPARE, js_trim, refreshes::Direct};
use axum::Extension;
use kamille_platform::database::Error;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

pub(crate) fn database(error: impl Into<Error>) -> ApiError {
    ApiError::database(error, "Failed to load watching records")
}

pub(crate) async fn images_for(
    pool: &PgPool,
    user: &str,
    direct: Option<&Extension<Direct>>,
) -> Result<Option<Images>, ApiError> {
    let images = Images::load(pool).await?;
    let Some(Extension(writer)) = direct.filter(|_| images.is_none()) else {
        return Ok(images);
    };
    writer.schedule(user, "refresh-images", json!({})).await?;
    let stale=sqlx::query_as("SELECT secure_base_url,poster_sizes,backdrop_sizes FROM tmdb_configuration WHERE id='images'")
        .persistent(*PREPARE).fetch_optional(pool).await.map_err(database)?;
    Ok(Some(stale.unwrap_or_else(|| Images {
        secure_base_url: "https://image.tmdb.org/t/p/".into(),
        poster_sizes: sqlx::types::Json(vec!["w342".into()]),
        backdrop_sizes: sqlx::types::Json(vec!["w780".into()]),
    })))
}

#[derive(FromRow)]
pub(crate) struct Images {
    secure_base_url: String,
    poster_sizes: sqlx::types::Json<Vec<String>>,
    backdrop_sizes: sqlx::types::Json<Vec<String>>,
}

impl Images {
    pub(crate) async fn for_catalogue(pool: &PgPool) -> Result<Self, ApiError> {
        let images = sqlx::query_as(
            "SELECT secure_base_url,poster_sizes,backdrop_sizes FROM tmdb_configuration
          WHERE id='images' AND fetched_at>(now() AT TIME ZONE 'UTC') - interval '180 days'",
        )
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(database)?;
        Ok(images.unwrap_or_else(|| Self {
            secure_base_url: "https://image.tmdb.org/t/p/".into(),
            poster_sizes: sqlx::types::Json(vec![]),
            backdrop_sizes: sqlx::types::Json(vec![]),
        }))
    }

    pub(crate) async fn load(pool: &PgPool) -> Result<Option<Self>, ApiError> {
        sqlx::query_as(
            "SELECT secure_base_url, poster_sizes, backdrop_sizes FROM tmdb_configuration
              WHERE id='images' AND fetched_at >= (now() AT TIME ZONE 'UTC') - interval '30 days'",
        )
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(database)
    }

    pub(crate) fn url(&self, path: &Value, backdrop: bool) -> Option<String> {
        let path = path.as_str().filter(|path| !path.is_empty())?;
        let (sizes, preference) = if backdrop {
            (&self.backdrop_sizes, ["w780", "w1280", "original"])
        } else {
            (&self.poster_sizes, ["w342", "w185", "original"])
        };
        let size = preference
            .into_iter()
            .find(|s| sizes.iter().any(|v| v == s))
            .or_else(|| sizes.last().map(String::as_str))
            .unwrap_or(preference[0]);
        let base = &self.secure_base_url;
        let separator = if base.ends_with('/') { "" } else { "/" };
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(format!("{base}{separator}{size}{slash}{path}"))
    }

    pub(crate) fn present(&self, mut title: Value) -> Value {
        title["posterUrl"] = json!(self.url(&title["posterPath"], false));
        title["backdropUrl"] = json!(self.url(&title["backdropPath"], true));
        let credits = title
            .as_object_mut()
            .unwrap()
            .remove("credits")
            .unwrap_or_default();
        let names: Vec<_> = credits
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|credit| credit["name"].as_str())
            .map(js_trim)
            .filter(|s| !s.is_empty())
            .collect();
        title["director"] = json!((!names.is_empty()).then(|| names.join(", ")));
        title
    }
}

pub(crate) const SUMMARY: &str = "jsonb_build_object(
    'id',t.id, 'kind',t.kind, 'tmdbId',t.tmdb_id, 'imdbId',t.imdb_id, 'title',t.title,
    'originalTitle',t.original_title, 'year',t.year, 'releaseDate',t.release_date,
    'overview',t.overview, 'posterPath',t.poster_path, 'backdropPath',t.backdrop_path,
    'credits',t.credits, 'runtimeMinutes',t.runtime_minutes, 'genres',coalesce(t.genres,'[]'),
    'detailFetched',t.detail_fetched_at IS NOT NULL, 'detailsExpired',t.blanked_at IS NOT NULL)";
