//! Owner-only activity from the last GitHub sync. Only the app owner sees repo names.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, SecondsFormat};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, database::PREPARE, health_reads::app_origin};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/activity", get(read::<false>))
        .route("/api/v1/github/activity", get(read::<false>))
}

pub(crate) use kamille_api::github_app::valid_slug;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Configuration {
    client_id_set: bool,
    client_secret_set: bool,
    slug: String,
}

pub(crate) async fn available(Query(input): Query<crate::service::Facts>) -> Response {
    let Ok(facts) = serde_json::from_str::<Configuration>(&input.facts) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    Json(json!({"available":facts.client_id_set && facts.client_secret_set && valid_slug(&facts.slug)})).into_response()
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(FromRow)]
struct Account {
    display_name: Option<String>,
    enabled: Option<bool>,
    status: Option<String>,
    last_synced_at: Option<NaiveDateTime>,
    login: Option<String>,
    share_totals: bool,
    running: bool,
    needs_bun: bool,
    settings_state: Option<String>,
    settings_problem: Option<String>,
    account_created_at: Option<String>,
    next_quarter: Option<String>,
    complete: bool,
    restricted: Value,
    today: Option<NaiveDate>,
}

const ACCOUNT: &str = r#"
WITH prefs AS (
    SELECT coalesce((SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1), 'UTC') AS zone
)
SELECT p.display_name, p.enabled, s.settings_state, s.settings_problem, a.status, a.last_synced_at, a.login,
       coalesce(a.share_totals,true) AS share_totals, coalesce(a.running,false) AS running,
       coalesce(a.needs_bun,false) AS needs_bun, a.account_created_at, a.next_quarter,
       coalesce(a.complete,false) AS complete, coalesce(a.restricted,'{}'::jsonb) AS restricted,
       CASE WHEN upper(zone)='UTC' THEN (now() AT TIME ZONE 'UTC')::date
            WHEN ($2 OR zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/')
            THEN (SELECT (now() AT TIME ZONE z.name)::date FROM pg_timezone_names z
                   WHERE lower(z.name)=lower(zone) LIMIT 1) END AS today
  FROM prefs
  LEFT JOIN public.kamille_api_github_status a ON a.user_id=$1
  LEFT JOIN public.kamille_api_service_connections s ON s.user_id=$1 AND s.provider_slug='github'
  LEFT JOIN integration_providers p ON p.slug='github' AND p.deleted_at IS NULL
"#;

pub(crate) async fn read<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let Some(slug) = headers
        .get("x-kamille-github")
        .and_then(|h| h.to_str().ok())
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if slug == "-" {
        return Ok(Json(if mobile {
            json!({"connection":null, "activity":null})
        } else {
            json!({"configured":false})
        })
        .into_response());
    }
    if !valid_slug(slug) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let failed = |error| {
        if mobile {
            ApiError::mobile(error)
        } else {
            ApiError::database(error, "Failed to load GitHub activity")
        }
    };
    let account = sqlx::query_as::<_, Account>(ACCOUNT)
        .bind(&user.id)
        .bind(DIRECT && mobile)
        .persistent(*PREPARE)
        .fetch_one(&pool)
        .await
        .map_err(failed)?;
    if DIRECT && mobile && account.enabled.is_none() {
        return Ok(crate::mobile::not_found("There is no such connection."));
    }
    if (account.needs_bun && !DIRECT) || (mobile && account.enabled.is_none()) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let connected = account.status.as_deref() == Some("connected");
    let connection = if mobile {
        let state = if account.enabled == Some(false) {
            "unavailable"
        } else if DIRECT {
            account.settings_state.as_deref().unwrap_or("not_connected")
        } else if connected {
            "connected"
        } else {
            "not_connected"
        };
        let linked = !matches!(state, "not_connected" | "unavailable");
        let problem = crate::mobile_settings::service_message(
            account.display_name.as_deref().unwrap_or("GitHub"),
            state,
            account.settings_problem.as_deref(),
        );
        json!({"service":"github", "name":account.display_name, "state":state,
               "lastSyncedAt":account.last_synced_at.filter(|_| linked).map(iso),
               "error":problem, "manageUrl":format!("{}/dashboard/integrations#github", app_origin())})
    } else {
        Value::Null
    };
    if !connected {
        return Ok(Json(if mobile {
            json!({"connection":connection, "activity":null})
        } else {
            json!({"configured":true, "connected":false, "status":account.status})
        })
        .into_response());
    }

    let Some(today) = account
        .today
        .or_else(|| (DIRECT && mobile).then(|| chrono::Utc::now().date_naive()))
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let week = today - Days::new(today.weekday().num_days_from_monday().into());
    let calendar = week - Days::new(52 * 7);
    let year_start = today.with_ordinal(1).expect("every year has a first day");
    // Before the calendar and year windows only the quarter and privacy
    // matter. Collapse those rows in Postgres even on long-lived accounts.
    let rows = sqlx::query_as::<_, Activity>(
        "SELECT CASE WHEN day < $2 THEN date_trunc('quarter',day::timestamp)::date ELSE day END AS day,
                CASE WHEN day >= $3 THEN name END AS name, is_private, kind, sum(count)::bigint AS n
           FROM public.kamille_api_github_counts WHERE user_id=$1 GROUP BY 1,2,3,4",
    )
    .bind(&user.id)
    .bind(calendar.min(year_start))
    .bind(year_start)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failed)?;
    let Some(mut summary) =
        summarize::<DIRECT>(rows, today, week, calendar, &account.restricted, mobile)
    else {
        if DIRECT && mobile {
            return Err(ApiError::Mobile);
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let pulls = sqlx::query_as::<_, Pull>(
        "SELECT repo, number, title, state, is_draft, opened_at, merged_at, closed_at
           FROM public.kamille_api_github_pulls WHERE user_id=$1 ORDER BY opened_at DESC, repo, number LIMIT 11",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failed)?;
    // Bun has no secondary sort key, including at the ten-row boundary.
    if !DIRECT && pulls.windows(2).any(|p| p[0].opened_at == p[1].opened_at) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let pulls: Vec<_> = pulls
        .into_iter()
        .take(10)
        .map(|p| p.present(mobile))
        .collect();
    let install = format!("https://github.com/apps/{slug}/installations/new");
    summary["login"] = json!(account.login);
    if mobile {
        summary["repositoriesUrl"] = json!(install);
        summary["isSyncing"] = json!(account.running);
        summary["import"] = json!((!account.complete).then(|| json!({
            "reachedQuarter":account.next_quarter,"joinedAt":account.account_created_at
        })));
        summary["pullRequests"] = Value::Array(pulls);
        Ok(Json(json!({"connection":connection, "activity":summary})).into_response())
    } else {
        summary["configured"] = json!(true);
        summary["connected"] = json!(true);
        summary["status"] = json!(account.status);
        summary["shareTotals"] = json!(account.share_totals);
        summary["installUrl"] = json!(install);
        summary["lastSyncedAt"] = json!(account.last_synced_at.map(iso));
        summary["sync"] = json!({
            "phase":if account.complete {"current"} else {"backfilling"},
            "running":account.running, "message":account.needs_bun.then_some("GitHub sync failed. Please try again."), "reachedQuarter":account.next_quarter,
            "accountCreatedAt":account.account_created_at
        });
        summary["recentPullRequests"] = Value::Array(pulls);
        Ok(Json(summary).into_response())
    }
}

#[derive(FromRow)]
struct Pull {
    repo: String,
    number: i32,
    title: Option<String>,
    state: String,
    is_draft: bool,
    opened_at: NaiveDateTime,
    merged_at: Option<NaiveDateTime>,
    closed_at: Option<NaiveDateTime>,
}

impl Pull {
    fn present(self, mobile: bool) -> Value {
        json!({
            (if mobile {"repository"} else {"repo"}):self.repo,
            "number":self.number, "title":self.title, "state":self.state,"isDraft":self.is_draft,
            "openedAt":iso(self.opened_at), "mergedAt":self.merged_at.map(iso),
            "closedAt":self.closed_at.map(iso),
            "url":format!("https://github.com/{}/pull/{}",self.repo,self.number)
        })
    }
}

#[derive(FromRow)]
struct Activity {
    day: NaiveDate,
    name: Option<String>,
    is_private: Option<bool>,
    kind: String,
    n: i64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    commits: i64,
    prs_opened: i64,
    prs_merged: i64,
    prs_closed: i64,
    reviews: i64,
    comments: i64,
    issues_opened: i64,
}

impl Counts {
    fn add(&mut self, row: &Activity) {
        match row.kind.as_str() {
            "commit" => self.commits += row.n,
            "pr_opened" => self.prs_opened += row.n,
            "pr_merged" => self.prs_merged += row.n,
            "pr_closed" => self.prs_closed += row.n,
            "review" => self.reviews += row.n,
            "comment" | "review_comment" => self.comments += row.n,
            "issue_opened" => self.issues_opened += row.n,
            _ => (),
        }
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    is_private: bool,
    total: i64,
    #[serde(flatten)]
    counts: Counts,
}

fn summarize<const DIRECT: bool>(
    rows: Vec<Activity>,
    today: NaiveDate,
    week_start: NaiveDate,
    calendar: NaiveDate,
    restricted: &Value,
    mobile: bool,
) -> Option<Value> {
    let mut days = BTreeMap::<_, Counts>::new();
    let mut years = BTreeMap::<_, Counts>::new();
    let mut repos = BTreeMap::<_, Repo>::new();
    let mut private = BTreeMap::<String, i64>::new();
    let (mut week, mut month, mut year) = (Counts::default(), Counts::default(), Counts::default());
    for row in rows {
        let day = row.day;
        years.entry(day.year()).or_default().add(&row);
        if day >= calendar {
            days.entry(day).or_default().add(&row);
        }
        if day <= today {
            if day >= week_start {
                week.add(&row);
            }
            if day >= today.with_day(1)? {
                month.add(&row);
            }
            if day.year() == today.year() {
                year.add(&row);
            }
        }
        if row.is_private == Some(true)
            && matches!(
                row.kind.as_str(),
                "commit" | "pr_opened" | "issue_opened" | "review"
            )
        {
            *private
                .entry(format!("{}Q{}", day.year(), day.quarter()))
                .or_default() += row.n;
        }
        if day.year() >= today.year()
            && let Some(name) = &row.name
        {
            let repo = repos.entry(name.clone()).or_default();
            if repo.total > 0 && Some(repo.is_private) != row.is_private {
                return None;
            }
            repo.is_private = row.is_private?;
            repo.total += row.n;
            repo.counts.add(&row);
        }
    }
    let mut uncounted = 0_i64;
    for (quarter, count) in restricted.as_object()? {
        let missing = count.as_i64()? - private.get(quarter).copied().unwrap_or_default();
        uncounted = uncounted.checked_add(missing.max(0))?;
    }
    let mut repos: Vec<_> = repos.into_iter().filter(|(_, r)| r.total > 0).collect();
    if !DIRECT {
        repos.sort_by_key(|(_, r)| std::cmp::Reverse(r.total));
    }
    // GitHub repo paths use ASCII. Keep the private parity handoff for ties.
    if DIRECT {
        repos.sort_by_key(|(name, r)| (std::cmp::Reverse(r.total), name.to_ascii_lowercase()));
    } else if repos
        .windows(2)
        .take(12)
        .any(|pair| pair[0].1.total == pair[1].1.total)
    {
        return None;
    }
    let repos: Vec<_> = repos
        .into_iter()
        .take(12)
        .map(|(name, repo)| {
            let mut item = json!(repo);
            item["name"] = json!(name);
            item
        })
        .collect();
    let days: Vec<_> = days
        .into_iter()
        .map(|(day, counts)| {
            let mut item = json!(counts);
            item[if mobile { "date" } else { "day" }] = json!(day);
            item
        })
        .collect();
    let years: Vec<_> = years
        .into_iter()
        .rev()
        .map(|(year, counts)| {
            let mut item = json!(counts);
            item["year"] = json!(year);
            item
        })
        .collect();
    Some(json!({
        "today":today, "weekStart":week_start, "days":days,"years":years,
        "totals":{"week":week,"month":month,"year":year},
        (if mobile {"repositories"} else {"repos"}):repos,
        (if mobile {"uncountedContributions"} else {"restrictedCount"}):uncounted
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_slugs_follow_github_character_and_length_limits() {
        assert!(valid_slug("a"));
        assert!(valid_slug(&"z".repeat(100)));
        for s in [
            "",
            "-first",
            "end-",
            "has_underscore",
            "not ascii",
            "UPPER",
            &"a".repeat(101),
        ] {
            assert!(!valid_slug(s));
        }
    }
    #[test]
    fn week_crosses_years_and_restricted_work_is_subtracted_per_quarter() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let monday = today - Days::new(3);
        let row = |day, kind: &str, n| Activity {
            day,
            kind: kind.into(),
            name: Some("example/repo".into()),
            is_private: Some(true),
            n,
        };
        let summary = summarize::<false>(
            vec![
                row(monday, "commit", 8),
                row(today, "comment", 2),
                row(today, "review_comment", 3),
                row(today + Days::new(1), "review", 1),
            ],
            today,
            monday,
            monday - Days::new(364),
            &json!({"2025Q4":1,"2026Q1":4}),
            true,
        )
        .unwrap();
        assert_eq!(summary["totals"]["week"]["commits"], 8);
        assert_eq!(summary["totals"]["year"]["commits"], 0);
        assert_eq!(summary["totals"]["month"]["comments"], 5);
        assert_eq!(summary["totals"]["week"]["reviews"], 0);
        assert_eq!(summary["repositories"][0]["total"], 6);
        assert_eq!(summary["days"][0]["date"], "2025-12-29");
        assert_eq!(summary["uncountedContributions"], 3);
    }
}
