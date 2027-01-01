//! What the server asks of this crate besides its routes and jobs.
use crate::{
    core::{
        connection::{Status, status_body},
        listening::{Listed, dashboard_artist, dashboard_track},
    },
    outbound::{
        cache::{self, Cache},
        reads,
    },
};
use chrono::{DateTime, Duration, Utc};
use kamille_platform::{database::Error, origin::app_origin, settings};
use serde_json::{Value, json};
use sqlx::PgPool;

/// The music of the dashboard, or null without a connection.
pub async fn dashboard_music(reader: &PgPool, writer: &PgPool, user: &str) -> Result<Value, Error> {
    let Some(cache) = Cache::load(writer.clone(), user).await? else {
        return Ok(Value::Null);
    };
    let since = Utc::now() - Duration::days(cache.days.into());
    let recent = reads::plays(reader, user, &cache.binding, since, None, 12).await?;
    let places = cache.lists().await?;
    let top = |kind: &str| {
        places
            .iter()
            .filter(|place| place.kind == kind && place.range == "short_term")
            .take(9)
            .collect::<Vec<_>>()
    };
    let (artists, tracks) = (top("artist"), top("track"));
    let ids = recent.iter().map(|play| play.track.as_str());
    let ids = ids.chain(artists.iter().chain(&tracks).map(|place| place.id.as_str()));
    let assets = cache.load_items(ids, true).await?;
    let now = Utc::now().timestamp_millis();
    let recent = recent.iter().filter_map(|play| {
        let mut row = dashboard_track(&play.song(&assets, cache.ttl(), now)?);
        row["playedAt"] = json!(play.played_at());
        Some(row)
    });
    let recent = recent.take(3).collect::<Vec<_>>();
    let found = |places: Vec<&Listed>, show: fn(_) -> Value| {
        let found = places
            .into_iter()
            .filter_map(|place| place.item(&assets, now));
        found.take(3).map(show).collect::<Vec<_>>()
    };
    let artists = found(artists, |artist| dashboard_artist(&artist.item));
    let tracks = found(tracks, |track| dashboard_track(&track));
    if !cache.current().await? {
        return Ok(Value::Null);
    }
    Ok(json!({"recent":recent,"topArtists":artists,"topTracks":tracks}))
}

/// How the connection is, as the app shows it, also after a sync.
pub async fn music_status(writer: &PgPool, user: &str) -> Result<Value, Error> {
    let days = settings::spotify_retention_days().map_err(|_| Error::Unusable)?;
    let status = cache::connection(writer, user).await?;
    Ok(status_body(status, days, &app_origin()))
}

/// When a sync can be asked for again, or nothing in it for now. Nothing at all without a
/// connection.
pub async fn next_sync(writer: &PgPool, user: &str) -> Result<Option<Option<String>>, Error> {
    let status = cache::connection(writer, user).await?;
    Ok(status.map(Status::next_sync))
}

/// Until when Spotify asked Kamille to wait, if it did. No sync starts before that.
pub async fn asked_to_wait(writer: &PgPool, user: &str) -> Result<Option<DateTime<Utc>>, Error> {
    let status = cache::connection(writer, user).await?;
    let until = status.as_ref().and_then(Status::asked_to_wait);
    until
        .map(|until| until.parse().map_err(|_| Error::Unusable))
        .transpose()
}
