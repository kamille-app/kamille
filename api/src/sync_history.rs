//! Owner-only sync history. Bun validates the web request and checks gated
//! providers. Both views enforce visibility too. Only typed counts cross
//! the boundary, never provider errors, account identifiers or legacy stats.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    fitness_connections::{Cursor, decode, encode},
    pagination::param,
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/integrations/sync-history",
            get(private_history::<false>),
        )
        .route("/api/v1/connections/syncs", get(private_history::<true>))
}

const CALENDAR: &str = "google-calendar";

// Use the registry names, independent of the connection's current status.
pub(crate) fn name(slug: &str) -> Option<&'static str> {
    Some(match slug {
        "github" => "GitHub",
        CALENDAR => "Google Calendar",
        "hardcover" => "Hardcover",
        "hevy" => "Hevy",
        "spotify" => "Spotify",
        "strava" => "Strava",
        "todoist" => "Todoist",
        "whoop" => "Whoop",
        _ => return None,
    })
}

struct Filters<'a> {
    provider: Option<&'a str>,
    run: Option<Uuid>,
    all: bool,
    limit: usize,
    cursor: Option<Cursor>,
}

#[cfg(feature = "native-auth")]
pub(crate) fn invalid_mobile_field(params: &[(String, String)]) -> Option<&'static str> {
    ["service", "cursor", "include", "limit"]
        .into_iter()
        .find(|key| {
            param(params, key)
                .is_some_and(|v| filters(&[(key.to_string(), v.to_string())], true).is_none())
        })
}

fn filters(params: &[(String, String)], mobile: bool) -> Option<Filters<'_>> {
    // Mobile uses URLSearchParams.get (first value) and ignores unknown keys.
    // Web rejects unknown and repeated keys before the gateway.
    if !mobile {
        for (i, (key, _)) in params.iter().enumerate() {
            if !matches!(
                key.as_str(),
                "provider" | "run" | "all" | "limit" | "cursor"
            ) || param(&params[..i], key).is_some()
            {
                return None;
            }
        }
    }
    let provider = param(params, if mobile { "service" } else { "provider" });
    if let Some(slug) = provider {
        name(slug)?;
        if mobile && slug == CALENDAR {
            return None;
        }
    }
    let cursor = match param(params, "cursor") {
        Some(value) => Some(decode(value)?),
        None => None,
    };
    let run = match (mobile, param(params, "run")) {
        (false, Some(value)) => Some(parse_uuid(value)?),
        _ => None,
    };
    let all = match (
        mobile,
        param(params, if mobile { "include" } else { "all" }),
    ) {
        (_, None) | (true, Some("changes")) | (false, Some("0" | "false")) => false,
        (true, Some("all")) | (false, Some("1" | "true")) => true,
        _ => return None,
    };
    let raw = param(params, "limit").unwrap_or(if mobile { "20" } else { "10" });
    if raw.len() > (if mobile { 3 } else { 2 }) || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let limit = raw.parse::<usize>().ok()?;
    if limit == 0 || limit > (if mobile { 100 } else { 50 }) {
        return None;
    }
    Some(Filters {
        provider,
        run,
        all,
        limit: limit.min(50),
        cursor,
    })
}

#[derive(FromRow)]
struct Run {
    provider_slug: String,
    id: Uuid,
    started_at: NaiveDateTime,
    finished_at: Option<NaiveDateTime>,
    status: String,
    changes: Option<Value>,
    needs_bun: bool,
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn number(n: u64) -> String {
    match n {
        1_000_000 => "1,000,000".to_owned(),
        1000.. => format!("{},{:03}", n / 1000, n % 1000),
        _ => n.to_string(),
    }
}

// Only the first verb per kind names the object, independently for each list.
pub(crate) fn describe(
    entries: &Value,
    provider: &str,
) -> Option<(Option<String>, Option<String>)> {
    let mut changes = Vec::new();
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    for entry in entries.as_array()? {
        let kind = entry["kind"].as_str()?;
        if seen.contains(&kind) {
            return None;
        }
        seen.push(kind);
        let (one, many) = match kind {
            "workout" => ("workout", "workouts"),
            "workout_export" => ("workout for Hevy", "workouts for Hevy"),
            "routine" => ("routine", "routines"),
            "routine_folder" => ("routine folder", "routine folders"),
            "exercise" => ("exercise", "exercises"),
            "measurement" => ("measurement", "measurements"),
            "activity" => ("activity", "activities"),
            "activity_details" => ("activity's details", "activities' details"),
            "whoop_day" => ("day", "days"),
            "play" => ("play", "plays"),
            "ranking" => ("top list", "top lists"),
            "playlist" => ("playlist", "playlists"),
            "playlist_song" => ("playlist song", "playlist songs"),
            "playlist_feed" => ("playlist song for the Feed", "playlist songs for the Feed"),
            "liked_song" => ("liked song", "liked songs"),
            "music_insight" => ("music insight", "music insights"),
            "task" => ("task", "tasks"),
            "project" => ("project", "projects"),
            "section" => ("section", "sections"),
            "label" => ("label", "labels"),
            "book" => ("book", "books"),
            "reading_session" => ("reading session", "reading sessions"),
            "contribution" => ("contribution", "contributions"),
            "calendar" => ("calendar", "calendars"),
            "event" => ("event", "events"),
            "change" => ("change", "changes"),
            _ => return None,
        };
        let append = |list: &mut Vec<String>, fields: &[(&str, &str)]| {
            let mut first = true;
            for &(key, verb) in fields {
                let Some(count) = entry.get(key) else {
                    continue;
                };
                let n = count.as_u64()?;
                if n > 1_000_000 {
                    return None;
                }
                if n == 0 {
                    continue;
                }
                let value = number(n);
                let label = if n == 1 { one } else { many };
                list.push(if first {
                    format!("{value} {label} {verb}")
                } else {
                    format!("{value} {verb}")
                });
                first = false;
            }
            Some(())
        };
        // Rankings collapse to a single phrase. A sent-only ranking
        // counts as noteworthy in Bun even though it produces no words.
        if kind == "ranking" {
            if entry.get("sent").is_some() {
                return None;
            }
            let mut updated = false;
            for field in ["added", "updated", "removed", "changed"] {
                if let Some(count) = entry.get(field) {
                    updated |= count.as_u64()? > 0;
                }
            }
            if updated {
                changes.push(
                    if changes.is_empty() {
                        "Top lists updated"
                    } else {
                        "top lists updated"
                    }
                    .to_owned(),
                );
            }
        } else {
            append(
                &mut changes,
                &[
                    ("added", "added"),
                    ("updated", "updated"),
                    ("removed", "removed"),
                    ("changed", "changed"),
                    ("sent", &format!("sent to {provider}")),
                ],
            )?;
        }
        append(
            &mut problems,
            &[
                ("failed", "couldn't be imported"),
                ("sendFailed", &format!("couldn't be sent to {provider}")),
            ],
        )?;
    }
    let words = |phrases: Vec<String>| (!phrases.is_empty()).then(|| phrases.join(", "));
    Some((words(changes), words(problems)))
}

impl Run {
    fn present(&self, mobile: bool, now: i64) -> Option<(Value, bool)> {
        self.project(mobile, now, false)
    }
    fn project(&self, mobile: bool, now: i64, direct: bool) -> Option<(Value, bool)> {
        if (!direct && self.needs_bun) || (mobile && self.provider_slug == CALENDAR) {
            return None;
        }
        let provider = name(&self.provider_slug)?;
        let words = self
            .changes
            .as_ref()
            .and_then(|v| describe(v, provider))
            .or_else(|| direct.then_some((None, None)))?;
        let stale = self.status == "running"
            && now - self.started_at.and_utc().timestamp_millis() > 15 * 60_000;
        let status = if stale {
            "failed"
        } else {
            self.status.as_str()
        };
        let error = match status {
            "running" | "done" => None,
            "failed" if stale => {
                Some("The sync was interrupted. Kamille tries again on the next sync.")
            }
            "failed" => Some("The sync failed. Kamille tries again on the next sync."),
            _ => return None,
        };
        let (changes, problems) = if status == "running" {
            (None, None)
        } else {
            words
        };
        let keep = status != "done" || changes.is_some() || problems.is_some();
        let mut item = json!({
            "id": self.id, "startedAt": iso(self.started_at), "finishedAt": self.finished_at.map(iso),
            "status": status, "changes": changes, "problems": problems, "error": error,
        });
        if mobile {
            item["service"] = json!(self.provider_slug);
            item["name"] = json!(provider);
        } else {
            item["provider"] = json!(self.provider_slug);
            item["providerName"] = json!(provider);
        }
        Some((item, keep))
    }
}

// Bound each service's index scan before merging the results. Project the
// checked summaries only for the IDs in this batch, as in fitness history.
async fn candidates(
    pool: &PgPool,
    user: &str,
    providers: &[&str],
    filters: &Filters<'_>,
    before: Option<Cursor>,
) -> Result<Vec<Run>, sqlx::Error> {
    let take = (filters.limit + 1) as i64;
    let mut query = QueryBuilder::<Postgres>::new(
        "WITH page AS (
           SELECT r.id FROM unnest(",
    );
    query
        .push_bind(providers)
        .push(
            "::text[]) AS p(slug)
           CROSS JOIN LATERAL (
              SELECT id, started_at FROM public.kamille_api_sync_history
               WHERE user_id = ",
        )
        .push_bind(user)
        .push(" AND provider_slug = p.slug");
    if !filters.all {
        query.push(" AND is_candidate");
    }
    if let Some(id) = filters.run {
        query.push(" AND id = ").push_bind(id);
    }
    if let Some((time, id)) = before {
        query
            .push(" AND (started_at, id) < (")
            .push_bind(time)
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY started_at DESC, id DESC LIMIT ")
        .push_bind(take)
        .push(") r ORDER BY r.started_at DESC, r.id DESC LIMIT ")
        .push_bind(take)
        .push(
            ")
            SELECT provider_slug, id, started_at, finished_at, status, changes, needs_bun
              FROM public.kamille_api_sync_history
             WHERE user_id = $2 AND provider_slug = ANY($1) AND id = ANY(ARRAY(SELECT id FROM page))
             ORDER BY started_at DESC, id DESC",
        )
        .build_query_as()
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
}

async fn private_history<const MOBILE: bool>(
    state: State<PgPool>,
    user: Extension<User>,
    params: Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    history::<MOBILE, false>(state, user, params).await
}

pub(crate) async fn history<const MOBILE: bool, const DIRECT: bool>(
    state: State<PgPool>,
    user: Extension<User>,
    query: Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    page::<MOBILE, DIRECT>(state, user, query, false).await
}

#[cfg(feature = "native-auth")]
pub(crate) async fn service_history(
    state: State<PgPool>,
    user: Extension<User>,
    Query(mut params): Query<Vec<(String, String)>>,
    service: &str,
) -> Result<Response, ApiError> {
    params.retain(|(k, _)| k != "service");
    params.push(("service".into(), service.into()));
    if let Some(field) = invalid_mobile_field(&params) {
        let msg = match field {
            "limit" => "limit must be from 1 to 100",
            "cursor" => "cursor must be a nextCursor from this list",
            _ => "include must be changes or all",
        };
        return Ok(crate::pagination::invalid(vec![
            json!({"path":field,"message":msg}),
        ]));
    }
    let response = page::<true, true>(state, user, Query(params), true).await?;
    if response.status() == StatusCode::NO_CONTENT {
        return Err(ApiError::Mobile);
    }
    Ok(response)
}

async fn page<const MOBILE: bool, const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    single_service: bool,
) -> Result<Response, ApiError> {
    let Some(filters) = filters(&params, MOBILE) else {
        if DIRECT {
            return Err(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "Invalid sync history query",
            ));
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let db_error = |e| {
        if MOBILE {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Couldn't load sync history")
        }
    };
    let now = Utc::now().timestamp_millis();
    // An open check is hidden from runs while in progress but still counts
    // toward the unfiltered list of services, even on provider/run searches.
    let slugs = sqlx::query_scalar::<_, String>(
        "SELECT provider_slug FROM public.kamille_api_sync_services
          WHERE user_id = $1 AND (NOT $2 OR provider_slug <> 'google-calendar')",
    )
    .bind(&user.id)
    .bind(MOBILE)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    let mut services = Vec::new();
    let mut providers = Vec::new();
    for slug in &slugs {
        let Some(label) = name(slug) else {
            // The view masks unknown providers with a sentinel.
            if DIRECT && MOBILE {
                continue;
            }
            return Ok(StatusCode::NO_CONTENT.into_response());
        };
        services.push((label, slug));
        if filters.provider.is_none_or(|filter| filter == slug) {
            providers.push(slug.as_str());
        }
    }
    if DIRECT
        && filters.provider == Some(CALENDAR)
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1)",
        )
        .bind(&user.id)
        .persistent(*PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(db_error)?
    {
        return Err(ApiError::Web(StatusCode::BAD_REQUEST, "Unknown service"));
    }
    if !DIRECT && filters.provider == Some(CALENDAR) && providers.is_empty() {
        // Only Bun can distinguish a hidden service from one with no runs.
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    let mut items = Vec::new();
    let mut before = filters.cursor;
    let mut last_kept = None;
    let mut next = None;
    // A candidate without indexed totals can still be quiet. After five
    // full batches, resume at the last scan even when nothing was kept.
    'pages: for _ in 0..5 {
        if providers.is_empty() {
            break;
        }
        let rows = candidates(&pool, &user.id, &providers, &filters, before)
            .await
            .map_err(db_error)?;
        for row in &rows {
            before = Some((row.started_at, row.id));
            let Some((mut item, noteworthy)) = (if DIRECT {
                row.project(MOBILE, now, true)
            } else {
                row.present(MOBILE, now)
            }) else {
                return Ok(StatusCode::NO_CONTENT.into_response());
            };
            if filters.all || noteworthy {
                if items.len() == filters.limit {
                    next = last_kept;
                    break 'pages;
                }
                if single_service && let Some(obj) = item.as_object_mut() {
                    obj.remove("service");
                    obj.remove("name");
                }
                items.push(item);
                last_kept = before;
            }
        }
        if rows.len() <= filters.limit {
            next = None;
            break;
        }
        next = before;
    }
    // Both Bun handlers explicitly use application/json without a charset.
    let mut body = json!({"nextCursor":next.map(encode)});
    body[if MOBILE { "items" } else { "runs" }] = Value::Array(items);
    if !MOBILE && filters.cursor.is_none() {
        services.sort_unstable();
        body["services"] = Value::Array(
            services
                .into_iter()
                .map(|(name, slug)| json!({"slug":slug,"name":name}))
                .collect(),
        );
    }
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_defers_to_the_correct_client() {
        assert_eq!(filters(&[], false).unwrap().limit, 10);
        assert_eq!(filters(&[], true).unwrap().limit, 20);
        let repeated = [("limit".into(), "100".into()), ("limit".into(), "0".into())];
        assert_eq!(filters(&repeated, true).unwrap().limit, 50);
        assert!(filters(&repeated, false).is_none());
        for (key, value) in [
            ("service", CALENDAR),
            ("limit", "+1"),
            ("include", "false"),
            ("cursor", "invalid"),
        ] {
            assert!(filters(&[(key.into(), value.into())], true).is_none());
        }
        for (key, value) in [
            ("provider", "-"),
            ("limit", "51"),
            ("run", "bad"),
            ("all", "yes"),
            ("userId", "other"),
        ] {
            assert!(filters(&[(key.into(), value.into())], false).is_none());
        }
    }

    #[test]
    fn history_time_keeps_microseconds_only_in_the_cursor() {
        let time =
            NaiveDateTime::parse_from_str("2025-11-02T05:30:00.123456", "%Y-%m-%dT%H:%M:%S%.6f")
                .unwrap();
        let pair = (time, Uuid::nil());
        let params = [("cursor".into(), encode(pair))];
        assert_eq!(filters(&params, true).unwrap().cursor, Some(pair));
        assert_eq!(filters(&params, false).unwrap().cursor, Some(pair));
        assert_eq!(iso(time), "2025-11-02T05:30:00.123Z");
    }

    #[test]
    fn ranking_and_provider_phrases_follow_summary_order() {
        let entries = json!([
            {"kind":"ranking","updated":5,"added":1},
            {"kind":"playlist_song","added":1_000_000,"removed":1,"failed":1,"sendFailed":2}
        ]);
        assert_eq!(
            describe(&entries, "Spotify"),
            Some((
                Some("Top lists updated, 1,000,000 playlist songs added, 1 removed".into()),
                Some("1 playlist song couldn't be imported, 2 couldn't be sent to Spotify".into())
            ))
        );
        let entries = json!([{"kind":"play","added":1},{"kind":"ranking","changed":1}]);
        assert_eq!(
            describe(&entries, "Spotify").unwrap().0.as_deref(),
            Some("1 play added, top lists updated")
        );
    }

    #[test]
    fn unsupported_data_and_mobile_calendar_defer_even_on_running_rows() {
        let mut row = Run {
            provider_slug: CALENDAR.into(),
            id: Uuid::nil(),
            started_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
            finished_at: None,
            status: "running".into(),
            changes: Some(json!([])),
            needs_bun: false,
        };
        assert!(row.present(true, 0).is_none());
        let (live, _) = row.present(false, 900_000).unwrap();
        assert_eq!(live["status"], "running");
        assert_eq!(live["providerName"], "Google Calendar");
        assert!(live.get("service").is_none());
        row.provider_slug = "github".into();
        let (stale, _) = row.present(true, 900_001).unwrap();
        assert_eq!(stale["status"], "failed");
        assert_eq!(stale["name"], "GitHub");
        assert!(stale.get("provider").is_none());
        row.changes = None;
        assert!(row.present(false, 0).is_none());
        row.changes = Some(json!([{"kind":"contribution"},{"kind":"contribution"}]));
        assert!(row.present(false, 0).is_none());
        row.changes = Some(json!([]));
        row.status = "done".into();
        assert!(!row.present(false, 0).unwrap().1);
        row.needs_bun = true;
        assert!(row.present(true, 0).is_none());
    }
}
