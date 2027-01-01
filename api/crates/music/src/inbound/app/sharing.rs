//! The app's switches for what the feed shows. They need nothing of Spotify's.
use super::*;
use crate::{
    core::sharing::sharing_body,
    outbound::feed::{Change, change_feed},
};
use kamille_platform::input::invalid;

/// A sync problem does not invalidate a connected account's preferences.
pub(super) async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let sharing = reads::sharing(&pool, &user.id).await.map_err(failure)?;
    Ok(match sharing {
        Some(sharing) if sharing.status == "connected" => {
            Json(sharing_body(sharing.switches)).into_response()
        }
        Some(sharing) if sharing.status == "error" => reconnect(),
        None => not_connected(),
        _ => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(super) async fn change(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(pool), Some(receipt)) = (writer, input.receipt) else {
        return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let mut values = [None, None];
    let mut issues = vec![];
    for (slot, key) in values
        .iter_mut()
        .zip(["sharesPlaylists", "sharesLikedSongs"])
    {
        if let Some(value) = input.fields.get(key) {
            *slot = value.as_bool();
            if slot.is_none() {
                issues.push(json!({"path":key,"message":"must be boolean"}));
            }
        }
    }
    if !issues.is_empty() {
        return kamille_platform::reply::invalid(issues);
    }
    let [playlists, liked] = values;
    if playlists.is_none() && liked.is_none() {
        return invalid(true, "", "Send sharesPlaylists or sharesLikedSongs");
    }
    let replayed = match change_feed(&pool, &user.id, playlists, liked, Some(receipt)).await {
        Ok(Change::Saved) => false,
        Ok(Change::Replayed) => true,
        Ok(Change::NotConnected) => {
            let current = read(state, user).await.into_response();
            // Nothing was saved. If the reason cannot be read, do not make one up.
            let unknown = current.status().is_server_error();
            if unknown || current.status() == StatusCode::CONFLICT {
                return current;
            }
            return not_connected();
        }
        Ok(Change::KeyReused) => {
            return problem(
                StatusCode::CONFLICT,
                "idempotency_key_reused",
                "This Idempotency-Key belongs to another request.",
            );
        }
        Err(error) => return failure(error).into_response(),
    };
    let mut reply = read(state, user).await.into_response();
    if replayed && reply.status().is_success() {
        reply.headers_mut().insert(
            "idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    reply
}
