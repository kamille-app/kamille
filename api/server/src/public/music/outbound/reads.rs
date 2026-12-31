use super::entities::{connection, playlists, plays};
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, Condition, DatabaseConnection, DbErr, DerivePartialModel, EntityTrait,
    FromQueryResult, Order, QueryFilter, QueryOrder, QuerySelect, RuntimeErr, Select,
    SqlxPostgresConnector, prelude::DateTimeUtc, sea_query::NullOrdering,
};
use serde_json::{Value, json};
use sqlx::PgPool;

/// The same connections, limits and session settings: this wraps the pool.
pub fn orm(pool: &PgPool) -> DatabaseConnection {
    SqlxPostgresConnector::from_sqlx_postgres_pool(pool.clone())
}

/// The error SQLx would have given, for the callers that tell errors apart.
pub fn failure(error: DbErr) -> sqlx::Error {
    use sea_orm::ConnAcquireErr;
    match error {
        DbErr::Conn(RuntimeErr::SqlxError(e))
        | DbErr::Exec(RuntimeErr::SqlxError(e))
        | DbErr::Query(RuntimeErr::SqlxError(e)) => e,
        DbErr::ConnectionAcquire(ConnAcquireErr::Timeout) => sqlx::Error::PoolTimedOut,
        DbErr::ConnectionAcquire(ConnAcquireErr::ConnectionClosed) => sqlx::Error::PoolClosed,
        other => sqlx::Error::Decode(Box::new(other)),
    }
}

/// When it was played, the track, and until when the row may be shown.
pub type Play = (DateTime<Utc>, String, DateTime<Utc>);
/// The last play of the page before. Without a track, everything at that moment
/// counts as shown.
pub type Position<'a> = (DateTime<Utc>, Option<&'a str>);

pub fn select_plays(
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u64,
) -> Select<plays::Entity> {
    use plays::Column::{Binding, ExpiresAt, PlayedAt, TrackId, UserId};
    let mut select = plays::Entity::find()
        .select_only()
        .columns([PlayedAt, TrackId, ExpiresAt])
        .filter(UserId.eq(user))
        .filter(Binding.eq(binding))
        .filter(PlayedAt.gt(since));
    if let Some((at, track)) = before {
        let mut earlier = Condition::any().add(PlayedAt.lt(at));
        if let Some(track) = track {
            earlier = earlier.add(PlayedAt.eq(at).and(TrackId.lt(track)));
        }
        select = select.filter(earlier);
    }
    select
        .order_by_desc(PlayedAt)
        .order_by_desc(TrackId)
        .limit(limit)
}

pub async fn plays(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u64,
) -> sqlx::Result<Vec<Play>> {
    select_plays(user, binding, since, before, limit)
        .into_tuple()
        .all(&orm(pool))
        .await
        .map_err(failure)
}

/// How far Kamille has read a playlist. The query asks for these columns only.
#[derive(Debug, PartialEq, FromQueryResult, DerivePartialModel)]
#[sea_orm(entity = "playlists::Entity")]
pub struct ReadState {
    pub playlist_id: String,
    pub listed_until: Option<DateTimeUtc>,
    pub read_until: Option<DateTimeUtc>,
    pub item_count: Option<i32>,
    pub refused: Option<bool>,
    pub complete: bool,
    pub refreshing: bool,
    pub stored: i64,
}

impl ReadState {
    fn view(self) -> (String, Value) {
        let ms = |at: Option<DateTimeUtc>| at.map(|at| at.timestamp_millis());
        let view = json!({
            "listed": ms(self.listed_until), "read": ms(self.read_until),
            "count": self.item_count, "refused": self.refused, "complete": self.complete,
            "refreshing": self.refreshing, "stored": self.stored,
        });
        (self.playlist_id, view)
    }
}

pub fn select_playlists(user: &str, binding: &str) -> Select<playlists::Entity> {
    use playlists::Column::{Binding, PlaylistId, Position, UserId};
    playlists::Entity::find()
        .filter(UserId.eq(user))
        .filter(Binding.eq(binding))
        // The liked songs have no position and stay on top.
        .order_by_with_nulls(Position, Order::Asc, NullOrdering::First)
        .order_by_asc(PlaylistId)
}

pub async fn playlists(
    pool: &PgPool,
    user: &str,
    binding: &str,
) -> sqlx::Result<Vec<(String, Value)>> {
    let rows = select_playlists(user, binding)
        .into_partial_model::<ReadState>()
        .all(&orm(pool))
        .await
        .map_err(failure)?;
    Ok(rows.into_iter().map(ReadState::view).collect())
}

/// Whether playlists and liked songs are shared, of a connected account.
pub async fn sharing(pool: &PgPool, user: &str) -> sqlx::Result<Option<(bool, Option<bool>)>> {
    use connection::Column::{LikedEnabled, SharesPlaylists, Status, UserId};
    connection::Entity::find()
        .select_only()
        .columns([SharesPlaylists, LikedEnabled])
        .filter(UserId.eq(user))
        .filter(Status.eq("connected"))
        .into_tuple()
        .one(&orm(pool))
        .await
        .map_err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::{DbBackend, QueryTrait};

    fn sql(select: &impl QueryTrait) -> String {
        let text = select.build(DbBackend::Postgres).to_string();
        // Each column is written with its table.
        text.replace("\"kamille_api_music_plays\".", "")
            .replace("\"kamille_api_music_playlists\".", "")
    }

    #[test]
    fn a_page_of_plays_starts_after_the_last_one() {
        let at = |day| format!("2026-01-{day}T00:00:00Z").parse().unwrap();
        let page = |before| sql(&select_plays("me", "b", at("01"), before, 3));
        let query = |more: &str| {
            format!(
                r#"SELECT "played_at", "track_id", "expires_at" FROM "public"."kamille_api_music_plays" WHERE "user_id" = 'me' AND "binding" = 'b' AND "played_at" > '2026-01-01 00:00:00.000000 +00:00'{more} ORDER BY "played_at" DESC, "track_id" DESC LIMIT 3"#
            )
        };
        let moment = "'2026-01-09 00:00:00.000000 +00:00'";
        assert_eq!(page(None), query(""));
        assert_eq!(
            page(Some((at("09"), None))),
            query(&format!(r#" AND "played_at" < {moment}"#))
        );
        assert_eq!(
            page(Some((at("09"), Some("t")))),
            query(&format!(
                r#" AND ("played_at" < {moment} OR ("played_at" = {moment} AND "track_id" < 't'))"#
            ))
        );
    }

    #[test]
    fn liked_songs_come_first() {
        let query = sql(&select_playlists("me", "b"));
        let order = r#" WHERE "user_id" = 'me' AND "binding" = 'b' ORDER BY "position" ASC NULLS FIRST, "playlist_id" ASC"#;
        assert!(query.ends_with(order), "{query}");
    }

    #[test]
    fn errors_keep_what_callers_tell_apart() {
        use sea_orm::ConnAcquireErr::Timeout;
        assert!(matches!(
            failure(DbErr::ConnectionAcquire(Timeout)),
            sqlx::Error::PoolTimedOut
        ));
        let inner = RuntimeErr::SqlxError(sqlx::Error::WorkerCrashed);
        assert!(matches!(
            failure(DbErr::Query(inner)),
            sqlx::Error::WorkerCrashed
        ));
    }
}
