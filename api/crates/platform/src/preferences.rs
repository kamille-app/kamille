//! What an account chose in its settings, for the features that need it. Its time zone
//! and day are in `zones`.
use crate::database::{Error, record, scalar};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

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

/// What to drink in a day, in millilitres, for who has not chosen it.
const FLUID_GOAL: u16 = 2500;

/// Nothing for what can be no goal.
fn millilitres(saved: &Value) -> Option<f64> {
    saved.as_f64().filter(|ml| (500.0..=8000.0).contains(ml))
}

/// What to drink in a day, in millilitres: the saved goal as it is, or the one for everybody.
pub fn fluid_goal(saved: Option<Value>) -> Value {
    saved
        .filter(|goal| millilitres(goal).is_some())
        .unwrap_or_else(|| json!(FLUID_GOAL))
}

/// What an account wants to drink in a day, in millilitres.
pub async fn fluid_goal_of(pool: &PgPool, user: &str) -> sqlx::Result<f64> {
    let goal = "SELECT preferences #> '{nutrition,fluidGoalMl}'
                  FROM public.user_preferences WHERE user_id = $1";
    let saved: Option<Option<Value>> = scalar(goal).bind(user).fetch_optional(pool).await?;
    let saved = saved.flatten().and_then(|goal| millilitres(&goal));
    Ok(saved.unwrap_or(FLUID_GOAL.into()))
}

/// What an account can share without choosing it for each one.
#[derive(Clone, Copy)]
pub enum Shared {
    Recipes,
    Watching,
}

impl Shared {
    /// As `kamille_api_write_sharing` calls it.
    fn name(self) -> &'static str {
        match self {
            Shared::Recipes => "recipes",
            Shared::Watching => "watching",
        }
    }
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

/// Save who sees a new one, and with `existing` also who sees those that are there. The
/// answer is that of the SQL function, which refuses what cannot be chosen.
pub async fn save_default_visibility(
    pool: &PgPool,
    user: &str,
    what: Shared,
    visibility: &str,
    existing: bool,
) -> sqlx::Result<Value> {
    // No key: the website sends none, and the app does not use this. So nothing marks a
    // request as a repeat, and each call is an operation of its own.
    scalar("SELECT public.kamille_api_write_sharing($1,$2,$3,$4,$5,NULL,NULL)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(what.name())
        .bind(visibility)
        .bind(existing)
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_for_drinking_is_a_number_from_500_to_8000_or_2500() {
        for (saved, goal) in [
            (Some(json!(500)), json!(500)),
            (Some(json!(8000)), json!(8000)),
            // As it was saved, also with a fraction.
            (Some(json!(2750.5)), json!(2750.5)),
            (Some(json!(499.9)), json!(2500)),
            (Some(json!(8001)), json!(2500)),
            (Some(json!("3000")), json!(2500)),
            (Some(Value::Null), json!(2500)),
            (None, json!(2500)),
        ] {
            assert_eq!(fluid_goal(saved), goal);
        }
    }

    #[test]
    fn what_is_shared_has_the_name_that_sql_knows() {
        assert_eq!(Shared::Recipes.name(), "recipes");
        assert_eq!(Shared::Watching.name(), "watching");
    }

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
