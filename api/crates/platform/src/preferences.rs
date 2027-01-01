//! What an account chose in its settings, for the features that need it. Its time zone
//! and day are in `zones`.
use crate::database::{Error, scalar};
use sqlx::PgPool;

/// Whether the account weighs in pounds. Everybody else uses kilograms.
pub async fn uses_pounds(pool: &PgPool, user: &str) -> Result<bool, Error> {
    let pounds = "SELECT EXISTS(SELECT FROM public.user_preferences
                                 WHERE user_id = $1 AND fitness_weight_unit = 'lbs')";
    Ok(scalar(pounds).bind(user).fetch_one(pool).await?)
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
