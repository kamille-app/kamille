use super::*;
use crate::{
    core::insights::{most_playlists, others_playlists},
    outbound::owned::owned,
};

pub(super) async fn get_insights(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
) -> Web {
    if !insights_on() {
        return Ok(Json(Value::Null).into_response());
    }
    let Some(cache) = open(writer, &user.id).await? else {
        return Ok(Json(Value::Null).into_response());
    };
    let owned = owned(&pool, &user.id).await.map_err(failure)?;
    if owned.binding.as_ref() != Some(&cache.binding) {
        return Ok(Json(Value::Null).into_response());
    }
    let assets = cache.resources(owned.ids()).await.map_err(failure)?;
    let sources = cache.sources().await.map_err(failure)?;
    let now = Utc::now().timestamp_millis();
    let songs = most_playlists(&owned.songs, &assets, now);
    let others = others_playlists(&sources, cache.ttl(), now, |sealed| cache.open(sealed))
        .map_err(failure)?;
    if !cache.current().await.map_err(failure)? {
        return Ok(Json(Value::Null).into_response());
    }
    Ok(Json(json!({"days":cache.days,
        "mostPlaylists":{"ownPlaylists":owned.own_playlists,"countedPlaylists":owned.counted_playlists,"songs":songs},
        "othersPlaylists":others})).into_response())
}
