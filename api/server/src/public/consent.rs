//! Check the registered destination twice, including immediately before
//! issuing. Authorization codes are stored only as SHA-256 digests.
use super::{Access, Bucket, Contract, SignIn, Writer, input::Input, oauth::AUTHORIZE_FIELDS};
use crate::{ApiError, User, account_links::app_name, database::PREPARE};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{net::IpAddr, sync::LazyLock};
use url::Url;
use uuid::Uuid;

static COPY: LazyLock<[Value; 2]> =
    LazyLock::new(|| serde_json::from_str(include_str!("consent.json")).unwrap());
fn invalid(s: &'static str) -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, s)
}
fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Sign-in unavailable")
}
/// A request may not include a parameter more than once, whether or not
/// Kamille knows its name (RFC 6749, section 3.1).
pub(super) fn single(
    params: impl IntoIterator<Item = (String, String)>,
) -> Result<Map<String, Value>, &'static str> {
    let mut data = Map::new();
    for (k, v) in params {
        if data.insert(k, Value::String(v)).is_some() {
            return Err(
                "The app asked in a way Kamille doesn't support: each parameter may appear only once.",
            );
        }
    }
    Ok(data)
}
pub(super) fn scopes(value: &str) -> Option<Vec<&'static str>> {
    let mut read = false;
    let mut write = false;
    for s in value.split(' ') {
        match s {
            "" => (),
            "read" => read = true,
            "write" => write = true,
            _ => return None,
        }
    }
    Some(if write || !read {
        vec!["read", "write"]
    } else {
        vec!["read"]
    })
}
fn field<'a>(data: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    data.get(name)?
        .as_str()
        .filter(|s| s.encode_utf16().count() <= 2000 && !s.contains('\0'))
}
struct Request<'a> {
    client: &'a str,
    dest: &'a str,
    user: Option<&'a str>,
    session: Option<&'a str>,
    pool: &'a PgPool,
}
impl Request<'_> {
    async fn lookup(&self, issue: Option<Value>) -> Result<Value, ApiError> {
        let reply: Value =
            sqlx::query_scalar("SELECT public.kamille_api_direct_consent($1,$2,$3,$4,$5)")
                .bind(self.client)
                .bind(self.dest)
                .bind(self.user)
                .bind(self.session)
                .bind(issue)
                .persistent(*PREPARE)
                .fetch_one(self.pool)
                .await
                .map_err(|e| ApiError::database(e, "Failed to check application"))?;
        match reply["error"].as_str() {
            Some("app") => Err(invalid("This app isn't registered with Kamille.")),
            Some("redirect") => Err(invalid(
                "The app sent a redirect address it didn't register.",
            )),
            _ => Ok(reply),
        }
    }
}
// A temporary second URL for this same MCP server. Only configured origins
// may appear in the authorization response, never a caller-supplied host.
fn issuer_for_resource<'a>(
    resource: Option<&str>,
    api: &'a str,
    site: &'a str,
    legacy: bool,
) -> Option<&'a str> {
    let Some(resource) = resource.filter(|s| !s.is_empty()) else {
        return Some(api);
    };
    let uri = resource.strip_suffix('/').unwrap_or(resource);
    if uri == format!("{api}/mcp") {
        Some(api)
    } else if legacy && site.starts_with("https://") && uri == format!("{site}/mcp") {
        Some(site)
    } else {
        None
    }
}

fn redirect(mut url: Url, state: Option<&str>, code: Option<&str>, issuer: &str) -> String {
    let mut extra = if let Some(code) = code {
        vec![("code", code)]
    } else {
        vec![
            ("error", "access_denied"),
            ("error_description", "The user declined."),
        ]
    };
    if let Some(state) = state {
        extra.push(("state", state));
    }
    extra.push(("iss", issuer));
    let existing = url
        .query_pairs()
        .filter(|(k, _)| !extra.iter().any(|(s, _)| s == k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(existing)
        .extend_pairs(extra);
    url.into()
}
pub(super) async fn check(pool: &PgPool, data: Map<String, Value>) -> Result<(), ApiError> {
    respond(pool, data, None, None, true).await.map(|_| ())
}

async fn respond(
    pool: &PgPool,
    data: Map<String, Value>,
    identity: Option<(&str, &str)>,
    display: Option<Value>,
    check_only: bool,
) -> Result<Response, ApiError> {
    let param = |k: &str| field(&data, k);
    let mut req = Request {
        client: param("client_id").unwrap_or(""),
        dest: param("redirect_uri").unwrap_or(""),
        user: identity.map(|v| v.0),
        session: identity.map(|v| v.1),
        pool,
    };
    let result = req.lookup(None).await?;
    req.dest = result["destination"].as_str().ok_or_else(unavailable)?;
    let url = Url::parse(req.dest).map_err(|_| invalid("Invalid redirect address"))?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(invalid("Invalid redirect address"));
    }
    if param("response_type") != Some("code") {
        return Err(invalid(
            "The app asked in a way Kamille doesn't support: response_type must be code.",
        ));
    }
    let challenge=param("code_challenge").filter(|s|s.len()==43 && s.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_".contains(&b))).ok_or_else(||invalid("The app asked in a way Kamille doesn't support: A PKCE code_challenge is required."))?;
    if param("code_challenge_method") != Some("S256") {
        return Err(invalid(
            "The app asked in a way Kamille doesn't support: code_challenge_method must be S256.",
        ));
    }
    let issuer = issuer_for_resource(
        param("resource"),
        kamille_api::origin::api(),
        kamille_api::origin::public(),
        std::env::var("KAMILLE_LEGACY_MCP").as_deref() == Ok("1"),
    ).ok_or_else(|| invalid("The app asked in a way Kamille doesn't support: resource must be this server's MCP URL."))?;
    let requested = scopes(param("scope").unwrap_or("")).ok_or_else(|| {
        invalid(
            "The app asked in a way Kamille doesn't support: Supported scopes are read and write.",
        )
    })?;
    if check_only {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let fresh = result["fresh"] == true;
    if let Some(me) = display {
        let device = url.scheme() != "https";
        let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
        let target = if !device {
            host.to_owned()
        } else if host.is_empty() {
            format!("{}:", url.scheme())
        } else {
            format!("{}://{host}", url.scheme())
        };
        let name = app_name(result["name"].as_str().unwrap_or(""));
        // The request as checked above, under the names POST takes, so that
        // the page approves exactly what it displayed.
        let mut request: Map<String, Value> = AUTHORIZE_FIELDS
            .iter()
            .filter_map(|k| Some(((*k).to_owned(), param(k)?.into())))
            .collect();
        request.insert("redirect_uri".into(), req.dest.into());
        return Ok(Json(json!({
            "client":{"name":format!("“{name}”"),"uri":result["uri"],"redirectHost":target,"returnsToDevice":device},
            "scopes":requested,
            "request":request,
            "signInAgain":(!fresh&&!me.is_null()).then(||json!({"email":me["email"]})),
            "user":fresh.then(||json!({"name":me["name"],"email":me["email"]})),
            "access":fresh.then(||&COPY[usize::from(result["feature"]==true)])
        })).into_response());
    }
    let reauth = || {
        (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"Sign in again to approve.","code":"reauth_required"})),
        )
            .into_response()
    };
    let mut code = None;
    if data.get("approve") == Some(&Value::Bool(true)) {
        if !fresh {
            return Ok(reauth());
        }
        let allowed = match data.get("grantedScope").and_then(Value::as_str) {
            Some(s) => scopes(s).unwrap_or_default(),
            None => requested.clone(),
        };
        let granted = requested
            .into_iter()
            .filter(|v| allowed.contains(v))
            .collect::<Vec<_>>()
            .join(" ");
        if !granted.is_empty() {
            let mut bytes = [0u8; 32];
            OsRng
                .try_fill_bytes(&mut bytes)
                .map_err(|_| unavailable())?;
            let value = format!("kml_oac_{}", URL_SAFE_NO_PAD.encode(bytes));
            let issue = json!({"op":Uuid::new_v4(),"hash":hex::encode(Sha256::digest(value.as_bytes())),"challenge":challenge,"scopes":granted});
            let answer = req.lookup(Some(issue)).await?;
            if answer["error"] == "reauth" {
                return Ok(reauth());
            }
            if answer["issued"] != true {
                return Err(unavailable());
            }
            code = Some(value);
        }
    }
    Ok(
        Json(json!({"redirectTo":redirect(url,param("state"),code.as_deref(),issuer)}))
            .into_response(),
    )
}
pub(super) async fn get(
    State(access): State<Access>,
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Query(params): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(wait) = access.limits.hit_visitor(Bucket::SignedOut(ip), || {
        access.identity.signed_token(&headers)
    }) {
        return Ok(Contract::Web.limited(wait));
    }
    let data = single(params).map_err(invalid)?;
    let session = access
        .identity
        .session_for_request(&headers, false, true)
        .await
        .map_err(|e| crate::public::unchecked(e, unavailable()))?;
    let identity = session
        .as_ref()
        .map(|(s, _, _)| (s.user_id.as_str(), s.session_id.as_str()));
    let me = session
        .as_ref()
        .map(|(_, _, profile)| profile.clone())
        .unwrap_or_default();
    let mut response = respond(
        writer.0.as_ref().ok_or_else(unavailable)?,
        data,
        identity,
        Some(me),
        false,
    )
    .await?;
    if let Some((_, h, _)) = session {
        response.headers_mut().extend(h);
    }
    Ok(response)
}
pub(super) async fn post(
    Extension(writer): Extension<Writer>,
    Extension(sign): Extension<SignIn>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    respond(
        writer.0.as_ref().ok_or_else(unavailable)?,
        input.fields,
        Some((&user.id, sign.id())),
        None,
        false,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_parameter_may_appear_only_once() {
        let parse = |query: &str| {
            single(url::form_urlencoded::parse(query.as_bytes()).into_owned()).map(Value::Object)
        };
        assert_eq!(
            parse("client_id=one&state=a%26b&scope=&other=x"),
            Ok(json!({"client_id":"one","state":"a&b","scope":"","other":"x"}))
        );
        for repeated in [
            "client_id=one&client_id=two",
            "client_id=one&client_id=one",
            "state=&scope=read&state=x",
            "redirect_uri=https%3A%2F%2Fclient.example%2Fcallback&redirect%5Furi=",
            "other=x&other=y",
        ] {
            assert!(parse(repeated).is_err(), "{repeated}");
        }
    }
    #[test]
    fn legacy_mcp_issuer_is_scoped_and_opt_in() {
        let api = "https://api.example.test";
        let web = "https://example.test";
        let old = Some("https://example.test/mcp");
        assert_eq!(issuer_for_resource(old, api, web, false), None);
        assert_eq!(issuer_for_resource(old, api, web, true), Some(web));
        assert_eq!(issuer_for_resource(None, api, web, true), Some(api));
        assert_eq!(
            issuer_for_resource(Some("https://api.example.test/mcp"), api, web, true),
            Some(api)
        );
        for bad in [
            "https://example.test.evil/mcp",
            "https://example.test/mcp?x",
            "https://example.test/other",
            "http://example.test/mcp",
        ] {
            assert_eq!(issuer_for_resource(Some(bad), api, web, true), None);
        }
        for code in [Some("abc"), None] {
            let dest = Url::parse("https://client.example/cb?iss=forged").unwrap();
            let response = Url::parse(&redirect(dest, Some("state"), code, web)).unwrap();
            let issuers: Vec<_> = response
                .query_pairs()
                .filter(|(k, _)| k == "iss")
                .map(|(_, v)| v)
                .collect();
            assert_eq!(issuers, [web]);
        }
    }
}
