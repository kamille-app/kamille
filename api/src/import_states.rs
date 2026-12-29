//! Poll imports without reading raw staged data. Bun performs stale-job
//! maintenance, builds full web previews and renders detailed failures.
use axum::{
    Extension, Json, Router,
    extract::{MatchedPath, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    import_rows::{BOOK_STATUS, FILM_STATUS},
    mobile::not_found,
    pagination::param,
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/imports", get(current::<true>))
        .route("/api/reading/imports/{id}", get(detail::<true>))
        .route("/api/watching/imports", get(current::<false>))
        .route("/api/watching/imports/{id}", get(detail::<false>))
        .route("/api/v1/books/imports/current", get(current::<true>))
        .route("/api/v1/books/imports/{id}", get(detail::<true>))
        .route("/api/v1/watching/imports/current", get(current::<false>))
        .route("/api/v1/watching/imports/{id}", get(detail::<false>))
}

pub(crate) async fn current<const BOOKS: bool>(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    route: MatchedPath,
) -> Result<Response, ApiError> {
    #[cfg(feature = "native-auth")]
    let w = direct.and_then(|w| w.0.0).filter(|_| {
        route.as_str().starts_with("/api/v1/") && crate::public::app_imports::enabled_for(BOOKS)
    });
    #[cfg(not(feature = "native-auth"))]
    let w: Option<PgPool> = None;
    poll::<BOOKS>(
        &pool,
        &user.id,
        None,
        route.as_str().starts_with("/api/v1/"),
        w.as_ref(),
    )
    .await
}

fn missing(mobile: bool) -> Response {
    if mobile {
        not_found("Import not found.")
    } else {
        ApiError::not_found("Import not found").into_response()
    }
}

pub(crate) async fn detail<const BOOKS: bool>(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    route: MatchedPath,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mobile = route.as_str().starts_with("/api/v1/");
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing(mobile));
    };
    if !BOOKS && !mobile && param(&params, "view") == Some("films") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    #[cfg(feature = "native-auth")]
    let w = direct.and_then(|w| w.0.0).filter(|_| {
        route.as_str().starts_with("/api/v1/") && crate::public::app_imports::enabled_for(BOOKS)
    });
    #[cfg(not(feature = "native-auth"))]
    let w: Option<PgPool> = None;
    poll::<BOOKS>(&pool, &user.id, Some(id), mobile, w.as_ref()).await
}

#[derive(FromRow)]
#[cfg_attr(test, derive(Default))]
struct Poll {
    id: Uuid,
    /// The service that an export of books is from.
    source: Option<String>,
    status: String,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
    needs_bun: bool,
    summary: Option<Value>,
    counts: Option<Value>,
    is_matching: Option<bool>,
    has_preview: Option<bool>,
    progress: Option<Value>,
    connected: bool,
    tally: Option<Value>,
    file_name: Option<String>,
    file_bytes: Option<i32>,
}

const BOOKS_SQL: &str = r#"
    SELECT id, source, status, created_at, updated_at, needs_bun, summary,
           CASE WHEN $3 THEN counts END AS counts, is_matching, has_preview, progress,
           EXISTS (SELECT FROM public.kamille_api_mobile_hardcover WHERE user_id=$1) AS connected,
           NULL::jsonb AS tally, NULL::text AS file_name, NULL::integer AS file_bytes
      FROM public.kamille_api_book_status
     WHERE user_id=$1 AND (id=$2 OR ($2 IS NULL AND status<>'done'))
     ORDER BY updated_at DESC, id DESC LIMIT 2"#;
const FILMS_SQL: &str = r#"
    SELECT id, NULL::text AS source, status, created_at, updated_at, needs_bun, summary, counts,
           NULL::boolean AS is_matching, NULL::boolean AS has_preview, NULL::jsonb AS progress,
           false AS connected, tally, CASE WHEN NOT $3 THEN file_name END AS file_name,
           CASE WHEN NOT $3 THEN file_bytes END AS file_bytes
      FROM public.kamille_api_film_status
     WHERE user_id=$1 AND (id=$2 OR ($2 IS NULL AND status<>'done'))
     ORDER BY updated_at DESC, id DESC LIMIT 2"#;

pub(crate) async fn poll<const BOOKS: bool>(
    pool: &PgPool,
    user: &str,
    id: Option<Uuid>,
    mobile: bool,
    writer: Option<&PgPool>,
) -> Result<Response, ApiError> {
    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to read import")
        }
    };
    // The same sweeps run before the mobile row lists. A stale import can
    // change which row current() would choose, even for another import ID.
    let (cleanup, _): (bool, Option<bool>) =
        sqlx::query_as(if BOOKS { BOOK_STATUS } else { FILM_STATUS })
            .bind(user)
            .bind(id)
            .bind(Utc::now().naive_utc())
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(error)?;
    if cleanup {
        #[cfg(feature = "native-auth")]
        if let Some(w) = writer
            && let Err(err) = crate::public::app_imports::sweep(pool, w, user, BOOKS, None).await
        {
            return Ok(err);
        }
        if writer.is_none() {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
    }
    let mut rows = sqlx::query_as::<_, Poll>(if BOOKS { BOOKS_SQL } else { FILMS_SQL })
        .bind(user)
        .bind(id)
        .bind(mobile)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    let tied = rows.len() > 1 && rows[0].updated_at == rows[1].updated_at;
    let Some(row) = rows.first_mut() else {
        return Ok(if id.is_none() {
            Json(json!({"import":null})).into_response()
        } else {
            missing(mobile)
        });
    };
    #[cfg(feature = "native-auth")]
    if row.needs_bun
        && let Some(w) = writer
    {
        let result =
            match crate::public::app_imports::sweep(pool, w, user, BOOKS, Some(row.id)).await {
                Ok(r) => r,
                Err(err) => return Ok(err),
            };
        row.summary = result.get("summary").filter(|v| v.is_object()).cloned();
    }
    if writer.is_none() && (row.needs_bun || tied) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let body = if BOOKS {
        row.book(mobile, id.is_some())
    } else {
        row.film(mobile)
    };
    let Some(value) = body else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(if id.is_none() {
        json!({"import":value})
    } else {
        value
    })
    .into_response())
}

fn failures(value: &Value, field: &str) -> Vec<Value> {
    value["failures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(json!({"title":item[field].as_str()?,"reason":item["reason"].as_str()?}))
        })
        .collect()
}
fn number(value: &Value, key: &str) -> i64 {
    value[key].as_i64().unwrap_or_default()
}

fn filled(value: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .map(|key| ((*key).into(), number(value, key).into()))
            .collect(),
    )
}

impl Poll {
    fn created(&self) -> String {
        self.created_at
            .and_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    fn book(&self, mobile: bool, detail: bool) -> Option<Value> {
        let p = self.progress.as_ref().unwrap_or(&Value::Null);
        let summary = self.summary.as_ref().unwrap_or(&Value::Null);
        if !mobile {
            if detail && self.has_preview == Some(true) {
                return None;
            }
            let data = if p["cursor"].is_number() && p["total"].is_number() {
                p
            } else {
                &Value::Null
            };
            let mut body = json!({
                "id": self.id, "status": self.status, "isMatching": self.is_matching,
                "progress": filled(data, &[
                    "total", "done", "imported", "already", "unmatched", "invalid", "failed", "cursor"
                ]),
                "summary": summary["cursor"].is_number().then_some(summary)
            });
            if detail {
                body["preview"] = Value::Null;
            }
            return Some(body);
        }
        let ready = self.status == "preview" && self.is_matching != Some(true);
        let over = matches!(self.status.as_str(), "done" | "failed");
        let status = if self.is_matching == Some(true) {
            "matching"
        } else if ready {
            "ready"
        } else {
            &self.status
        };
        let total = p["total"].as_i64()?;
        let done = if ready { total } else { p["done"].as_i64()? };
        let counts = self.counts.as_ref()?;
        let (added, already, needs, invalid, result) = if over && self.summary.is_some() {
            let imported = summary["imported"].as_i64()?;
            let failed = summary["failed"].as_i64()?;
            let already = summary["already"].as_i64()?;
            let needs = summary["unmatched"].as_i64()?;
            let invalid = summary["invalid"].as_i64()?;
            (
                imported + failed,
                already,
                needs,
                invalid,
                json!({
                    "addedCount": imported, "alreadyAddedCount": already,
                    "skippedCount": needs + invalid, "failedCount": failed, "failures": failures(summary,"title")
                }),
            )
        } else {
            (
                number(counts, "new"),
                number(counts, "already"),
                number(counts, "unmatched"),
                number(counts, "invalid"),
                Value::Null,
            )
        };
        Some(json!({
            "id": self.id, "source": self.source.as_ref()?, "status": status,
            "progress": {"done": done, "total": total},
            "counts": {
                "new": added, "alreadyAdded": already, "needsChoice": needs,
                "leftOut": 0, "unreadable": invalid
            },
            "addsToHardcoverCount": if ready && self.connected { added } else { 0 },
            "addsWatchCount": 0, "contents": null, "result": result,
            "problem": (self.status == "failed").then_some(
                "The import stopped before it finished. You can start over."
            ),
            "createdAt": self.created()
        }))
    }

    fn film(&self, mobile: bool) -> Option<Value> {
        let t = self.tally.as_ref()?;
        let c = filled(
            self.counts.as_ref().unwrap_or(&Value::Null),
            &[
                "watches",
                "watchedWithoutDate",
                "ratings",
                "reviews",
                "likes",
                "watchlist",
                "favourites",
                "ignoredFiles",
                "unreadableRows",
                "unusedReviews",
                "truncatedReviews",
            ],
        );
        let summary = self.summary.as_ref().filter(|s| s["added"].is_number());
        let importing = matches!(self.status.as_str(), "running" | "done");
        let done = if importing {
            &t["importDone"]
        } else {
            &t["matchDone"]
        };
        if !mobile {
            let result = summary.map(|s| {
                let mut data = filled(
                    s,
                    &[
                        "added",
                        "already",
                        "skipped",
                        "notFound",
                        "failed",
                        "ignoredFiles",
                        "unreadableRows",
                        "unusedReviews",
                        "truncatedReviews",
                    ],
                );
                data["failures"] = json!([]);
                data["error"] = Value::Null;
                data
            });
            return Some(json!({
                "id": self.id, "status": self.status,
                "progress": {
                    "phase": if importing { "import" } else { "match" },
                    "total": t["total"], "done": done, "cursor": done
                },
                "counts": c, "summary": result, "films": null,
                "fileName": self.file_name, "fileBytes": self.file_bytes,
                "needsMatch": t["needs"], "matched": t["matched"]
            }));
        }
        let over = matches!(self.status.as_str(), "done" | "failed");
        let s = summary.unwrap_or(&Value::Null);
        let added = number(s, "added");
        let failed = number(s, "failed");
        let already = number(s, "already");
        let skipped = number(s, "skipped");
        let missing = number(s, "notFound");
        let total = if over && summary.is_some() {
            added + already + skipped + missing + failed
        } else {
            number(t, "total")
        };
        let result = if over && summary.is_some() {
            json!({
                "addedCount": added, "alreadyAddedCount": already,
                "skippedCount": skipped + missing, "failedCount": failed, "failures": failures(s,"name")
            })
        } else {
            Value::Null
        };
        let (new, already_added, needs_choice, left_out) = if over {
            (added + failed, already, missing, skipped)
        } else {
            let chosen = number(t, "reviewed");
            let omitted = number(t, "skipped");
            (
                number(t, "matched") + chosen,
                0,
                number(t, "needs") - chosen - omitted,
                omitted,
            )
        };
        Some(json!({
            "id": self.id, "source": "letterboxd",
            "status": if self.status == "preview" { "ready" } else { &self.status },
            "progress": { "done": if over { json!(total) } else { done.clone() }, "total": total },
            "counts": {
                "new": new, "alreadyAdded": already_added, "needsChoice": needs_choice,
                "leftOut": left_out, "unreadable": c["unreadableRows"]
            },
            "addsToHardcoverCount": 0, "addsWatchCount": t["watches"],
            "contents": {
                "watchCount": c["watches"], "undatedWatchCount": c["watchedWithoutDate"],
                "ratingCount": c["ratings"], "reviewCount": c["reviews"],
                "favoriteCount": c["likes"], "watchlistCount": c["watchlist"],
                "topPickCount": c["favourites"], "ignoredFileCount": c["ignoredFiles"],
                "shortenedReviewCount": c["truncatedReviews"], "unusedReviewCount": c["unusedReviews"]
            },
            "result": result, "problem": (self.status=="failed").then(||s["error"].as_str()).flatten(), "createdAt": self.created()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_book_preview_has_distinct_readers() {
        let row = Poll {
            status: "preview".into(),
            has_preview: Some(true),
            is_matching: Some(false),
            progress: Some(json!({"total": 6, "cursor": 2, "done": 2})),
            counts: Some(json!({"new": 3})),
            connected: true,
            source: Some("storygraph".into()),
            ..Default::default()
        };
        assert!(row.book(false, true).is_none());
        assert_eq!(row.book(false, false).unwrap()["progress"]["done"], 2);
        let mobile = row.book(true, true).unwrap();
        assert_eq!(mobile["progress"]["done"], 6);
        assert_eq!(mobile["source"], "storygraph");
        assert_eq!(mobile["addsToHardcoverCount"], 3);
    }

    #[test]
    fn completed_film_counts_survive_the_removal_of_staged_rows() {
        let row = Poll {
            status: "done".into(),
            tally: Some(json!({"total": 0, "importDone": 0, "watches": 0})),
            summary: Some(json!({"added": 2, "already": 4, "notFound": 1})),
            ..Default::default()
        };
        assert_eq!(row.film(false).unwrap()["progress"]["total"], 0);
        let mobile = row.film(true).unwrap();
        assert_eq!(mobile["progress"], json!({"done":7,"total":7}));
        assert_eq!(mobile["result"]["skippedCount"], 1);
    }
}
