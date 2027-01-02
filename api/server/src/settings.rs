use axum::{Extension, Json, extract::State, http::header, response::IntoResponse};
use serde::Serialize;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User};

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
