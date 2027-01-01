//! What the reader login may see of a library: no details, only IDs and times.
//! SeaORM builds the queries, so the compiler checks their columns. SQLx runs them,
//! because SeaORM cannot follow `DATABASE_PREPARED_STATEMENTS`.
use super::{
    Error,
    entities::{connection, playlists, plays},
};
use crate::core::time::Position;
use chrono::{DateTime, NaiveDateTime, Utc};
use kamille_platform::database::PREPARE;
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    Select,
    sea_query::{NullOrdering, PostgresQueryBuilder},
};
use sea_query_binder::SqlxBinder;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, postgres::PgRow};

/// The rows of a query that names its columns.
async fn rows<E, T>(pool: &PgPool, select: Select<E>) -> Result<Vec<T>, Error>
where
    E: EntityTrait,
    T: for<'r> FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, values) = select.into_query().build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_as_with(&sql, values)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await?)
}

/// When it was, the track, and until when the row may be shown.
pub(crate) type Play = (DateTime<Utc>, String, DateTime<Utc>);

/// Newest first. At the same time, the higher track ID comes first.
pub(crate) async fn plays(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u32,
) -> Result<Vec<Play>, Error> {
    rows(pool, select_plays(user, binding, since, before, limit)).await
}
fn select_plays(
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u32,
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
        .limit(u64::from(limit))
}

/// How far a playlist is read.
#[derive(FromRow)]
struct State {
    playlist_id: String,
    listed_until: Option<DateTime<Utc>>,
    read_until: Option<DateTime<Utc>>,
    item_count: Option<i32>,
    refused: Option<bool>,
    complete: bool,
    refreshing: bool,
    stored: i64,
}
impl State {
    fn view(&self) -> Value {
        let time = |at: Option<DateTime<Utc>>| at.map(|at| at.timestamp_millis());
        json!({
            "listed": time(self.listed_until), "read": time(self.read_until),
            "count": self.item_count, "refused": self.refused, "complete": self.complete,
            "refreshing": self.refreshing, "stored": self.stored,
        })
    }
}
fn select_library(user: &str, binding: &str) -> Select<playlists::Entity> {
    use playlists::Column::{Binding, UserId};
    playlists::Entity::find()
        .select_only()
        .filter(UserId.eq(user))
        .filter(Binding.eq(binding))
}
fn with_state(select: Select<playlists::Entity>) -> Select<playlists::Entity> {
    use playlists::Column::{
        Complete, ItemCount, ListedUntil, PlaylistId, ReadUntil, Refreshing, Refused, Stored,
    };
    select.columns([
        PlaylistId,
        ListedUntil,
        ReadUntil,
        ItemCount,
        Refused,
        Complete,
        Refreshing,
        Stored,
    ])
}
/// Liked songs have no position and come first.
fn in_order(select: Select<playlists::Entity>) -> Select<playlists::Entity> {
    use playlists::Column::{PlaylistId, Position};
    select
        .order_by_with_nulls(Position, Order::Asc, NullOrdering::First)
        .order_by_asc(PlaylistId)
}

/// How far each playlist is read, in the order of the library.
pub(crate) async fn playlists(
    pool: &PgPool,
    user: &str,
    binding: &str,
) -> Result<Vec<(String, Value)>, Error> {
    let select = in_order(with_state(select_library(user, binding)));
    let found: Vec<State> = rows(pool, select).await?;
    Ok(found
        .into_iter()
        .map(|state| (state.playlist_id.clone(), state.view()))
        .collect())
}

/// The same for one playlist, or null if it is not in the library.
pub(crate) async fn playlist(
    pool: &PgPool,
    user: &str,
    binding: &str,
    id: &str,
) -> Result<Value, Error> {
    let select =
        with_state(select_library(user, binding)).filter(playlists::Column::PlaylistId.eq(id));
    let found: Vec<State> = rows(pool, select).await?;
    Ok(found.first().map_or(Value::Null, State::view))
}

/// The playlists in the order of the library.
pub(crate) async fn playlist_ids(
    pool: &PgPool,
    user: &str,
    binding: &str,
) -> Result<Vec<String>, Error> {
    // Without the state, the database does not count the songs of each playlist.
    let select = select_library(user, binding).column(playlists::Column::PlaylistId);
    let found: Vec<(String,)> = rows(pool, in_order(select)).await?;
    Ok(found.into_iter().map(|(id,)| id).collect())
}

/// The status of a connection, and whether the feed shows playlists and liked
/// songs. Liked songs follow the playlists until they have a switch of their own.
pub(crate) async fn sharing(
    pool: &PgPool,
    user: &str,
) -> Result<Option<(String, bool, Option<bool>)>, Error> {
    use connection::Column::{LikedEnabled, SharesPlaylists, Status, UserId};
    let select = connection::Entity::find()
        .select_only()
        .columns([Status, SharesPlaylists, LikedEnabled])
        .filter(UserId.eq(user));
    Ok(rows(pool, select).await?.pop())
}

/// When a connected account was last read, in UTC.
pub(crate) async fn last_synced(pool: &PgPool, user: &str) -> Result<Option<NaiveDateTime>, Error> {
    use connection::Column::{LastSyncedAt, Status, UserId};
    let select = connection::Entity::find()
        .select_only()
        .column(LastSyncedAt)
        .filter(UserId.eq(user))
        .filter(Status.eq("connected"));
    let found: Vec<(Option<NaiveDateTime>,)> = rows(pool, select).await?;
    Ok(found.first().and_then(|(at,)| *at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The query, without the name of its one view before each column.
    fn sql<E: EntityTrait>(select: Select<E>) -> String {
        let text = select.into_query().to_string(PostgresQueryBuilder);
        regex::Regex::new(r#""kamille_api_music_\w+"\."#)
            .unwrap()
            .replace_all(&text, "")
            .into_owned()
    }

    #[test]
    fn a_page_of_plays_starts_after_the_last_one() {
        let at = |day| format!("2026-01-{day}T00:00:00Z").parse().unwrap();
        let page = |before| sql(select_plays("me", "b", at("01"), before, 3));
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
    fn liked_songs_come_first_and_only_the_state_counts_songs() {
        let end = r#" FROM "public"."kamille_api_music_playlists" WHERE "user_id" = 'me' AND "binding" = 'b' ORDER BY "position" ASC NULLS FIRST, "playlist_id" ASC"#;
        let library = || select_library("me", "b");
        let ids = in_order(library().column(playlists::Column::PlaylistId));
        assert_eq!(sql(ids), format!(r#"SELECT "playlist_id"{end}"#));
        assert_eq!(
            sql(in_order(with_state(library()))),
            format!(
                r#"SELECT "playlist_id", "listed_until", "read_until", "item_count", "refused", "complete", "refreshing", "stored"{end}"#
            )
        );
    }
}

#[cfg(all(test, feature = "queue-rehearsal"))]
mod database;
