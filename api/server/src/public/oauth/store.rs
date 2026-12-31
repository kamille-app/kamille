use super::*;
use crate::{account_links::app_name, database::PREPARE};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD as B64},
};
use rand::{RngCore, rngs::OsRng};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use url::Url;
use uuid::Uuid;

fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

fn secret<const N: usize>(prefix: &str) -> Result<String, StatusCode> {
    let mut bytes = [0u8; N];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(format!("{prefix}{}", B64.encode(bytes)))
}

fn basic(header: &str) -> Option<(String, String)> {
    let mut fields = header.split_ascii_whitespace();
    if !fields.next()?.eq_ignore_ascii_case("basic") {
        return None;
    }
    let value = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    let raw = STANDARD
        .decode(value)
        .or_else(|_| STANDARD_NO_PAD.decode(value))
        .ok()?;
    let (id, password) = std::str::from_utf8(&raw).ok()?.split_once(':')?;
    let decode = |v: &str| {
        form_urlencoded::parse(format!("x={}", v.replace('&', "%26")).as_bytes())
            .next()
            .map(|(_, s)| s.into_owned())
    };
    Some((decode(id)?, decode(password)?))
}

fn allowed(uri: &str) -> bool {
    let Ok(url) = Url::parse(uri) else {
        return false;
    };
    if uri.contains(['#', '\0']) || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let s = url.scheme();
    if s == "http" {
        let Some(host) = url.host_str() else {
            return false;
        };
        return matches!(host, "localhost" | "127.0.0.1" | "[::1]")
            && uri
                .to_ascii_lowercase()
                .strip_prefix(&format!("http://{host}"))
                .is_some_and(|v| v.is_empty() || v.starts_with([':', '/', '?']));
    }
    !s.starts_with("ms-")
        && !s.ends_with("-ms")
        && !matches!(
            s,
            "javascript"
                | "data"
                | "file"
                | "blob"
                | "about"
                | "vbscript"
                | "ftp"
                | "ws"
                | "wss"
                | "mailto"
                | "tel"
                | "sms"
                | "smsto"
                | "mms"
                | "callto"
                | "facetime"
                | "facetime-audio"
                | "intent"
                | "android-app"
                | "market"
                | "itms"
                | "itms-services"
                | "jar"
                | "view-source"
                | "filesystem"
                | "chrome"
                | "chrome-extension"
                | "moz-extension"
                | "resource"
                | "res"
                | "shell"
                | "search"
                | "smb"
                | "nfs"
                | "afp"
                | "ssh"
                | "sftp"
                | "telnet"
                | "ldap"
                | "gopher"
                | "irc"
                | "news"
                | "nntp"
                | "git"
                | "svn"
                | "rtsp"
        )
}

type Bad = (&'static str, &'static str);
fn metadata(m: &Value) -> Result<Value, Bad> {
    let bad = |why| ("invalid_client_metadata", why);
    let redirect = |why| ("invalid_redirect_uri", why);
    let list = |name: &str| -> Result<Vec<&str>, Bad> {
        let Some(items) = m.get(name) else {
            return Ok(Vec::new());
        };
        items
            .as_array()
            .and_then(|a| a.iter().map(Value::as_str).collect())
            .ok_or_else(|| bad("Expected an array of strings."))
    };
    let destinations = list("redirect_uris")?;
    if !(1..=10).contains(&destinations.len()) {
        return Err(redirect("Register between 1 and 10 redirect_uris."));
    }
    if destinations.iter().any(|uri| !allowed(uri)) {
        return Err(redirect(
            "Redirect URIs must use https, a loopback http address, or an app scheme, with no fragment.",
        ));
    }
    if destinations.iter().map(|s| s.len()).sum::<usize>() > 2000 {
        return Err(redirect(
            "All redirect_uris together can be at most 2,000 bytes.",
        ));
    }
    let method = match &m["token_endpoint_auth_method"] {
        Value::Null => "client_secret_basic",
        Value::String(s)
            if matches!(
                s.as_str(),
                "none" | "client_secret_basic" | "client_secret_post"
            ) =>
        {
            s
        }
        _ => {
            return Err(bad(
                "token_endpoint_auth_method must be none, client_secret_basic, or client_secret_post.",
            ));
        }
    };
    if list("grant_types")?
        .iter()
        .any(|g| !matches!(*g, "authorization_code" | "refresh_token"))
    {
        return Err(bad(
            "Only authorization_code and refresh_token grants are supported.",
        ));
    }
    if list("response_types")?.iter().any(|r| *r != "code") {
        return Err(bad("Only the code response type is supported."));
    }
    let name = app_name(m["client_name"].as_str().unwrap_or_default());
    let mut result = json!({"client_name":name,"redirect_uris":destinations,"token_endpoint_auth_method":method,"grant_types":["authorization_code","refresh_token"],"response_types":["code"]});
    if let Some(uri) = m["client_uri"]
        .as_str()
        .filter(|s| s.encode_utf16().count() <= 500)
        .and_then(|s| Url::parse(s).ok())
        .filter(|url| url.scheme() == "https" && url.as_str().len() <= 500)
    {
        result["client_uri"] = json!(uri.as_str());
    }
    Ok(result)
}

struct Client<'a> {
    pool: &'a PgPool,
    id: String,
    proof: Option<String>,
}
impl Client<'_> {
    async fn call(&self, op: &str, data: Value) -> Result<Value, Response> {
        let answer: Value = sqlx::query_scalar("SELECT public.kamille_api_connector($1,$2,$3,$4)")
            .bind(&self.id)
            .bind(&self.proof)
            .bind(op)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(self.pool)
            .await
            .map_err(|_| internal())?;
        if let Some(message) = answer["client"].as_str() {
            return Err(error(StatusCode::UNAUTHORIZED, "invalid_client", message));
        }
        if let Some(message) = answer["error"].as_str() {
            return Err(error(StatusCode::BAD_REQUEST, "invalid_grant", message));
        }
        if answer["invalidScope"] == true {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                "Can't widen the granted scope.",
            ));
        }
        Ok(answer)
    }
}

fn internal() -> Response {
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}
async fn register(pool: &PgPool, data: &Value) -> Result<Response, Response> {
    let mut response = metadata(&data["metadata"])
        .map_err(|(code, message)| error(StatusCode::BAD_REQUEST, code, message))?;
    let password = (response["token_endpoint_auth_method"] != "none")
        .then(|| secret::<32>("kml_ocs_"))
        .transpose()
        .map_err(|_| internal())?;
    let client = Client {
        pool,
        id: secret::<16>("kml_client_").map_err(|_| internal())?,
        proof: password.as_deref().map(digest),
    };
    response["last"] = data["lastForDay"].clone();
    let answer = client.call("register", response.clone()).await?;
    if answer["limited"] == true {
        return Err(error(
            StatusCode::TOO_MANY_REQUESTS,
            "temporarily_unavailable",
            "Too many apps registered today. Try again later.",
        ));
    }
    response.as_object_mut().unwrap().remove("last");
    response["client_id"] = json!(client.id);
    response["client_id_issued_at"] = answer["issued"].clone();
    if let Some(password) = password {
        response["client_secret"] = json!(password);
        response["client_secret_expires_at"] = json!(0)
    }
    Ok((StatusCode::CREATED, Json(response)).into_response())
}

// Preserve refresh-seal.ts across the switch, including its NUL delimiters.
fn mac(purpose: &str, value: &str, id: &str) -> Vec<u8> {
    [purpose, value, id].join("\0").into_bytes()
}
fn sealed(key: &hmac::Key, token: &str) -> Option<Uuid> {
    let mut parts = token.split('.');
    let random = parts.next()?;
    let id = parts.next()?;
    let seal = parts.next()?;
    if parts.next().is_some() || random.is_empty() {
        return None;
    }
    hmac::verify(
        key,
        &mac("oauth-refresh-token", random, id),
        &B64.decode(seal).ok()?,
    )
    .ok()?;
    Uuid::parse_str(id).ok()
}
fn next(key: &hmac::Key, token: &str, id: &str) -> String {
    let sign = |purpose: &str, s: &str| B64.encode(hmac::sign(key, &mac(purpose, s, id)));
    let random = format!("kml_ort_{}", sign("oauth-refresh-next", token));
    format!("{random}.{id}.{}", sign("oauth-refresh-token", &random))
}

pub(super) async fn execute(
    pool: &PgPool,
    action: &str,
    data: &Value,
) -> Result<Response, Response> {
    if action == "oauth.register" {
        return register(pool, data).await;
    }
    let field = |k: &str| data[k].as_str().filter(|s| !s.is_empty());
    let invalid = |why| error(StatusCode::BAD_REQUEST, "invalid_request", why);
    let (id, password) = field("basic").and_then(basic).unwrap_or_else(|| {
        (
            field("client_id").unwrap_or_default().into(),
            field("client_secret").unwrap_or_default().into(),
        )
    });
    if id.is_empty() || id.contains('\0') || id.len() > 800 {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "Unknown client.",
        ));
    }
    let client = Client {
        pool,
        id,
        proof: (!password.is_empty()).then(|| digest(&password)),
    };
    client.call("authenticate", json!({})).await?;
    if action == "oauth.revoke" {
        static LIMIT: LazyLock<Limits> = LazyLock::new(Limits::default);
        if let Some(seconds) = LIMIT.hit(Bucket::Revocation(client.id.clone())) {
            return Err(limited(seconds, "Too many requests. Try again later."));
        }
        let token = field("token").ok_or_else(|| invalid("token is required."))?;
        client.call("revoke", json!({"hash":digest(token)})).await?;
        return Ok(StatusCode::OK.into_response());
    }
    if field("client_id").is_some_and(|s| s != client.id) {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "client_id mismatch.",
        ));
    }
    let access = secret::<32>("kml_oat_").map_err(|_| internal())?;
    let (refresh, answer) = match field("grant_type") {
        Some("authorization_code") => {
            let (Some(code), Some(verifier)) = (field("code"), field("code_verifier")) else {
                return Err(invalid("code and code_verifier are required."));
            };
            let challenge = ((43..=128).contains(&verifier.len())
                && verifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b)))
            .then(|| B64.encode(Sha256::digest(verifier.as_bytes())));
            let refresh = secret::<32>("kml_ort_").map_err(|_| internal())?;
            let answer=client.call("redeem",json!({"hash":digest(code),"challenge":challenge,"redirect":data["redirect_uri"],"next":digest(&refresh),"access":digest(&access)})).await?;
            (refresh, answer)
        }
        Some("refresh_token") => {
            let token =
                field("refresh_token").ok_or_else(|| invalid("refresh_token is required."))?;
            let key = std::env::var("BETTER_AUTH_SECRET")
                .ok()
                .filter(|s| s.len() >= 32)
                .ok_or_else(internal)?;
            let key = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
            let mut payload = json!({"hash":digest(token),"sealed":sealed(&key,token)});
            let resolved = client.call("resolve", payload.clone()).await?;
            let id = resolved["id"].as_str().ok_or_else(internal)?;
            let refresh = next(&key, token, id);
            if let Some(s) = field("scope") {
                payload["scope"] = json!(consent::scopes(s).unwrap_or_default().join(" "))
            }
            payload["id"] = json!(id);
            payload["next"] = json!(digest(&refresh));
            payload["access"] = json!(digest(&access));
            let answer = client.call("rotate", payload).await?;
            (refresh, answer)
        }
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "grant_type must be authorization_code or refresh_token.",
            ));
        }
    };
    Ok(Json(json!({"access_token":access,"token_type":"Bearer","expires_in":3600,"refresh_token":refresh,"scope":answer["scope"]})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_seal_matches_node_and_rejects_a_changed_grant() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"synthetic-direct-only-test-session-key");
        let id = "c4571c07-fdbf-46a6-8577-7e6a410c1111";
        let token = next(&key, "old-token", id);
        assert_eq!(
            token,
            "kml_ort_H6jsxbQP1hgQKcBGuco6GhSjAomJAnlKpXxhrAIF9zc.c4571c07-fdbf-46a6-8577-7e6a410c1111.Bcev5c7j-EVEn9YbkVD8FyqyTaSZmDkK7QqXOoX1dF0"
        );
        assert_eq!(sealed(&key, &token), Uuid::parse_str(id).ok());
        assert!(sealed(&key, &token.replace("1111.", "2222.")).is_none());
    }
    #[test]
    fn registration_keeps_exact_loopback_and_private_schemes() {
        for uri in [
            "cursor://app",
            "http://localhost:3050",
            "http://[::1]/return",
            "https://example.org/oauth",
        ] {
            assert!(allowed(uri), "{uri}")
        }
        for uri in [
            "javascript:x",
            "file:///tmp",
            "https://example.org/#",
            "http://localhost.example.org",
            "http://127.1",
            "http://2130706433",
            "https://me@example.org",
            "ms-settings:",
            "search-ms://x",
            "http://example.org",
        ] {
            assert!(!allowed(uri), "{uri}")
        }
    }
}
