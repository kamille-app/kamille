//! Private POST commands for the browser's OAuth redirect routes. Provider
//! secrets, raw state, callback query strings and cookies stay in the gateway.
use crate::{database::PREPARE, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/connect", post(write))
        .route("/api/integrations/github/callback", post(write))
        .route("/api/integrations/google-calendar/connect", post(write))
        .route("/api/integrations/google-calendar/callback", post(write))
        .route("/api/integrations/hardcover/connect", post(write))
        .route("/api/integrations/hardcover/callback", post(write))
        .route("/api/integrations/spotify/connect", post(write))
        .route("/api/integrations/spotify/callback", post(write))
        .route("/api/integrations/strava/connect", post(write))
        .route("/api/integrations/strava/callback", post(write))
        .route("/api/integrations/todoist/connect", post(write))
        .route("/api/integrations/todoist/callback", post(write))
        .route("/api/integrations/whoop/connect", post(write))
        .route("/api/integrations/whoop/callback", post(write))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    digest: String,
    redirect: Option<crate::oauth_redirect::Redirect>,
    callback: Option<Callback>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Callback {
    code_length: Option<u32>,
    error_length: Option<u32>,
    denied: bool,
}

impl Callback {
    fn decide(&self, provider: &str) -> &'static str {
        let malformed = matches!(self.code_length, Some(0 | 2049..));
        if malformed && provider == "strava" {
            return "invalid-code";
        }
        if self
            .error_length
            .is_some_and(|n| n > 0 || provider == "spotify")
        {
            return if provider == "strava" && self.denied {
                "denied"
            } else {
                "refused"
            };
        }
        if malformed || self.code_length.is_none() {
            return "invalid-code";
        }
        "ok"
    }
}

#[derive(Debug, PartialEq)]
struct Parsed<'a> {
    provider: &'a str,
    start: bool,
    digest: String,
    location: Option<String>,
    callback: Option<Callback>,
}

fn parse<'a>(uri: &'a Uri, bytes: &[u8]) -> Option<Parsed<'a>> {
    if uri.query().is_some() || !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (provider, action) = uri
        .path()
        .strip_prefix("/api/integrations/")?
        .split_once('/')?;
    let start = match action {
        "connect" => true,
        "callback" => false,
        _ => return None,
    };
    let Command {
        digest,
        redirect,
        callback,
    } = serde_json::from_slice(bytes).ok()?;
    if start && callback.is_some() {
        return None;
    }
    let location = match redirect {
        Some(redirect) if start => Some(redirect.build(provider)?),
        Some(_) => return None,
        None => None,
    };
    (digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
    .then_some(Parsed {
        provider,
        start,
        digest,
        location,
        callback,
    })
}

async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some(Parsed {
        provider,
        start,
        digest,
        location,
        callback,
    }) = parse(&uri, &bytes)
    else {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"bad_request"}))).into_response();
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_oauth_state($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(provider)
            .bind(start)
            .bind(digest)
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await;
    match result {
        Ok(value) => {
            let answer = value.get("result").and_then(Value::as_str);
            match (start, answer) {
                (false, Some("ok")) if callback.is_some() => {
                    let result = callback.as_ref().map(|facts| facts.decide(provider));
                    Json(json!({"result":result})).into_response()
                }
                (true, Some("started")) if location.is_some() => {
                    Json(json!({"result":"started","location":location})).into_response()
                }
                (true, Some(s @ ("started" | "collision")))
                | (false, Some(s @ ("ok" | "expired" | "other-account"))) => {
                    Json(json!({"result":s})).into_response()
                }
                _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            (StatusCode::CONFLICT, Json(json!({"code":"replay"}))).into_response()
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_state_digests() {
        let path = "/api/integrations/spotify/callback";
        let uri = path.parse().unwrap();
        let digest = "f".repeat(64);
        let body = json!({"digest":digest}).to_string();
        assert_eq!(
            parse(&uri, body.as_bytes()),
            Some(Parsed {
                provider: "spotify",
                start: false,
                digest: digest.clone(),
                location: None,
                callback: None
            })
        );
        assert!(parse(&format!("{path}?code=x").parse().unwrap(), body.as_bytes()).is_none());
        for bad in [
            json!({"digest":"x".repeat(64)}),
            json!({"digest":digest,"userId":"x"}),
            json!([digest]),
            json!({"digest":"a".repeat(63)}),
        ] {
            assert!(parse(&uri, bad.to_string().as_bytes()).is_none());
        }
    }
}
