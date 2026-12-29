//! A feature-gated selection of local keys. Private calendar names, Google
//! IDs, titles, locations and links never enter the reader's projections.
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/google-calendar/calendars", get(choices))
        .route("/api/calendar/events", get(events))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    pub id: Uuid,
    pub primary: bool,
    pub selected: bool,
}

fn missing(code: &str) -> Response {
    (StatusCode::NOT_FOUND, Json(json!({"code":code}))).into_response()
}

async fn choices(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // A linked account with no sources has a single NULL row.
    let (enabled,linked,rows)=sqlx::query_as::<_,(bool,bool,sqlx::types::Json<Vec<Choice>>)>(
        "SELECT EXISTS(SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1),
         count(*)>0,coalesce(jsonb_agg(jsonb_build_object('id',id,'primary',is_primary,'selected',selected))
            FILTER(WHERE id IS NOT NULL),'[]')
         FROM public.kamille_api_calendar_choices WHERE user_id=$1")
        .bind(user.id).persistent(*PREPARE).fetch_one(&pool).await
        .map_err(|e|ApiError::database(e,"Could not load calendars"))?;
    if !enabled {
        return Ok(missing("hidden"));
    }
    if !linked {
        return Ok(missing("disconnected"));
    }
    Ok(Json(json!({"choices":rows.0})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    from: NaiveDate,
    until: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}
impl Window {
    fn valid(&self) -> bool {
        // Calendar dates and UTC instants differ across DST transitions.
        let days = (self.until - self.from).num_days();
        (1..=71).contains(&days)
            && self.end >= self.start
            && (self.start.date_naive() - self.from).num_days().abs() <= 1
            && (self.end.date_naive() - self.until).num_days().abs() <= 1
    }
}

async fn events(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(w): Query<Window>,
) -> Result<Response, ApiError> {
    if !w.valid() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let (enabled,ids)=sqlx::query_as::<_,(bool,Vec<Uuid>)>(
        "SELECT EXISTS(SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1),
          ARRAY(SELECT id FROM public.kamille_api_calendar_window WHERE user_id=$1
            AND ((starts_at<$3 AND (ends_at>$2 OR starts_at>=$2)) OR (start_date<$5 AND end_date>$4))
            LIMIT 5001)")
        .bind(user.id).bind(w.start).bind(w.end).bind(w.from).bind(w.until)
        .persistent(*PREPARE).fetch_one(&pool).await
        .map_err(|e|ApiError::database(e,"Could not load calendar events"))?;
    if !enabled {
        return Ok(missing("hidden"));
    }
    // Keep the second, owner-checked lookup bounded. The local range read
    // handles larger calendars without truncating them.
    if ids.len() > 5000 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({"eventIds":ids})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_civil_days_with_a_short_dst_transition() {
        let mut w = Window {
            from: "2026-03-08".parse().unwrap(),
            until: "2026-03-09".parse().unwrap(),
            start: "2026-03-08T05:00:00Z".parse().unwrap(),
            end: "2026-03-09T04:00:00Z".parse().unwrap(),
        };
        assert!(w.valid());
        w.until = w.from;
        assert!(!w.valid());
        w.until = "2026-06-01".parse().unwrap();
        assert!(!w.valid());
    }
}
