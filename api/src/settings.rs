use axum::{
    Extension, Json, Router, extract::State, http::header, response::IntoResponse, routing::get,
};
use chrono::NaiveDate;
use serde::Serialize;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/settings/social", get(social))
        .route("/api/settings/weather", get(weather))
        .route("/api/weather", get(weather_range))
        .route("/api/fitness/preferences", get(fitness))
        .route("/api/notifications/unread-count", get(unread_count))
}

#[derive(Default, FromRow)]
pub(crate) struct Social {
    pub(crate) profile_visibility: Option<String>,
    pub(crate) bio: Option<String>,
    pub(crate) location: Option<String>,
    pub(crate) website: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct SocialResponse {
    pub(crate) settings: SocialSettings,
}

#[derive(Serialize)]
pub(crate) struct SocialSettings {
    pub(crate) profile_visibility: &'static str,
    pub(crate) bio: Option<String>,
    pub(crate) location: Option<String>,
    pub(crate) website: Option<String>,
}

impl Social {
    pub(crate) fn response(self) -> SocialResponse {
        // Only an explicit 'public' is public. Preserve whitespace in saved texts.
        let visibility = match self.profile_visibility.as_deref() {
            Some("public") => "public",
            _ => "private",
        };
        SocialResponse {
            settings: SocialSettings {
                profile_visibility: visibility,
                bio: self.bio.filter(|text| !text.is_empty()),
                location: self.location.filter(|text| !text.is_empty()),
                website: self.website.filter(|text| !text.is_empty()),
            },
        }
    }
}

pub(crate) async fn social(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<impl IntoResponse, ApiError> {
    let row = sqlx::query_as::<_, Social>(
        "SELECT profile_visibility, bio, location, website
         FROM user_social_settings WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to get social settings"))?;
    // Bun's Response.json sets the charset on this route.
    Ok((
        [(header::CONTENT_TYPE, "application/json;charset=utf-8")],
        Json(row.unwrap_or_default().response()),
    ))
}

#[derive(Default, FromRow)]
pub(crate) struct Weather {
    pub(crate) name: Option<String>,
    pub(crate) effective_from: Option<NaiveDate>,
    pub(crate) temperature_unit: Option<String>,
    pub(crate) fitness_distance_unit: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WeatherResponse {
    pub(crate) location: Option<Location>,
    pub(crate) temperature_unit: &'static str,
}

#[derive(Serialize)]
pub(crate) struct Location {
    name: String,
    since: NaiveDate,
}

impl Weather {
    pub(crate) fn response(self) -> WeatherResponse {
        let unit = match self.temperature_unit.as_deref() {
            Some("c") => "c",
            Some("f") => "f",
            _ if self.fitness_distance_unit.as_deref() == Some("mi") => "f",
            _ => "c",
        };
        let location = self
            .name
            .zip(self.effective_from)
            .map(|(name, since)| Location { name, since });
        WeatherResponse {
            location,
            temperature_unit: unit,
        }
    }
}

// Missing or stale forecasts still need the provider and its shared refresh
// budget. Return a handoff for the whole range rather than a partial week.
async fn weather_range(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    axum::extract::Query(params): axum::extract::Query<Vec<(String, String)>>,
) -> Result<axum::response::Response, ApiError> {
    load_weather(
        State(pool),
        Extension(user),
        axum::extract::Query(params),
        None,
    )
    .await
}
pub(crate) async fn load_weather(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    axum::extract::Query(params): axum::extract::Query<Vec<(String, String)>>,
    direct: Option<bool>,
) -> Result<axum::response::Response, ApiError> {
    use crate::{pagination::param, training_week::web_date};
    use axum::http::StatusCode;
    use serde_json::json;
    let field = |key: &str| {
        param(&params, key)
            .filter(|s| !s.is_empty())
            .map(web_date)
            .transpose()
    };
    let (start, end) = match (field("start"), field("end")) {
        (Err(details), _) | (_, Err(details)) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"Invalid request data","details":details})),
            )
                .into_response());
        }
        (Ok(Some(start)), Ok(Some(end))) if start <= end => (start, end),
        _ => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"Pass start and end as YYYY-MM-DD"})),
            )
                .into_response());
        }
    };
    let count = (end - start).num_days() + 1;
    if count > 42 {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"Ask for at most 42 days at a time"})),
        )
            .into_response());
    }
    // Select both the current display name and the dated rows from the
    // same snapshot. Postgres real -> JSON uses the short decimal form.
    let (name,unit,distance,days)=sqlx::query_as::<_,(Option<String>,Option<String>,Option<String>,serde_json::Value)>(
      "SELECT (SELECT name FROM weather_locations WHERE user_id=$1 ORDER BY effective_from DESC LIMIT 1),
       (SELECT preferences->>'weatherTemperatureUnit' FROM user_preferences WHERE user_id=$1),
       (SELECT fitness_distance_unit FROM user_preferences WHERE user_id=$1),
       COALESCE((SELECT jsonb_agg(jsonb_build_object(
         'date',date,'temperatureMaxC',temperature_max_c,'temperatureMinC',temperature_min_c,
         'precipitationMm',precipitation_mm,'weatherCode',weather_code,
         'kind',CASE WHEN final THEN 'observed' ELSE 'forecast' END) ORDER BY date)
         FROM public.kamille_api_weather_range WHERE user_id=$1 AND date BETWEEN $2 AND $3
          AND ($4 OR final OR fetched_at > (statement_timestamp() AT TIME ZONE 'UTC') - interval '1 hour')), '[]'::jsonb)"
    ).bind(&user.id).bind(start).bind(end).bind(direct.is_some()).persistent(*crate::database::PREPARE).fetch_one(&pool).await.map_err(|e|ApiError::database(e,"Failed to load weather"))?;
    if direct.is_none() && name.is_some() && days.as_array().map(Vec::len) != Some(count as usize) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let unit = Weather {
        temperature_unit: unit,
        fitness_distance_unit: distance,
        ..Default::default()
    }
    .response()
    .temperature_unit;
    let mut result =
        json!({"location":name.map(|name|json!({"name":name})),"temperatureUnit":unit,"days":days});
    if direct == Some(true) {
        result["refreshing"] = json!(true);
    }
    Ok(Json(result).into_response())
}

pub(crate) async fn weather(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<WeatherResponse>, ApiError> {
    // The unit and the latest saved place can each exist without the other.
    let row = sqlx::query_as::<_, Weather>(
        "SELECT name, effective_from,
                preferences ->> 'weatherTemperatureUnit' AS temperature_unit,
                fitness_distance_unit
         FROM (VALUES ($1::text)) AS owner(user_id)
         LEFT JOIN user_preferences USING (user_id)
         LEFT JOIN weather_locations USING (user_id)
         ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load weather settings"))?;
    Ok(Json(row.response()))
}

#[derive(Default, FromRow)]
pub(crate) struct Fitness {
    pub(crate) fitness_weight_unit: Option<String>,
    pub(crate) fitness_distance_unit: Option<String>,
    pub(crate) fitness_elevation_unit: Option<String>,
    pub(crate) fitness_rest_seconds: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Units<T> {
    pub(crate) fitness_weight_unit: T,
    pub(crate) fitness_distance_unit: T,
    pub(crate) fitness_elevation_unit: T,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FitnessResponse {
    #[serde(flatten)]
    pub(crate) units: Units<String>,
    saved: Units<bool>,
    fitness_rest_seconds: Option<i32>,
}

impl Fitness {
    pub(crate) fn response(self) -> FitnessResponse {
        let weight = self
            .fitness_weight_unit
            .filter(|s| matches!(s.as_str(), "kg" | "lbs"));
        let distance = self
            .fitness_distance_unit
            .filter(|s| matches!(s.as_str(), "km" | "mi"));
        let elevation = self
            .fitness_elevation_unit
            .filter(|s| matches!(s.as_str(), "m" | "ft"));
        FitnessResponse {
            saved: Units {
                fitness_weight_unit: weight.is_some(),
                fitness_distance_unit: distance.is_some(),
                fitness_elevation_unit: elevation.is_some(),
            },
            units: Units {
                fitness_weight_unit: weight.unwrap_or_else(|| "kg".into()),
                fitness_distance_unit: distance.unwrap_or_else(|| "km".into()),
                fitness_elevation_unit: elevation.unwrap_or_else(|| "m".into()),
            },
            fitness_rest_seconds: self.fitness_rest_seconds.filter(|s| (15..=900).contains(s)),
        }
    }
}

pub(crate) async fn fitness(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<FitnessResponse>, ApiError> {
    let row = sqlx::query_as::<_, Fitness>(
        "SELECT fitness_weight_unit, fitness_distance_unit, fitness_elevation_unit,
                fitness_rest_seconds
         FROM user_preferences WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to fetch preferences"))?;
    Ok(Json(row.unwrap_or_default().response()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnreadCount {
    unread_count: i32,
}

pub(crate) async fn unread_count(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<UnreadCount>, ApiError> {
    // Match shownTo(userId, "website") and notBlocked in the Bun service.
    let count = sqlx::query_scalar::<_, i32>(
        "SELECT count(*)::int FROM notifications
         WHERE user_id = $1 AND read_at IS NULL
           AND (actor_id IS NULL OR (
                actor_id NOT IN (SELECT blocked_id FROM user_blocks WHERE blocker_id = $1)
            AND actor_id NOT IN (SELECT blocker_id FROM user_blocks WHERE blocked_id = $1)
           ))",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to count unread notifications"))?;
    Ok(Json(UnreadCount {
        unread_count: count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicit_public_is_public_and_empty_text_is_null() {
        let defaults = json!({"settings": {
            "profile_visibility": "private", "bio": null, "location": null, "website": null
        }});
        assert_eq!(json!(Social::default().response()), defaults);
        let unknown = Social {
            profile_visibility: Some("PUBLIC".into()),
            bio: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(json!(unknown.response()), defaults);
        let public = Social {
            profile_visibility: Some("public".into()),
            location: Some("  ".into()),
            ..Default::default()
        };
        assert_eq!(
            json!(public.response())["settings"],
            json!({
                "profile_visibility": "public", "bio": null, "location": "  ", "website": null
            })
        );
    }

    #[test]
    fn weather_uses_saved_unit_then_distance_then_celsius() {
        assert_eq!(
            json!(Weather::default().response()),
            json!({"location": null, "temperatureUnit": "c"})
        );
        let miles = Weather {
            temperature_unit: Some("unknown".into()),
            fitness_distance_unit: Some("mi".into()),
            ..Default::default()
        };
        assert_eq!(json!(miles.response())["temperatureUnit"], "f");
        let explicit = Weather {
            name: Some("London".into()),
            effective_from: NaiveDate::from_ymd_opt(2026, 3, 9),
            temperature_unit: Some("c".into()),
            fitness_distance_unit: Some("mi".into()),
        };
        assert_eq!(
            json!(explicit.response()),
            json!({
                "location": {"name": "London", "since": "2026-03-09"}, "temperatureUnit": "c"
            })
        );
    }

    #[test]
    fn only_saved_fitness_units_are_marked_saved() {
        let partial = Fitness {
            fitness_weight_unit: Some("kg".into()),
            fitness_elevation_unit: Some("invalid".into()),
            ..Default::default()
        };
        assert_eq!(
            json!(partial.response()),
            json!({
                "fitnessWeightUnit": "kg", "fitnessDistanceUnit": "km", "fitnessElevationUnit": "m",
                "fitnessRestSeconds": null,
                "saved": {"fitnessWeightUnit": true, "fitnessDistanceUnit": false, "fitnessElevationUnit": false}
            })
        );
        for (seconds, expected) in [(14, None), (15, Some(15)), (900, Some(900)), (901, None)] {
            let row = Fitness {
                fitness_rest_seconds: Some(seconds),
                ..Default::default()
            };
            assert_eq!(json!(row.response())["fitnessRestSeconds"], json!(expected));
        }
    }
}
