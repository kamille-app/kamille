//! What an account chose in its settings, for the features that need it. Its time zone
//! and day are in `zones`.
use crate::database::{Error, record, scalar};
use sqlx::PgPool;

/// Whether the account weighs in pounds. Everybody else uses kilograms.
pub async fn uses_pounds(pool: &PgPool, user: &str) -> Result<bool, Error> {
    let pounds = "SELECT EXISTS(SELECT FROM public.user_preferences
                                 WHERE user_id = $1 AND fitness_weight_unit = 'lbs')";
    Ok(scalar(pounds).bind(user).fetch_one(pool).await?)
}

/// The unit for temperatures: the saved one, or what goes with the unit for distances.
pub fn temperature_unit(saved: Option<&str>, distance: Option<&str>) -> &'static str {
    match saved {
        Some("c") => "c",
        Some("f") => "f",
        _ if distance == Some("mi") => "f",
        _ => "c",
    }
}

/// The unit in which an account reads temperatures, `c` or `f`.
pub async fn temperature_unit_of(pool: &PgPool, user: &str) -> Result<&'static str, Error> {
    let chosen = record::<(Option<String>, Option<String>)>(
        "SELECT preferences->>'weatherTemperatureUnit', fitness_distance_unit
           FROM public.user_preferences WHERE user_id = $1",
    );
    let chosen = chosen.bind(user).fetch_optional(pool).await?;
    let (saved, distance) = chosen.unwrap_or_default();
    Ok(temperature_unit(saved.as_deref(), distance.as_deref()))
}

/// What an account can share without choosing it for each one.
#[derive(Clone, Copy)]
pub enum Shared {
    Recipes,
    Watching,
}

/// Who sees a new one: `public`, `followers` or `private`.
pub async fn default_visibility(pool: &PgPool, user: &str, what: Shared) -> sqlx::Result<String> {
    let (sql, unset) = match what {
        Shared::Recipes => (
            "SELECT recipes_visibility FROM public.user_social_settings WHERE user_id = $1",
            "followers",
        ),
        Shared::Watching => (
            "SELECT watching_visibility FROM public.user_social_settings WHERE user_id = $1",
            "private",
        ),
    };
    let chosen: Option<String> = scalar(sql).bind(user).fetch_optional(pool).await?;
    Ok(chosen.unwrap_or_else(|| unset.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temperature_has_the_saved_unit_then_that_of_distances_then_celsius() {
        for (saved, distance, unit) in [
            (None, None, "c"),
            (Some("unknown"), Some("mi"), "f"),
            (Some("unknown"), Some("km"), "c"),
            (Some("c"), Some("mi"), "c"),
            (Some("f"), None, "f"),
        ] {
            assert_eq!(temperature_unit(saved, distance), unit);
        }
    }
}
