//! Web progress and mobile check-ins share one owner-scoped page. The app
//! resolves photo links only after selecting entries for the signed-in viewer.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    fitness::page_value,
    mobile::not_found,
    pagination::{decode_cursor, encode_cursor, invalid, param},
    parse_uuid,
};

const LIST: &str = "body-check-ins";
const MISSING: &str = "Check-in not found.";

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/progress", get(progress::<false>))
        .route("/api/v1/fitness/body-check-ins", get(list))
        .route("/api/v1/fitness/body-check-ins/{id}", get(detail))
}

#[derive(Deserialize)]
struct Measurement {
    id: Uuid,
    name: String,
    kind: String,
    value: String,
    unit: String,
}

impl Measurement {
    fn web(&self, imperial: bool) -> Value {
        let (display, unit) = match self.value.parse::<f64>() {
            Ok(n) if n.is_finite() => {
                let (value, unit) = match (self.kind.as_str(), imperial) {
                    ("weight", true) => (n * 2.204_62, "lbs"),
                    ("weight", false) => (n, "kg"),
                    ("length", true) => (n / 2.54, "in"),
                    ("length", false) => (n, "cm"),
                    _ => (n, self.unit.as_str()),
                };
                (one_decimal(value), unit)
            }
            _ => (self.value.clone(), self.unit.as_str()),
        };
        json!({"id":self.id,"name":self.name,"kind":self.kind,
               "displayValue": display, "displayUnit": unit})
    }

    fn mobile(&self) -> Value {
        json!({"id": self.id, "name": self.name, "kind": self.kind,
               "value": self.value.parse::<f64>().ok(), "unit": self.unit})
    }
}

// JS toFixed(1) rounds exact halves away from zero, Rust rounds to even.
// Of the decimal midpoints only .25 and .75 are exactly binary fractions.
// Avoid scaling near a midpoint (e.g. 1.15), which can round twice.
fn one_decimal(value: f64) -> String {
    let fraction = value.fract().abs();
    if fraction == 0.25 || fraction == 0.75 {
        return format!("{:.1}", (value * 10.0).round() / 10.0);
    }
    format!("{value:.1}")
}

#[derive(FromRow)]
struct Entry {
    id: Uuid,
    recorded: String,
    position: String,
    notes: Option<String>,
    origin: Option<String>,
    provider_slug: Option<String>,
    // Equal timestamps do not encode the input order. Keep these check-ins
    // with the original presenter, just like check-ins requiring signed photos.
    needs_bun: bool,
    measurements: sqlx::types::Json<Vec<Measurement>>,
}

impl Entry {
    fn mobile(&self) -> Value {
        let source = match self.origin.as_deref().or(self.provider_slug.as_deref()) {
            None | Some("kamille") => "manual",
            Some(source) => source,
        };
        let measurements: Vec<_> = self.measurements.iter().map(Measurement::mobile).collect();
        json!({"id": self.id, "date": &self.recorded[..10], "notes": self.notes,
               "source": source, "photos": [], "measurements": measurements})
    }

    fn web(&self, imperial: bool) -> Value {
        let measurements: Vec<_> = self.measurements.iter().map(|m| m.web(imperial)).collect();
        json!({"id": self.id, "recordedAt": self.recorded, "notes": self.notes,
               "origin": self.origin, "providerSlug": self.provider_slug,
               "photos": [], "measurements": measurements})
    }
}

async fn entries(
    pool: &PgPool,
    user: &str,
    id: Option<Uuid>,
    after: Option<(String, Uuid)>,
    limit: i64,
    offset: i64,
) -> Result<Vec<Entry>, sqlx::Error> {
    let (stamp, key) = after.unzip();
    sqlx::query_as::<_, Entry>(
        r#"WITH page AS (
            SELECT id, recorded_at, notes, origin, provider_slug
              FROM fitness_progress_entries
             WHERE user_id = $1 AND deleted_at IS NULL
               AND ($2::uuid IS NULL OR id = $2)
               AND ($3::text IS NULL OR (recorded_at, id) < ($3::text::timestamp, $4::uuid))
             ORDER BY recorded_at DESC, id DESC LIMIT $5 OFFSET $6
        )
        SELECT e.id, e.notes, e.origin, e.provider_slug,
               to_char(e.recorded_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS recorded,
               to_char(e.recorded_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position,
               (EXISTS(SELECT 1 FROM fitness_progress_photos p WHERE p.entry_id = e.id)
                OR EXISTS(SELECT 1 FROM fitness_progress_measurements m
                           WHERE m.entry_id = e.id GROUP BY m.created_at HAVING count(*) > 1)
               ) AS needs_bun,
               coalesce((SELECT jsonb_agg(jsonb_build_object(
                     'id',m.id,'kind',m.kind,'name',m.name,'value',m.value::text,'unit',m.unit
                 ) ORDER BY m.created_at,m.id)
                 FROM fitness_progress_measurements m WHERE m.entry_id = e.id), '[]'::jsonb) AS measurements
          FROM page e ORDER BY e.recorded_at DESC, e.id DESC"#,
    )
    .bind(user)
    .bind(id)
    .bind(stamp)
    .bind(key)
    .bind(limit)
    .bind(offset)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

pub(crate) async fn progress<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let page = page_value(&params, "page", 1, 1_000_000);
    let limit = page_value(&params, "limit", 10, 50);
    let failed = |error| ApiError::database(error, "Failed to list fitness progress");
    let rows = entries(&pool, &user.id, None, None, limit, (page - 1) * limit)
        .await
        .map_err(failed)?;
    if !DIRECT && rows.iter().any(|entry| entry.needs_bun) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let (total, imperial) = sqlx::query_as::<_, (i64, bool)>(
        "SELECT count(*), EXISTS(SELECT 1 FROM user_preferences
                WHERE user_id = $1 AND fitness_weight_unit = 'lbs')
           FROM fitness_progress_entries WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(failed)?;
    let pages = (total + limit - 1) / limit;
    let mut items: Vec<_> = rows.iter().map(|entry| entry.web(imperial)).collect();
    if DIRECT && rows.iter().any(|e| e.needs_bun) {
        let photos = sqlx::query_as::<_, (Uuid, Value)>(
            "SELECT p.entry_id,jsonb_agg(jsonb_build_object(
              'id',p.id,'url','/api/files/'||p.file_id::text||'/view'
            ) ORDER BY p.order_index,p.id)
            FROM fitness_progress_photos p JOIN fitness_progress_entries e ON e.id=p.entry_id
            WHERE e.user_id=$1 AND e.deleted_at IS NULL AND e.id=ANY($2)
            GROUP BY p.entry_id",
        )
        .bind(&user.id)
        .bind(rows.iter().map(|e| e.id).collect::<Vec<_>>())
        .persistent(*crate::database::PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(failed)?;
        for (id, group) in photos {
            if let Some(i) = rows.iter().position(|e| e.id == id) {
                items[i]["photos"] = group;
            }
        }
    }
    Ok(Json(json!({"items": items,"pagination":{
        "page":page, "limit":limit, "totalCount":total, "totalPages":pages, "hasMore":page < pages
    }}))
    .into_response())
}

#[cfg(feature = "native-auth")]
async fn mobile_items(
    pool: &PgPool,
    writer: &crate::public::Writer,
    user: &str,
    entries: &[Entry],
) -> Result<Vec<Value>, ApiError> {
    let mut items: Vec<_> = entries.iter().map(Entry::mobile).collect();
    if !entries.iter().any(|e| e.needs_bun) {
        return Ok(items);
    }
    let photos = sqlx::query_as::<_, (Uuid, Uuid, Uuid)>(
        "SELECT p.entry_id,p.id,p.file_id FROM public.fitness_progress_photos p
         JOIN public.fitness_progress_entries e ON e.id=p.entry_id
         JOIN public.storage_files f ON f.id=p.file_id
         WHERE e.user_id=$1 AND e.deleted_at IS NULL AND e.id=ANY($2)
           AND f.deleted_at IS NULL AND f.user_id=$1
         ORDER BY p.entry_id,p.order_index,p.id",
    )
    .bind(user)
    .bind(entries.iter().map(|e| e.id).collect::<Vec<_>>())
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
    .map_err(ApiError::mobile)?;
    for (entry, id, file) in photos {
        if let Some(i) = entries.iter().position(|e| e.id == entry) {
            let (url, small) = tokio::join!(
                crate::public::loadable(writer, user, Some(file), None),
                crate::public::loadable(writer, user, Some(file), Some("medium"))
            );
            items[i]["photos"]
                .as_array_mut()
                .ok_or(ApiError::Mobile)?
                .push(json!({
                    "id":id,"url":url,"thumbnailUrl":small.as_ref().or(url.as_ref())
                }));
        }
    }
    Ok(items)
}

pub(crate) async fn list(
    #[cfg(feature = "native-auth")] writer: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(|raw| decode_cursor(LIST, raw));
    if cursor.is_some() && after.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let mut rows = entries(&pool, &user.id, None, after, limit as i64 + 1, 0)
        .await
        .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        encode_cursor(LIST, &last.position, &last.id.to_string())
    });
    rows.truncate(limit);
    #[cfg(feature = "native-auth")]
    if let Some(Extension(writer)) = writer
        && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1")
    {
        let items = mobile_items(&pool, &writer, &user.id, &rows).await?;
        return Ok(Json(json!({"items":items,"nextCursor":next})).into_response());
    }
    if rows.iter().any(|entry| entry.needs_bun) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows.iter().map(Entry::mobile).collect();
    Ok(Json(json!({"items":items, "nextCursor":next})).into_response())
}

pub(crate) async fn detail(
    #[cfg(feature = "native-auth")] writer: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&raw) else {
        return Ok(not_found(MISSING));
    };
    let rows = entries(&pool, &user.id, Some(id), None, 1, 0)
        .await
        .map_err(ApiError::mobile)?;
    Ok(match rows.first() {
        None => not_found(MISSING),
        #[cfg(feature = "native-auth")]
        Some(entry)
            if entry.needs_bun
                && writer.is_some()
                && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") =>
        {
            let items =
                mobile_items(&pool, &writer.ok_or(ApiError::Mobile)?.0, &user.id, &rows).await?;
            Json(items.into_iter().next().ok_or(ApiError::Mobile)?).into_response()
        }
        Some(entry) if entry.needs_bun => StatusCode::NO_CONTENT.into_response(),
        Some(entry) => Json(entry.mobile()).into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_as_javascript_without_double_rounding() {
        for (n, expected) in [
            (1.25, "1.3"),
            (-1.25, "-1.3"),
            (2.75, "2.8"),
            (1.15, "1.1"),
            (75.55, "75.5"),
        ] {
            assert_eq!(one_decimal(n), expected);
        }
    }

    #[test]
    fn mobile_value_keeps_canonical_units() {
        let mut measurement = Measurement {
            id: Uuid::nil(),
            name: "Waist".into(),
            kind: "length".into(),
            value: "76.20".into(),
            unit: "cm".into(),
        };
        assert_eq!(measurement.web(true)["displayValue"], "30.0");
        assert_eq!(measurement.web(true)["displayUnit"], "in");
        assert_eq!(measurement.mobile()["value"], 76.2);
        assert_eq!(measurement.mobile()["unit"], "cm");
        measurement.kind = "weight".into();
        measurement.value = "75.25".into();
        assert_eq!(measurement.web(true)["displayValue"], "165.9");
        assert_eq!(measurement.web(false)["displayValue"], "75.3");
    }
}
