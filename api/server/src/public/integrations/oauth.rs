//! The browser state is both host-only and single use. A callback may enqueue
//! one encrypted grant for a worker, never an arbitrary callback URL.
use super::*;
use crate::oauth_redirect::Redirect;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use rand::{Rng, RngCore, distributions::Alphanumeric, rngs::OsRng};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use subtle::ConstantTimeEq;
use url::Url;

fn random() -> [u8; 32] {
    let mut key = [0; 32];
    OsRng.fill_bytes(&mut key);
    key
}
fn pkce(slug: &str) -> bool {
    matches!(slug, "google-calendar" | "hardcover")
}
fn cookie_name(slug: &str, part: &str) -> String {
    format!("{}_oauth_{part}", slug.replace('-', "_"))
}
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == name);
    let first = values.next()?.1;
    (!first.is_empty() && values.next().is_none()).then_some(first)
}
fn redirect(url: &str, slug: &str, state: &str, verifier: &str) -> Response {
    let mut res = (StatusCode::FOUND, [(header::LOCATION, url)]).into_response();
    for (part, value) in [("state", state), ("verifier", verifier)] {
        if part == "verifier" && !pkce(slug) {
            continue;
        }
        let age = if value.is_empty() { 0 } else { 600 };
        let name = cookie_name(slug, part);
        let secure = if kamille_api::origin::public().starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        let text = format!("{name}={value}; HttpOnly; Path=/; Max-Age={age}; SameSite=Lax{secure}");
        res.headers_mut()
            .append(header::SET_COOKIE, text.parse().expect("generated cookie"));
    }
    res
}
fn mac(user: &str, nonce: &str, expiry: &str, secret: &str) -> String {
    let input = json!([user, kamille_api::origin::public(), nonce, expiry]).to_string();
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    B64.encode(hmac::sign(&key, input.as_bytes()))
}
fn valid_spotify(user: &str, state: &str, secret: &str) -> bool {
    let mut fields = state.split('.');
    let (Some(nonce), Some(expiry), Some(signature), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    expiry
        .parse::<i64>()
        .is_ok_and(|v| v > chrono::Utc::now().timestamp_millis())
        && bool::from(
            signature
                .as_bytes()
                .ct_eq(mac(user, nonce, expiry, secret).as_bytes()),
        )
}
async fn bind(
    pool: &PgPool,
    user: &str,
    slug: &str,
    start: bool,
    state: &str,
) -> Result<Value, ApiError> {
    sqlx::query_scalar("SELECT public.kamille_api_oauth_state($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(slug)
        .bind(start)
        .bind(format!("{:x}", Sha256::digest(state)))
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(db)
}
fn provider(uri: &Uri) -> &str {
    uri.path().split('/').nth(3).unwrap_or_default()
}
/// A connection starts with a click in Kamille. A link on another website opens
/// the page with that button instead.
fn linked_from_elsewhere(headers: &HeaderMap) -> bool {
    headers
        .get_all("sec-fetch-site")
        .iter()
        .any(|site| site == "cross-site")
}
/// Strava puts the boxes a person left ticked in the address it returns to.
/// Without this one private activities stay missing, and no later answer from
/// Strava says why.
fn unticked(slug: &str, params: &[(Cow<'_, str>, Cow<'_, str>)]) -> bool {
    let mut scopes = params.iter().filter(|(k, _)| k == "scope").peekable();
    slug == "strava"
        && scopes.peek().is_some()
        && !scopes.any(|(_, v)| v.split([',', ' ']).any(|s| s == "activity:read_all"))
}
pub(super) async fn start(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let slug = provider(&uri);
    if linked_from_elsewhere(&headers) {
        let page = format!("/dashboard/integrations#{slug}");
        return Ok((StatusCode::FOUND, [(header::LOCATION, page)]).into_response());
    }
    visible(&pool, &user.id, slug).await?;
    let (client_id, secret) = settings::credentials(slug).ok_or_else(unavailable)?;
    Key::load().ok_or_else(unavailable)?;
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let verifier = if pkce(slug) {
        B64.encode(random())
    } else {
        String::new()
    };
    let config = Redirect {
        client_id,
        redirect_uri: kamille_api::origin::callback(slug),
        challenge: pkce(slug).then(|| B64.encode(Sha256::digest(verifier.as_bytes()))),
    };
    let mut location =
        Url::parse(&config.build(slug).ok_or_else(unavailable)?).map_err(|_| unavailable())?;
    for _ in 0..3 {
        let nonce = random()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>();
        let state = match slug {
            "whoop" => OsRng
                .sample_iter(&Alphanumeric)
                .take(8)
                .map(char::from)
                .collect(),
            "spotify" => {
                let expiry = (chrono::Utc::now().timestamp_millis() + 600_000).to_string();
                format!(
                    "{nonce}.{expiry}.{}",
                    mac(&user.id, &nonce, &expiry, &secret)
                )
            }
            _ => nonce,
        };
        let result = bind(pool, &user.id, slug, true, &state).await?;
        if result["result"] == "started" {
            location.query_pairs_mut().append_pair("state", &state);
            return Ok(redirect(location.as_str(), slug, &state, &verifier));
        }
    }
    Err(unavailable())
}

pub(super) async fn finish(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let slug = provider(&uri);
    visible(&pool, &user.id, slug).await?;
    let fail = |notice: &str| {
        redirect(
            &format!("/dashboard/integrations?error={notice}"),
            slug,
            "",
            "",
        )
    };
    let params =
        url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes()).collect::<Vec<_>>();
    let value = |name: &str| {
        let mut xs = params.iter().filter(|(k, _)| k == name);
        let v = xs.next()?.1.as_ref();
        xs.next().is_none().then_some(v)
    };
    let Some(state) = value("state").filter(|v| !v.is_empty() && v.len() <= 256) else {
        return Ok(fail(slug));
    };
    if !cookie(&headers, &cookie_name(slug, "state"))
        .is_some_and(|s| bool::from(s.as_bytes().ct_eq(state.as_bytes())))
    {
        return Ok(fail(slug));
    }
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let result = bind(pool, &user.id, slug, false, state).await?;
    if result["result"] == "other-account" {
        return Ok(fail("other-account"));
    }
    if result["result"] != "ok"
        || params.iter().any(|(k, _)| k == "error")
        || (slug == "hardcover" && value("iss") != Some("https://api.hardcover.app"))
    {
        return Ok(fail(slug));
    }
    if unticked(slug, &params) {
        return Ok(fail("strava-scopes"));
    }
    let Some((_, secret)) = settings::credentials(slug) else {
        return Ok(fail(slug));
    };
    if (slug == "spotify" && !valid_spotify(&user.id, state, &secret))
        || (slug == "github" && github_slug().is_none())
    {
        return Ok(fail(slug));
    }
    let verifier = if pkce(slug) {
        let Some(v) = cookie(&headers, &cookie_name(slug, "verifier"))
            .filter(|v| v.len() == 43 && B64.decode(v).is_ok_and(|b| b.len() == 32))
        else {
            return Ok(fail(slug));
        };
        v
    } else {
        ""
    };
    let Some(code) = value("code").filter(|v| {
        !v.is_empty() && v.encode_utf16().count() <= 2048 && !v.chars().any(char::is_control)
    }) else {
        return Ok(fail(slug));
    };
    let Some(service) = ConnectedService::from_slug(slug) else {
        return Ok(fail(slug));
    };
    let out = connections::job(
        pool,
        &user.id,
        service,
        "link",
        Some(json!({"code":code,"verifier":verifier})),
    )
    .await
    .map_err(ApiError::from);
    let Ok(out) = out else { return Ok(fail(slug)) };
    Ok(match out["result"].as_str() {
        Some("ok") => redirect(
            &format!("/dashboard/integrations?connected={slug}"),
            slug,
            "",
            "",
        ),
        Some("install") if slug == "github" => redirect(
            &format!(
                "https://github.com/apps/{}/installations/new",
                github_slug().ok_or_else(unavailable)?
            ),
            slug,
            "",
            "",
        ),
        Some(
            notice @ ("spotify-access"
            | "strava-in-use"
            | "google-calendar-api"
            | "google-calendar-scopes"
            | "google-calendar-refresh"),
        ) => fail(notice),
        _ => fail(slug),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_and_pkce_cookies_match_the_configured_origin() {
        let response = redirect("/dashboard", "google-calendar", "state", "verifier");
        let cookies = response.headers().get_all(header::SET_COOKIE);
        assert_eq!(cookies.iter().count(), 2);
        for value in cookies {
            let cookie = value.to_str().unwrap();
            assert!(cookie.contains("HttpOnly"));
            assert!(cookie.contains("SameSite=Lax"));
            assert!(!cookie.contains("Domain="));
            assert_eq!(
                cookie.contains("; Secure"),
                kamille_api::origin::public().starts_with("https://")
            );
        }
    }

    #[test]
    fn strava_needs_the_box_for_private_activities() {
        let asked = |slug: &str, query: &str| {
            let params = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
            unticked(slug, &params)
        };
        assert!(asked("strava", "code=a&scope=read,activity:read"));
        assert!(asked("strava", "code=a&scope=read"));
        assert!(asked("strava", "code=a&scope="));
        assert!(!asked("strava", "code=a&scope=read,activity:read_all"));
        assert!(!asked("strava", "code=a&scope=read%2Cactivity%3Aread_all"));
        // Nothing was said about the boxes, so nothing is known to be missing.
        assert!(!asked("strava", "code=a"));
        assert!(!asked("whoop", "code=a&scope=offline"));
    }

    #[test]
    fn duplicate_state_is_ambiguous() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, "s=1; other=2".parse().unwrap());
        assert_eq!(cookie(&headers, "s"), Some("1"));
        headers.append(header::COOKIE, "s=1".parse().unwrap());
        assert_eq!(cookie(&headers, "s"), None);
    }
    #[test]
    fn music_state_tied_to_user_and_time() {
        let expires = (chrono::Utc::now().timestamp_millis() + 60_000).to_string();
        let state = format!("test.{expires}.{}", mac("1", "test", &expires, "secret"));
        assert!(valid_spotify("1", &state, "secret"));
        assert!(!valid_spotify("2", &state, "secret"));
        assert!(!valid_spotify(
            "1",
            &format!("test.0.{}", mac("1", "test", "0", "secret")),
            "secret"
        ));
    }
}
