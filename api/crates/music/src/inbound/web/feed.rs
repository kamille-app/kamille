use super::*;
use crate::{
    core::sharing::feed_body,
    outbound::feed::{Change, change_feed},
};
use kamille_platform::{input::Input, reply::web_json};

/// Only whether the account is connected counts. A problem in the background
/// does not turn off a connected person's switches.
pub(super) async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let settings = reads::sharing(&pool, &user.id).await.map_err(failure)?;
    Ok(web_json(feed_body(settings.and_then(
        |(status, playlists, liked)| (status == "connected").then_some((playlists, liked)),
    ))))
}

pub(super) async fn change(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Web {
    let writer = writer.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Service temporarily unavailable",
    ))?;
    let invalid = || ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data");
    let switch = |name: &str| match input.fields.get(name) {
        Some(value) => value.as_bool().map(Some).ok_or_else(invalid),
        None => Ok(None),
    };
    let (playlists, liked) = (switch("enabled")?, switch("likedSongsEnabled")?);
    if playlists.is_none() && liked.is_none() {
        return Err(invalid());
    }
    match change_feed(writer, &user.id, playlists, liked, None).await {
        Ok(Change::NotConnected) => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Spotify is not connected.",
        )),
        Ok(_) => read(State(pool), Extension(user)).await,
        Err(Error::Database(error)) => Err(ApiError::database(
            error,
            "Failed to update Spotify sharing",
        )),
        Err(error) => Err(failure(error)),
    }
}
