//! Who sees the shelf, in the database.
use kamille_platform::{
    database::{Error, scalar},
    preferences::{self, Shared},
};
use serde_json::Value;
use sqlx::PgPool;

/// Who sees a new title, and how many titles each may see. SQL writes the answer.
pub(crate) async fn sharing(pool: &PgPool, user: &str) -> Result<Value, Error> {
    let default = preferences::default_visibility(pool, user, Shared::Watching).await?;
    let sharing = scalar(
        "SELECT jsonb_build_object(
            'defaultVisibility', $2::text,
            'counts', jsonb_build_object(
                'public', count(*) FILTER (WHERE visibility = 'public'),
                'followers', count(*) FILTER (WHERE visibility = 'followers'),
                'private', count(*) FILTER (WHERE visibility = 'private')
            )
         )
         FROM watch_entries
         WHERE user_id = $1 AND deleted_at IS NULL",
    );
    Ok(sharing.bind(user).bind(default).fetch_one(pool).await?)
}
