use super::*;
use crate::public::contract::Repeat;
use crate::public::week::todoist::{
    client::{Error, Token},
    goal_error, read,
};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

// The normal cache lives for one minute. Cap forced refreshes separately,
// so an exhausted allowance still permits reading the cached page.
fn allow(user: &str) -> bool {
    static LIMIT: LazyLock<Mutex<HashMap<String, (Instant, u8)>>> = LazyLock::new(Default::default);
    let Ok(mut map) = LIMIT.lock() else {
        return false;
    };
    map.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(600));
    if map.len() >= 10000 && !map.contains_key(user) {
        return false;
    }
    let (_, count) = map
        .entry(user.to_owned())
        .or_insert_with(|| (Instant::now(), 0));
    if *count >= 10 {
        return false;
    }
    *count += 1;
    true
}
pub(in crate::public) async fn view(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    token: Option<Token>,
    app: bool,
) -> Result<Response, Response> {
    let (_, error) = read(reader, writer, user, token, Duration::from_secs(8))
        .await
        .map_err(IntoResponse::into_response)?;
    snapshot(reader, user, error, app).await
}

async fn snapshot(
    reader: &PgPool,
    user: &str,
    error: Option<Error>,
    app: bool,
) -> Result<Response, Response> {
    let mut response = productivity::snapshot(reader, user)
        .await
        .map_err(IntoResponse::into_response)?;
    if response["connected"] == true && (error.is_some() || response["stats"].is_null()) {
        response["notice"] = json!(if error == Some(Error::Reconnect) {
            "Reconnect Todoist to see your latest karma. Showing what Kamille read last."
        } else {
            "Couldn't reach Todoist just now. Showing what Kamille read last."
        });
    }
    if app {
        let mut mobile = productivity::productivity(&response);
        if response["connected"] == true && error == Some(Error::Reconnect) {
            mobile["availability"] = json!("todoist_reconnect");
        }
        return Ok(Json(mobile).into_response());
    }
    Ok(Json(response).into_response())
}

pub(in crate::public) async fn get(
    pool: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    params: Query<Params>,
    uri: Uri,
) -> Result<Response, Response> {
    let app = uri.path().starts_with("/api/v1/");
    let refresh =
        crate::pagination::param(&params, "refresh") == Some(if app { "true" } else { "1" });
    let owner = user.id.clone();
    let reader = pool.0.clone();
    let response = productivity::read(pool, user, params, uri)
        .await
        .map_err(IntoResponse::into_response)?;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    let db = writer.ok_or_else(unavailable)?;
    let token = if refresh && allow(&owner) {
        match Token::load(&db, &owner, None).await {
            Ok(token) => Some(token),
            Err(e) => return snapshot(&reader, &owner, Some(e), app).await,
        }
    } else {
        None
    };
    view(&reader, &db, &owner, token, app).await
}
pub(super) async fn update(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    account: Uuid,
    args: Value,
) -> Result<Response, Response> {
    let mut token = Token::load(writer, user, None).await.map_err(goal_error)?;
    if token.account != account {
        return Err(goal_error(Error::Reconnect));
    }
    token
        .command(writer, user, "update_goals", args, Uuid::new_v4())
        .await
        .map_err(goal_error)?;
    view(reader, writer, user, Some(token), false)
        .await
        // The same change again sets the same goals.
        .map_err(|r| Contract::Web.repeat(r, Repeat::Safe))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps_forced_refresh_per_user() {
        for _ in 0..10 {
            assert!(allow("karma-a"))
        }
        assert!(!allow("karma-a"));
        assert!(allow("karma-b"));
    }
}
