//! GitHub App user authorization. The API has already validated browser state.
//! Only the one-time encrypted callback packet may supply a code.
use super::{App, Key, PgPool, Uuid, Value, json};
use kamille_platform::{
    connections::waits_until,
    database::{command, scalar},
    jobs::ends::connect,
};

fn code(key: &Key, claim: &Value) -> Option<String> {
    let raw = key.open(claim["cipher"].as_str()?, claim["nonce"].as_str()?)?;
    let msg: Value = serde_json::from_str(&raw).ok()?;
    if msg["id"] != claim["id"]
        || msg["user"] != claim["user"]
        || msg["provider"] != "github"
        || msg["operation"] != "link"
        || claim["operation"] != "link"
    {
        return None;
    }
    let code = msg["data"]["code"].as_str()?;
    (!code.is_empty() && code.encode_utf16().count() <= 2048 && !code.chars().any(char::is_control))
        .then(|| code.to_owned())
}

pub(super) async fn send(request: reqwest::RequestBuilder) -> Result<Value, ()> {
    let mut response = request.send().await.map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

pub(super) fn seconds(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| *x > 0.0 && *x <= 315_576_000.)
}

impl App {
    async fn exchange(&self, claim: &Value) -> Result<(&'static str, Value), ()> {
        let code = code(&self.key, claim).ok_or(())?;
        let grant = send(
            self.client
                .post(self.token.clone())
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", self.id.as_str()),
                    ("client_secret", self.secret.as_str()),
                    ("redirect_uri", crate::origin::callback("github").as_str()),
                    ("code", code.as_str()),
                ]),
        )
        .await?;
        if grant["error"].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(());
        }
        let access = grant["access_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(())?;
        let viewer=send(self.client.post(self.api.join("graphql").map_err(|_|())?)
            .bearer_auth(access).json(&json!({"query":"query KamilleViewer { viewer { id databaseId login createdAt } }"}))).await?;
        if viewer["errors"].as_array().is_some_and(|v| !v.is_empty()) {
            return Err(());
        }
        let viewer = &viewer["data"]["viewer"];
        let login = viewer["login"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 100)
            .ok_or(())?;
        let external = viewer["databaseId"]
            .as_u64()
            .filter(|v| *v > 0)
            .ok_or(())?
            .to_string();
        viewer["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .ok_or(())?;
        chrono::DateTime::parse_from_rfc3339(viewer["createdAt"].as_str().ok_or(())?)
            .map_err(|_| ())?;
        let (cipher, iv) = self.key.seal(access).ok_or(())?;
        let refresh = grant["refresh_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| self.key.seal(s).ok_or(()))
            .transpose()?;
        // An installations outage should not discard an otherwise usable grant.
        let install = send(
            self.client
                .get(
                    self.api
                        .join("user/installations?per_page=1")
                        .map_err(|_| ())?,
                )
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .bearer_auth(access),
        )
        .await
        .is_ok_and(|v| v["total_count"] == 0);
        let data = json!({"external":external,"login":login,"access":cipher,"iv":iv,
            "refresh":refresh.as_ref().map(|p|&p.0),"nonce":refresh.as_ref().map(|p|&p.1),
            "seconds":seconds(&grant["expires_in"]),"refresh_seconds":seconds(&grant["refresh_token_expires_in"]),
            "type":grant["token_type"].as_str().unwrap_or("bearer")});
        Ok((if install { "install" } else { "ok" }, data))
    }
}

pub(in crate::jobs) async fn drain(db: &PgPool) -> Result<bool, ()> {
    let claim = scalar::<Option<Value>>("SELECT public.kamille_worker_github_claim_link()");
    let Some(claim) = claim.fetch_one(db).await.map_err(|_| ())? else {
        return Ok(false);
    };
    let app = App::configured().ok().flatten();
    complete(db, &claim, app.as_ref()).await?;
    Ok(true)
}

async fn complete(db: &PgPool, claim: &Value, app: Option<&App>) -> Result<(), ()> {
    let ticket: Uuid = serde_json::from_value(claim["id"].clone()).map_err(|_| ())?;
    if claim["operation"] == "unlink" {
        if !claim["account"].is_null() {
            let account = serde_json::from_value(claim["account"].clone()).map_err(|_| ())?;
            App::cleanup(app, db, account, Some(ticket)).await?;
        }
        return Ok(());
    }
    let until = waits_until(claim["cipher"].as_str(), claim["nonce"].as_str());
    let (result, payload) = match app {
        Some(app) => app.exchange(claim).await,
        None => Err(()),
    }
    .unwrap_or_else(|_| ("failed", json!({})));
    connect("GitHub", until, || {
        let save = command("SELECT public.kamille_worker_github_link($1,$2,$3)")
            .bind(ticket)
            .bind(result)
            .bind(&payload)
            .execute(db);
        // It does not say whether the request was still open. Nothing depends on that.
        async { save.await.map(Some) }
    })
    .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binds_callback_to_user_and_operation() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let (cipher,nonce)=key.seal(&json!({"id":"x","user":"u","provider":"github","operation":"link","data":{"code":"fixture"}}).to_string()).unwrap();
        let claim = json!({"id":"x","user":"u","operation":"link","cipher":cipher,"nonce":nonce});
        assert_eq!(code(&key, &claim).as_deref(), Some("fixture"));
        for field in ["id", "user", "operation", "nonce", "cipher"] {
            let mut bad = claim.clone();
            bad[field] = json!("different");
            assert!(code(&key, &bad).is_none());
        }
    }

    #[tokio::test]
    async fn connect_without_installations_and_encrypt_both_tokens() {
        use axum::{
            Form, Json, Router,
            http::HeaderMap,
            routing::{get, post},
        };
        use std::collections::HashMap;

        async fn grant(Form(form): Form<HashMap<String, String>>) -> Json<Value> {
            assert_eq!(form["code"], "one-time");
            assert_eq!(
                form["redirect_uri"],
                format!(
                    "{}/api/integrations/github/callback",
                    crate::origin::public()
                )
            );
            assert_eq!(form["client_id"], "test-id");
            assert_eq!(form["client_secret"], "test-secret");
            Json(json!({"access_token":"local","refresh_token":"next","expires_in":"3600"}))
        }
        async fn viewer(h: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
            assert_eq!(h["authorization"], "Bearer local");
            assert!(body["query"].as_str().unwrap().contains("databaseId"));
            Json(
                json!({"data":{"viewer":{"databaseId":777,"login":"fixture","id":"gh-777","createdAt":"2022-01-01T00:00:00Z"}}}),
            )
        }
        let routes = Router::new()
            .route("/token", post(grant))
            .route("/graphql", post(viewer))
            .route(
                "/user/installations",
                get(|| async { Json(json!({"total_count":0})) }),
            );
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = url::Url::parse(&format!("http://{}/", socket.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(socket, routes).await.unwrap() });
        let app = App {
            secret: "test-secret".into(),
            id: "test-id".into(),
            key: Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap(),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            token: api.join("token").unwrap(),
            api,
        };
        let (cipher,nonce)=app.key.seal(&json!({"id":"t","user":"u","provider":"github","operation":"link","data":{"code":"one-time"}}).to_string()).unwrap();
        let (result, data) = app
            .exchange(
                &json!({"id":"t","user":"u","operation":"link","cipher":cipher,"nonce":nonce}),
            )
            .await
            .unwrap();
        server.abort();
        assert_eq!(result, "install");
        assert_eq!(data["external"], "777");
        assert_eq!(data["seconds"], 3600.0);
        assert_eq!(
            app.key
                .open(
                    data["access"].as_str().unwrap(),
                    data["iv"].as_str().unwrap()
                )
                .as_deref(),
            Some("local")
        );
        assert_eq!(
            app.key
                .open(
                    data["refresh"].as_str().unwrap(),
                    data["nonce"].as_str().unwrap()
                )
                .as_deref(),
            Some("next")
        );
    }
}
