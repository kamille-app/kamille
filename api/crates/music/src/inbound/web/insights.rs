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
    if !enabled() {
        return Ok(Json(Value::Null).into_response());
    }
    let Some(cache) = open(writer, &user.id).await? else {
        return Ok(Json(Value::Null).into_response());
    };
    let owner = owned(&pool, &user.id).await.map_err(failure)?;
    if owner["binding"] != cache.binding {
        return Ok(Json(Value::Null).into_response());
    }
    let ranked = rows(&owner["songs"]);
    let assets = cache
        .resources(
            ranked
                .iter()
                .flat_map(|r| {
                    r["id"]
                        .as_str()
                        .into_iter()
                        .chain(rows(&r["playlists"]).iter().filter_map(Value::as_str))
                })
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(failure)?;
    let songs = most_playlists(ranked, &assets);
    let sources = cache
        .fetch("sources", None, None, 0)
        .await
        .map_err(failure)?;
    let others =
        others_playlists(&sources, cache.ttl(), |row| cache.decrypt(row)).map_err(failure)?;
    if !cache.current().await.map_err(failure)? {
        return Ok(Json(Value::Null).into_response());
    }
    Ok(Json(json!({"days":cache.days,
        "mostPlaylists":{"ownPlaylists":owner["ownPlaylists"],"countedPlaylists":owner["countedPlaylists"],"songs":songs},
        "othersPlaylists":others})).into_response())
}
