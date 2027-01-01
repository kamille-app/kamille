//! What the reader login may see of a library: no details, only IDs and times.
use super::entities::{connection, playlists, plays};
use crate::core::{
    listening::Play,
    playlists::Progress,
    sharing::{Sharing, Switches},
    time::Position,
};
use chrono::{DateTime, NaiveDateTime, Utc};
use kamille_platform::database::{Error, rows};
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, QueryFilter, QueryOrder, QuerySelect, Select,
    sea_query::NullOrdering,
};
use sqlx::{FromRow, PgPool};

/// Newest first. At the same time, the higher track ID comes first.
pub(crate) async fn plays(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u32,
) -> Result<Vec<Play>, Error> {
    let found = rows(pool, select_plays(user, binding, since, before, limit)).await?;
    let play = |(at, track, until)| Play { at, track, until };
    Ok(found.into_iter().map(play).collect())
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
    fn into_progress(self) -> (String, Progress) {
        let time = |at: Option<DateTime<Utc>>| at.map(|at| at.timestamp_millis());
        let progress = Progress {
            listed: time(self.listed_until),
            read: time(self.read_until),
            count: self.item_count.map(i64::from),
            // Spotify has not been asked before the first read.
            refused: self.refused.unwrap_or(false),
            complete: self.complete,
            refreshing: self.refreshing,
            stored: self.stored,
        };
        (self.playlist_id, progress)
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
) -> Result<Vec<(String, Progress)>, Error> {
    let select = in_order(with_state(select_library(user, binding)));
    let found: Vec<State> = rows(pool, select).await?;
    Ok(found.into_iter().map(State::into_progress).collect())
}

/// The same for one playlist, if it is in the library.
pub(crate) async fn playlist(
    pool: &PgPool,
    user: &str,
    binding: &str,
    id: &str,
) -> Result<Option<Progress>, Error> {
    let select =
        with_state(select_library(user, binding)).filter(playlists::Column::PlaylistId.eq(id));
    let found: Option<State> = rows(pool, select).await?.pop();
    Ok(found.map(|state| state.into_progress().1))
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

/// The state of a connection, and what it shares.
pub(crate) async fn sharing(pool: &PgPool, user: &str) -> Result<Option<Sharing>, Error> {
    use connection::Column::{LikedEnabled, SharesPlaylists, Status, UserId};
    let select = connection::Entity::find()
        .select_only()
        .columns([Status, SharesPlaylists, LikedEnabled])
        .filter(UserId.eq(user));
    let found = rows(pool, select).await?.pop();
    Ok(found.map(|(status, playlists, liked)| Sharing {
        status,
        switches: Switches { playlists, liked },
    }))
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
    use sea_orm::{QueryTrait, sea_query::PostgresQueryBuilder};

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
