//! Mobile profile and settings. The public service adds the authenticated
//! email from the session and resolves pictures under the same user.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    account::{AccountStorage, storage_of},
    database::PREPARE,
    fitness_connections::{Connection, stored_strava},
    health_reads::app_origin,
    mobile::{fitness_preferences_of, not_found},
    notice_settings,
    nutrition::{self, js_trim},
    settings::{Fitness, Social, Weather},
    watching,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/me", get(me))
        .route("/api/v1/settings", get(settings))
        .route("/api/v1/connections", get(connections))
}

#[derive(Default, FromRow)]
struct Profile {
    username: Option<String>,
    name: String,
    first_name: Option<String>,
    last_name: Option<String>,
    has_picture: bool,
    tracks_bowel_movements: bool,
    bio: Option<String>,
    location: Option<String>,
    website: Option<String>,
    weight: Option<String>,
    distance: Option<String>,
    elevation: Option<String>,
    temperature: Option<String>,
    time_zone: Option<String>,
}

fn profile(id: &str, row: Profile) -> Value {
    let filled = |text: Option<String>| text.filter(|s| !s.is_empty());
    let (first, last) = (filled(row.first_name), filled(row.last_name));
    let display = match (&first, &last) {
        (Some(first), Some(last)) => js_trim(&format!("{first} {last}")).to_owned(),
        _ => row.name,
    };
    let social = Social {
        profile_visibility: None,
        bio: row.bio,
        location: row.location,
        website: row.website,
    }
    .response()
    .settings;
    let temperature = Weather {
        temperature_unit: row.temperature,
        fitness_distance_unit: row.distance.clone(),
        ..Default::default()
    }
    .response()
    .temperature_unit;
    let units = Fitness {
        fitness_weight_unit: row.weight,
        fitness_distance_unit: row.distance,
        fitness_elevation_unit: row.elevation,
        fitness_rest_seconds: None,
    }
    .response()
    .units;
    let features: &[&str] = if row.tracks_bowel_movements {
        &["bowel_movement_tracking"]
    } else {
        &[]
    };
    json!({
        "id": id, "username": row.username, "displayName": display,
        "firstName": first, "lastName": last,
        "avatarUrl": null, "largeAvatarUrl": null, "picture": null,
        "bio": social.bio, "location": social.location, "website": social.website,
        "units": {
            "weight": units.fitness_weight_unit,
            "distance": units.fitness_distance_unit,
            "elevation": units.fitness_elevation_unit,
            "temperature": if temperature == "f" { "fahrenheit" } else { "celsius" },
        },
        "timeZone": row.time_zone,
        "features": features,
    })
}

pub(crate) async fn me(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let row = load_profile(&pool, &user).await?;
    Ok(match row {
        None => not_found("The account no longer exists."),
        // The private listener cannot sign pictures.
        Some(row) if row.has_picture => StatusCode::NO_CONTENT.into_response(),
        Some(row) => Json(profile(&user.id, row)).into_response(),
    })
}

async fn load_profile(pool: &PgPool, user: &User) -> Result<Option<Profile>, ApiError> {
    sqlx::query_as::<_, Profile>(
        "SELECT u.username, u.name, u.first_name, u.last_name, u.has_picture, u.tracks_bowel_movements,
                s.bio, s.location, s.website, p.fitness_weight_unit AS weight,
                p.fitness_distance_unit AS distance, p.fitness_elevation_unit AS elevation,
                p.preferences ->> 'weatherTemperatureUnit' AS temperature,
                CASE WHEN jsonb_typeof(p.preferences -> 'timezone') = 'string'
                     THEN p.preferences ->> 'timezone' END AS time_zone
           FROM public.kamille_api_account_profile u
           LEFT JOIN public.user_social_settings s ON s.user_id = u.user_id
           LEFT JOIN public.user_preferences p ON p.user_id = u.user_id
          WHERE u.user_id = $1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::mobile)
}

#[cfg(feature = "native-auth")]
pub(crate) async fn direct_me(
    pool: &PgPool,
    user: &User,
    writer: &crate::public::Writer,
) -> Result<Response, ApiError> {
    let Some(row) = load_profile(pool, user).await? else {
        return Ok(not_found("The account no longer exists."));
    };
    let has_picture = row.has_picture;
    let mut result = profile(&user.id, row);
    if has_picture {
        crate::public::app_account::own_picture(pool, writer, &user.id, &mut result).await?;
    }
    Ok(Json(result).into_response())
}

/// Which services this server is set up for, as the gateway says: GitHub,
/// Hardcover and Google Calendar, which the app never lists.
#[derive(Clone, Copy)]
struct Configured {
    github: bool,
    hardcover: bool,
}

fn configured(headers: &HeaderMap) -> Option<Configured> {
    let bits = headers.get("x-kamille-providers")?.as_bytes();
    (bits.len() == 3 && bits.iter().all(|b| matches!(b, b'0' | b'1'))).then(|| Configured {
        github: bits[0] == b'1',
        hardcover: bits[1] == b'1',
    })
}

// Connected ones first, each part by name. None leaves the list to Bun.
fn present(rows: Vec<Connection>, setup: Configured, origin: &str, now: i64) -> Option<Vec<Value>> {
    let mut list = Vec::with_capacity(rows.len());
    for mut row in rows {
        match row.slug.as_str() {
            "github" if !setup.github => continue,
            "hardcover" if !setup.hardcover => row.state = "unavailable".into(),
            "github" | "hardcover" | "hevy" | "spotify" | "strava" | "todoist" | "whoop" => {}
            _ => return None,
        }
        // Names from the registry are ASCII. Another order needs a collation.
        if !row.display_name.is_ascii() {
            return None;
        }
        let linked = !matches!(row.state.as_str(), "not_connected" | "unavailable");
        list.push((
            (!linked, row.display_name.to_ascii_lowercase()),
            row.present(origin, now)?,
        ));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    Some(list.into_iter().map(|(_, item)| item).collect())
}

async fn load_connections(
    pool: &PgPool,
    user: &str,
    setup: Configured,
) -> Result<Option<Vec<Value>>, sqlx::Error> {
    let rows = sqlx::query_as::<_, Connection>(
        "SELECT p.slug, p.display_name,
                CASE WHEN p.enabled THEN coalesce(a.state, 'not_connected') ELSE 'unavailable' END AS state,
                a.last_synced_at, a.running_since, a.last_manual
           FROM public.integration_providers p
           LEFT JOIN public.kamille_api_service_connections a
             ON a.provider_slug = p.slug AND a.user_id = $1
          WHERE p.deleted_at IS NULL AND p.slug <> 'google-calendar'",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await?;
    let now = chrono::Utc::now().timestamp_millis();
    Ok(present(rows, setup, &app_origin(), now))
}

pub(crate) async fn connections(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(setup) = configured(&headers) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let Some(mut items) = load_connections(&pool, &user.id, setup)
        .await
        .map_err(ApiError::mobile)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    for item in &mut items {
        if item["service"] == "strava"
            && !matches!(
                item["state"].as_str(),
                Some("not_connected" | "unavailable")
            )
        {
            item["erasedOnDisconnect"] = stored_strava(&pool, &user.id)
                .await
                .map_err(ApiError::mobile)?;
        }
    }
    Ok(Json(json!({"items":items, "nextCursor":null})).into_response())
}

/// `connections` in Settings has no field for reading a service again.
fn settings_connection(item: Value) -> Value {
    let Value::Object(mut item) = item else {
        return item;
    };
    for key in ["isSyncing", "canSync", "canSyncAt", "erasedOnDisconnect"] {
        item.remove(key);
    }
    Value::Object(item)
}

// Friends are stored as `followers`.
fn audience(stored: &Value) -> &Value {
    static FRIENDS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| json!("friends"));
    if stored == "followers" {
        &FRIENDS
    } else {
        stored
    }
}

fn storage(stored: AccountStorage) -> Value {
    let groups: Vec<_> = stored
        .groups
        .iter()
        .map(|group| {
            // STORAGE_GROUP_LABELS in src/lib/files/storage-size.ts.
            let name = match group.key.as_str() {
                "meal" => "Meal photos",
                "recipe" => "Recipe photos",
                "food" => "Food pictures",
                "progress" => "Progress photos",
                "profile" => "Profile pictures",
                "copied" => "Pictures copied from connected services",
                "variants" => "Smaller copies",
                _ => "Other uploads",
            };
            json!({
                "kind": group.key, "name": name, "files": group.files, "bytes": group.bytes,
                "countsTowardLimit": !matches!(group.key.as_str(), "copied" | "variants"),
            })
        })
        .collect();
    json!({"usedBytes": stored.used_bytes, "limitBytes": stored.limit_bytes, "groups": groups})
}

#[derive(FromRow)]
struct Saved {
    profile_visibility: Option<String>,
    notifications: Option<Value>,
    fluid_goal: Option<Value>,
    place: Option<String>,
    since: Option<NaiveDate>,
    spotify: bool,
    shares_playlists: Option<bool>,
    liked_enabled: Option<bool>,
    github_totals: Option<bool>,
}

pub(crate) fn notifications(stored: Option<Value>) -> Value {
    let stored = stored.unwrap_or_else(|| Value::Object(Map::new()));
    let saved = notice_settings::preferences(&stored);
    let bell = &saved["inApp"];
    // In the app `follows` is an accepted request. By email it is both.
    json!({
        "inApp": {
            "friendAccepted": bell["follows"], "friendRequests": bell["followRequests"],
            "likes": bell["likes"], "comments": bell["comments"],
            "syncFailures": bell["syncFailures"], "reconnectNeeded": bell["reconnectNeeded"],
            "importFinished": bell["importFinished"], "checkInReady": bell["checkInReady"],
        },
        "email": {
            "friends": saved["follows"], "likes": saved["likes"], "comments": saved["comments"],
            "syncFailures": saved["syncFailures"], "checkInReady": saved["checkInReady"],
        },
        "summaryEmails": saved["summaries"],
    })
}

fn privacy(saved: &Saved, watching: &Value, recipes: &Value) -> Value {
    let playlists = saved.shares_playlists.unwrap_or(false);
    json!({
        "profileVisibility":
            if saved.profile_visibility.as_deref() == Some("public") { "public" } else { "friends" },
        "moviesAndTv": {
            "defaultVisibility": audience(&watching["defaultVisibility"]),
            "titleCounts": {
                "private": watching["counts"]["private"],
                "friends": watching["counts"]["followers"],
                "public": watching["counts"]["public"],
            },
        },
        "recipes": {
            "defaultVisibility": audience(&recipes["defaultVisibility"]),
            "recipeCounts": {
                "private": recipes["counts"]["private"],
                "friends": recipes["counts"]["followers"],
            },
        },
        "music": saved.spotify.then(|| json!({
            "sharePlaylistSongs": playlists,
            "shareLikedSongs": saved.liked_enabled.unwrap_or(playlists),
            "likedSongsFollowPlaylists": saved.liked_enabled.is_none(),
        })),
        "github": saved.github_totals.map(|share| json!({"shareTotals": share})),
    })
}

async fn settings(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(setup) = configured(&headers) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let Some(connections) = load_connections(&pool, &user.id, setup)
        .await
        .map_err(ApiError::mobile)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(settings_body(pool, user, connections).await?).into_response())
}

#[cfg(feature = "native-auth")]
pub(crate) async fn direct_privacy(pool: PgPool, user: User) -> Result<Value, ApiError> {
    let mut response = settings_body(pool, user, vec![]).await?;
    Ok(response["privacy"].take())
}

async fn settings_body(
    pool: PgPool,
    user: User,
    connections: Vec<Value>,
) -> Result<Value, ApiError> {
    let saved = sqlx::query_as::<_, Saved>(
        "SELECT s.profile_visibility,
                CASE WHEN jsonb_typeof(p.preferences -> 'notifications') = 'object'
                     THEN (p.preferences -> 'notifications') - 'summaryTrouble' END AS notifications,
                CASE WHEN jsonb_typeof(p.preferences #> '{nutrition,fluidGoalMl}') = 'number'
                      AND p.preferences #> '{nutrition,fluidGoalMl}' BETWEEN '500'::jsonb AND '8000'::jsonb
                     THEN p.preferences #> '{nutrition,fluidGoalMl}' END AS fluid_goal,
                w.name AS place, w.effective_from AS since,
                m.user_id IS NOT NULL AS spotify, m.shares_playlists, m.liked_enabled,
                g.share_totals AS github_totals
           FROM (VALUES ($1::text)) AS owner(user_id)
           LEFT JOIN public.user_social_settings s USING (user_id)
           LEFT JOIN public.user_preferences p USING (user_id)
           LEFT JOIN LATERAL (
             SELECT name, effective_from FROM public.weather_locations
              WHERE user_id = owner.user_id ORDER BY effective_from DESC LIMIT 1
           ) w ON true
           LEFT JOIN public.kamille_api_music_connection m
             ON m.user_id = owner.user_id AND m.status = 'connected'
           LEFT JOIN public.kamille_api_github_sharing g ON g.user_id = owner.user_id",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let watching = watching::sharing_of(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?;
    let recipes = nutrition::sharing_of(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?;
    let fitness = fitness_preferences_of(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?;
    let files = storage_of(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?;
    let place = saved
        .place
        .as_ref()
        .zip(saved.since)
        .map(|(name, since)| json!({"name": name, "since": since}));
    Ok(json!({
        "privacy": privacy(&saved, &watching, &recipes),
        "notifications": notifications(saved.notifications),
        "weather": {"place": place},
        "fitness": fitness,
        "nutrition": {"fluidGoalMl": saved.fluid_goal.unwrap_or_else(|| json!(2500))},
        "connections": connections.into_iter().map(settings_connection).collect::<Vec<_>>(),
        "storage": storage(files),
    }))
}

#[cfg(feature = "native-auth")]
pub(crate) async fn direct_settings(
    pool: PgPool,
    user: User,
    headers: HeaderMap,
    account: &Value,
) -> Result<Json<Value>, ApiError> {
    let connections = direct_connections(&pool, &user.id, headers, None, &[]).await?;
    let mut result = settings_body(pool, user, connections).await?;
    result["account"] = json!({"email":account["email"].as_str().ok_or(ApiError::Mobile)?,"isEmailVerified":account["emailVerified"]==true});
    Ok(Json(result))
}

/// The full connection page also has sync deadlines and Strava deletion counts.
#[cfg(feature = "native-auth")]
pub(crate) async fn direct_connections(
    pool: &PgPool,
    user: &str,
    headers: HeaderMap,
    writer: Option<&PgPool>,
    services: &[&str],
) -> Result<Vec<Value>, ApiError> {
    let setup = configured(&headers).ok_or(ApiError::Mobile)?;
    let entries=sqlx::query_as::<_,(String,String,String,Option<chrono::NaiveDateTime>,Option<String>,Option<chrono::NaiveDateTime>,Option<chrono::NaiveDateTime>)>(
        "SELECT p.slug,p.display_name,
         CASE WHEN NOT p.enabled OR (p.slug='hardcover' AND NOT $3) THEN 'unavailable'
           ELSE coalesce(a.settings_state,'not_connected') END,
         a.last_synced_at,a.settings_problem,a.running_since,a.last_manual
         FROM public.integration_providers p LEFT JOIN public.kamille_api_service_connections a
           ON a.provider_slug=p.slug AND a.user_id=$1
         WHERE p.deleted_at IS NULL AND p.slug IN ('hevy','strava','whoop','spotify','todoist','hardcover','github')
           AND (p.slug<>'github' OR $2)")
        .bind(user).bind(setup.github).bind(setup.hardcover).persistent(*PREPARE)
        .fetch_all(pool).await.map_err(ApiError::mobile)?;
    let origin = app_origin();
    let mut connections = Vec::new();
    for (slug, name, state, synced, reason, running, manual) in entries {
        if !services.is_empty() && !services.contains(&slug.as_str()) {
            continue;
        }
        // A single-service response (for example a Whoop detail) must
        // still carry a connection object even if the service is unavailable.
        let ready = crate::public::integrations::configured(&slug) && state != "unavailable";
        if !ready && services.len() != 1 {
            continue;
        }
        let state = if ready {
            state
        } else {
            "unavailable".to_owned()
        };
        let linked = !matches!(state.as_str(), "not_connected" | "unavailable");
        let error = service_message(&name, &state, reason.as_deref());
        let last = synced.filter(|_| linked).map(|t| {
            t.and_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        });
        let mut item = json!({"service":slug,"name":name,"state":state,"lastSyncedAt":last,
            "error":error,"manageUrl":format!("{origin}/dashboard/integrations#{slug}")});
        if let Some(writer) = writer {
            let now = chrono::Utc::now().naive_utc();
            let allowed = linked && state != "needs_reconnect";
            item["isSyncing"] =
                json!(linked && running.is_some_and(|s| s > now - chrono::Duration::minutes(15)));
            item["canSync"] = json!(allowed);
            item["canSyncAt"] = json!(
                manual
                    .and_then(|t| t.checked_add_signed(chrono::Duration::minutes(1)))
                    .filter(|&t| allowed && t > now)
                    .map(|t| t
                        .and_utc()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            );
            if allowed && slug == "spotify" {
                let status = sqlx::query_scalar::<_, Option<Value>>(
                    "SELECT public.kamille_api_music_cache($1,NULL,'connection',NULL,NULL,0,0)",
                )
                .bind(user)
                .persistent(*PREPARE)
                .fetch_one(writer)
                .await
                .map_err(ApiError::mobile)?;
                if let Some(status) = status {
                    item["canSyncAt"] = status["canSyncAt"].clone();
                }
            }
            item["erasedOnDisconnect"] = if linked && slug == "strava" {
                stored_strava(pool, user).await.map_err(ApiError::mobile)?
            } else {
                Value::Null
            };
        }
        connections.push(((!linked, name.to_lowercase()), item));
    }
    connections.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(connections.into_iter().map(|(_, v)| v).collect())
}

// Never echo provider errors, including unknown or partial sync messages.
pub(crate) fn service_message(name: &str, state: &str, reason: Option<&str>) -> Option<String> {
    let code = match state {
        "needs_reconnect" => "auth",
        "rate_limited" => "limited",
        "sync_failed" => reason.unwrap_or(""),
        _ => return None,
    };
    Some(match code {
        "auth" => format!("{name} needs to be reconnected."),
        "limited" => format!("{name} asked Kamille to slow down. Kamille tries again later."),
        "interrupted" => "The sync was interrupted. Kamille tries again on the next sync.".into(),
        "busy" => "Another sync was already running.".into(),
        "cancelled" => format!("{name} was disconnected during the sync."),
        "offline" => format!("{name} didn't respond. Kamille tries again on the next sync."),
        "configuration" => format!("{name} sync isn't set up on this server."),
        _ => "The sync failed. Kamille tries again on the next sync.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn row(slug: &str, name: &str, state: &str) -> Connection {
        Connection {
            slug: slug.into(),
            display_name: name.into(),
            state: state.into(),
            last_synced_at: None,
            running_since: None,
            last_manual: None,
        }
    }

    #[test]
    fn profile_uses_both_names_or_the_saved_one_and_defaults() {
        let none = profile(
            "id",
            Profile {
                name: "Saved".into(),
                first_name: Some("Only".into()),
                last_name: Some(String::new()),
                bio: Some(String::new()),
                distance: Some("mi".into()),
                temperature: Some("k".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            none,
            json!({
                "id":"id", "username":null, "displayName":"Saved", "firstName":"Only", "lastName":null,
                "avatarUrl":null, "largeAvatarUrl":null, "picture":null,
                "bio":null, "location":null, "website":null,
                "units":{"weight":"kg","distance":"mi","elevation":"m","temperature":"fahrenheit"},
                "timeZone":null, "features":[]
            })
        );
        let both = profile(
            "id",
            Profile {
                name: "Saved".into(),
                first_name: Some(" Ada".into()),
                last_name: Some("Lovelace ".into()),
                tracks_bowel_movements: true,
                ..Default::default()
            },
        );
        assert_eq!(both["displayName"], "Ada Lovelace");
        assert_eq!(both["features"], json!(["bowel_movement_tracking"]));
    }

    #[test]
    fn connections_follow_the_server_setup_and_put_linked_ones_first() {
        let rows = || {
            vec![
                row("whoop", "Whoop", "connected"),
                row("github", "GitHub", "connected"),
                row("hardcover", "Hardcover", "connected"),
                row("hevy", "Hevy", "needs_reconnect"),
                row("todoist", "Todoist", "not_connected"),
            ]
        };
        let names = |setup| {
            present(rows(), setup, "https://app.test", NOW)
                .unwrap()
                .into_iter()
                .map(|item| format!("{} {}", item["service"], item["state"]).replace('"', ""))
                .collect::<Vec<_>>()
        };
        let off = Configured {
            github: false,
            hardcover: false,
        };
        assert_eq!(
            names(off),
            [
                "hevy needs_reconnect",
                "whoop connected",
                "hardcover unavailable",
                "todoist not_connected"
            ]
        );
        let on = Configured {
            github: true,
            hardcover: true,
        };
        assert_eq!(
            names(on),
            [
                "github connected",
                "hardcover connected",
                "hevy needs_reconnect",
                "whoop connected",
                "todoist not_connected"
            ]
        );
        for unclear in [
            row("other", "Other", "not_connected"),
            row("hevy", "Hevy", "needs_bun"),
        ] {
            assert!(present(vec![unclear], on, "", NOW).is_none());
        }
        let mut stale = row("todoist", "Todoist", "connected");
        stale.running_since =
            chrono::DateTime::from_timestamp_millis(NOW - 900_000).map(|t| t.naive_utc());
        assert!(present(vec![stale], on, "", NOW).is_none());
    }

    #[test]
    fn setup_is_three_exact_flags() {
        let read = |value: Option<&str>| {
            let mut headers = HeaderMap::new();
            if let Some(value) = value {
                headers.insert("x-kamille-providers", value.parse().unwrap());
            }
            configured(&headers).map(|c| (c.github, c.hardcover))
        };
        for bad in [None, Some(""), Some("11"), Some("012"), Some("true")] {
            assert_eq!(read(bad), None);
        }
        assert_eq!(read(Some("100")), Some((true, false)));
        assert_eq!(read(Some("010")), Some((false, true)));
    }

    #[test]
    fn settings_leave_out_sync_fields_and_name_every_group() {
        let item = present(
            vec![row("hevy", "Hevy", "connected")],
            Configured {
                github: true,
                hardcover: true,
            },
            "https://app.test",
            NOW,
        )
        .unwrap()
        .remove(0);
        assert_eq!(
            settings_connection(item),
            json!({
                "service":"hevy", "name":"Hevy", "state":"connected", "lastSyncedAt":null,
                "error":null, "manageUrl":"https://app.test/dashboard/integrations#hevy"
            })
        );
        assert_eq!(audience(&json!("followers")), "friends");
        assert_eq!(audience(&json!("private")), "private");
    }
}
