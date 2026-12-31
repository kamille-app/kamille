//! Mobile diary reads use the stored TMDB image settings only. Neither a
//! catalog refresh nor a provider request should be triggered by a diary page.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use regex::Regex;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use std::sync::LazyLock;
use uuid::Uuid;

use crate::{
    ApiError, User,
    book_details::picture_id,
    mobile::not_found,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/diary", get(diary))
        .route("/api/v1/watching/diary/{id}", get(entry))
}

pub(crate) struct Posters {
    prefix: String,
}

impl Posters {
    pub(crate) async fn load(pool: &PgPool) -> Result<Self, ApiError> {
        let config: Option<(String, sqlx::types::Json<Vec<String>>)> =
            sqlx::query_as("SELECT secure_base_url, poster_sizes FROM tmdb_configuration LIMIT 1")
                .persistent(*crate::database::PREPARE)
                .fetch_optional(pool)
                .await
                .map_err(ApiError::mobile)?;
        let Some((base, sizes)) = config else {
            return Ok(Self {
                prefix: "https://image.tmdb.org/t/p/w342".into(),
            });
        };
        Ok(Self::new(base, &sizes))
    }

    pub(crate) fn new(mut base: String, sizes: &[String]) -> Self {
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

    pub(crate) fn url(&self, path: Option<&str>) -> Option<String> {
        let path = path.filter(|path| !path.is_empty())?;
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(format!("{}{slash}{path}", self.prefix))
    }
}

// The log foreign key alone does not enforce ownership of the shelf entry.
const ROWS: &str = r#"SELECT l.id, l.season_number, l.watched_on,
       to_char(l.logged_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS logged_at,
       l.rating, l.rewatch, l.review, l.tags, l.version, e.liked,
       t.id AS title_id, t.kind, t.title, t.year, t.runtime_minutes, t.poster_path, t.credits,
       coalesce(l.watched_on, DATE '0001-01-01') AS day, l.logged_at AS stamp
  FROM watch_logs l
  JOIN watch_entries e ON e.id = l.entry_id AND e.user_id = l.user_id
  JOIN screen_titles t ON t.id = e.title_id
 WHERE l.user_id = $1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL"#;

#[derive(FromRow)]
struct Log {
    id: Uuid,
    season_number: Option<i32>,
    watched_on: Option<NaiveDate>,
    logged_at: String,
    rating: Option<i16>,
    rewatch: bool,
    review: Option<String>,
    tags: Vec<String>,
    version: i32,
    liked: bool,
    title_id: Uuid,
    kind: String,
    title: String,
    year: Option<i32>,
    runtime_minutes: Option<i32>,
    poster_path: Option<String>,
    credits: Option<Value>,
    keys: Vec<String>,
}

impl Log {
    fn present(&self, posters: &Posters) -> Value {
        let poster = posters.url(self.poster_path.as_deref());
        let directors: Vec<_> = self
            .credits
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|person| person.get("name")?.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        json!({
            "id": self.id,
            "title": {
                "id": self.title_id, "kind": self.kind, "title": self.title,
                "year": self.year, "directors": directors, "runtimeMinutes": self.runtime_minutes,
                "posterUrl": poster, "posterId": poster.as_deref().map(picture_id),
                "isFavorite": self.liked
            },
            "seasonNumber": self.season_number, "watchedOn": self.watched_on,
            "loggedAt": self.logged_at, "rating": self.rating.map(|n| f64::from(n) / 2.0),
            "isRewatch": self.rewatch, "review": self.review, "tags": self.tags,
            "version": self.version
        })
    }
}

pub(crate) async fn entry(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || not_found("Diary entry not found.");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    let row = sqlx::query_as::<_, Log>(&format!(
        "SELECT d.*, ARRAY[]::text[] AS keys FROM ({ROWS} AND l.id = $2) d"
    ))
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(row) = row else {
        return Ok(missing());
    };
    Ok(Json(row.present(&Posters::load(&pool).await?)).into_response())
}

fn encode(parts: &[String]) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(parts).unwrap())
}

fn cursor(raw: &str) -> Option<Vec<String>> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$").unwrap()
    });
    let parts: Vec<String> = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    let [list, sort, extra @ .., day, time, id] = parts.as_slice() else {
        return None;
    };
    if list != "diary"
        || !DAY.is_match(day)
        || !is_timestamp(time)
        || Uuid::parse_str(id).ok()?.to_string() != *id
        || encode(&parts) != raw
    {
        return None;
    }
    match (sort.as_str(), extra) {
        ("watched", []) => Some(parts),
        ("rating", [n]) if (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) => {
            Some(parts)
        }
        ("title", [title]) if !title.contains('\0') => Some(parts),
        _ => None,
    }
}

struct Page<'a> {
    limit: usize,
    after: Option<Vec<String>>,
    kind: Option<&'a str>,
    from: Option<&'a str>,
    to: Option<&'a str>,
    sort: &'a str,
}

fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
    let mut issues = Vec::new();
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let raw_cursor = param(params, "cursor");
    let after = raw_cursor.and_then(cursor);
    if raw_cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let kind = param(params, "kind");
    if !matches!(kind, None | Some("movie" | "tv")) {
        issues.push(json!({"path": "kind", "message": "kind must be one of movie, tv"}));
    }
    let from = param(params, "from");
    let to = param(params, "to");
    for (name, value) in [("from", from), ("to", to)] {
        if let Some(day) = value
            && (day.len() != 10
                || !("1900-01-01"..="2100-12-31").contains(&day)
                || !NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok_and(|d| d.to_string() == day))
        {
            issues.push(json!({"path": name, "message": format!("{name} must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31")}));
        }
    }
    let sort = param(params, "sort").unwrap_or("watched");
    if !matches!(sort, "watched" | "rating" | "title") {
        issues
            .push(json!({"path": "sort", "message": "sort must be one of watched, rating, title"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(issues);
    };
    if let (Some(start), Some(end)) = (from, to)
        && start > end
    {
        return Err(vec![
            json!({"path":"from", "message":"from must not be after to"}),
        ]);
    }
    if after.as_ref().is_some_and(|parts| parts[1] != sort) {
        return Err(vec![
            json!({"path":"cursor", "message":"cursor must be a nextCursor from this list and sort"}),
        ]);
    }
    Ok(Page {
        limit,
        after,
        kind,
        from,
        to,
        sort,
    })
}

// Preserve the microsecond order for cursor comparisons. The response itself
// carries only the milliseconds exposed by a JS Date. Only constants vary in SQL.
fn list_sql(sort: &str) -> String {
    let (key, order, before, same) = match sort {
        "rating" => (
            "coalesce(rating,0)::text,",
            "coalesce(rating,0) DESC,",
            "coalesce(rating,0) < $5[1]::integer OR",
            "coalesce(rating,0) = $5[1]::integer AND",
        ),
        "title" => (
            "lower(title),",
            "lower(title),",
            "lower(title) > $5[1] OR",
            "lower(title) = $5[1] AND",
        ),
        _ => ("", "", "", ""),
    };
    // First key is the optional title/rating, then day, timestamp, id.
    format!(
        "WITH diary AS ({ROWS}
        AND ($2::text IS NULL OR e.kind = $2)
        AND ($3::text IS NULL OR l.watched_on >= $3::date)
        AND ($4::text IS NULL OR l.watched_on <= $4::date))
      SELECT diary.*, ARRAY['diary', $6::text, {key} day::text,
                 to_char(stamp, 'YYYY-MM-DD HH24:MI:SS.US'), id::text] AS keys
      FROM diary WHERE $5::text[] IS NULL OR {before} ({same}
         ((day,stamp) < ($5[2]::date,$5[3]::timestamp) OR
         ((day,stamp) = ($5[2]::date,$5[3]::timestamp) AND id > $5[4]::uuid)))
      ORDER BY {order} day DESC, stamp DESC, id
      LIMIT $7"
    )
}

async fn diary(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let page = match page(&params) {
        Ok(page) => page,
        Err(issues) => return Ok(invalid(issues)),
    };
    let after = page.after.as_ref().map(|keys| &keys[keys.len() - 4..]);
    let mut rows = sqlx::query_as::<_, Log>(&list_sql(page.sort))
        .bind(&user.id)
        .bind(page.kind)
        .bind(page.from)
        .bind(page.to)
        .bind(after)
        .bind(page.sort)
        .bind(page.limit as i64 + 1)
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(ApiError::mobile)?;
    let next_cursor = (rows.len() > page.limit).then(|| encode(&rows[page.limit - 1].keys));
    rows.truncate(page.limit);
    let posters = Posters::load(&pool).await?;
    let items: Vec<_> = rows.iter().map(|row| row.present(&posters)).collect();
    Ok(Json(json!({"items":items, "nextCursor":next_cursor})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diary_date_filters_require_real_iso_calendar_days() {
        for day in ["2026-02-29", "2026- 1-01", "1899-12-31", "2101-01-01"] {
            let input = [("from".into(), day.into())];
            assert!(page(&input).is_err(), "{day}");
        }
        assert!(page(&[("to".into(), "2024-02-29".into())]).is_ok());
    }

    #[test]
    fn diary_cursors_are_bound_to_sort_and_preserve_microseconds() {
        let mut keys = vec![
            "diary".into(),
            "rating".into(),
            "9".into(),
            "0001-01-01".into(),
            "2026-05-08 07:02:01.123456".into(),
            Uuid::nil().to_string(),
        ];
        let raw = encode(&keys);
        assert_eq!(cursor(&raw).unwrap(), keys);
        assert!(page(&[("cursor".into(), raw)]).is_err());
        keys[2] = "-1".into();
        assert!(cursor(&encode(&keys)).is_none());
    }
}
