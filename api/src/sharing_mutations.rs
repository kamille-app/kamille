//! Sharing defaults and mobile profile visibility. Bun reloads settings
//! after commit, including on a mobile replay. Recipe edits stay separate.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, put},
};
use serde::{Deserialize, de};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes/sharing", put(write))
        .route("/api/watching/sharing", put(write))
        .route("/api/v1/settings/privacy", patch(privacy))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    #[serde(deserialize_with = "data_object")]
    data: Data,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    #[serde(deserialize_with = "data_object")]
    data: Data,
    key: String,
    hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Data {
    domain: String,
    default_visibility: String,
    apply_to_existing: bool,
}

// Struct decoding rejects duplicate fields, but also accepts positional
// arrays. Require a map without first collapsing duplicate keys into Value.
fn data_object<'de, D: de::Deserializer<'de>>(d: D) -> Result<Data, D::Error> {
    struct Object;
    impl<'de> de::Visitor<'de> for Object {
        type Value = Data;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a sharing object")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Data, A::Error> {
            Data::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(Object)
}

struct Command {
    data: Data,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(path: &str, body: &[u8]) -> Option<Command> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let web_domain = match path {
        "/api/recipes/sharing" => Some("recipes"),
        "/api/watching/sharing" => Some("watching"),
        "/api/v1/settings/privacy" => None,
        _ => return None,
    };
    let (data, key, hash) = if let Some(domain) = web_domain {
        let Web { data } = serde_json::from_slice(body).ok()?;
        if data.domain != domain {
            return None;
        }
        (data, None, None)
    } else {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    };
    match (data.domain.as_str(), data.default_visibility.as_str()) {
        ("recipes" | "watching", "private" | "followers") | ("watching", "public") => {
            Some(Command { data, key, hash })
        }
        _ => None,
    }
}

type Failure = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Failure>;

fn failure(state: Option<&str>) -> Failure {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "sharing write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code})))
}

fn response(result: Result<Value, sqlx::Error>, mobile: bool) -> Reply {
    let value =
        result.map_err(|e| failure(e.as_database_error().and_then(|db| db.code()).as_deref()))?;
    let valid = if mobile {
        value["replayed"].as_bool().is_some_and(|replayed| {
            value == json!({"status":200,"result":null,"replayed":replayed})
        })
    } else {
        value == json!({"saved":true})
    };
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

async fn privacy(
    pool: State<PgPool>,
    verified: Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    // Inspect only the discriminator. Both handlers validate the original
    // bytes so duplicate keys and mixed commands fail before either write.
    if serde_json::from_slice::<Value>(&body)
        .is_ok_and(|v| v["data"].get("profileVisibility").is_some())
    {
        return crate::settings_mutations::write(pool, verified, uri, body).await;
    }
    write(pool, verified, uri, body).await.into_response()
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Reply {
    let Command { data, key, hash } =
        command(uri.path(), &body).ok_or_else(|| failure(Some("22023")))?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_sharing($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(data.domain)
    .bind(data.default_visibility)
    .bind(data.apply_to_existing)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result, key.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, middleware};
    use tower::ServiceExt;

    const RECIPES: &str = "/api/recipes/sharing";
    const WATCHING: &str = "/api/watching/sharing";
    const MOBILE: &str = "/api/v1/settings/privacy";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn envelope(path: &str, domain: &str) -> Value {
        let data = json!({"domain":domain,"defaultVisibility":"private","applyToExisting":false});
        if path == MOBILE {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(path: &str, value: &Value) -> Option<Command> {
        command(path, value.to_string().as_bytes())
    }

    #[test]
    fn binds_web_domain_and_limits_public_to_watching_on_both_clients() {
        for path in [RECIPES, WATCHING, MOBILE] {
            for domain in ["recipes", "watching"] {
                for visibility in ["private", "followers", "public"] {
                    for apply in [false, true] {
                        let mut body = envelope(path, domain);
                        body["data"]["defaultVisibility"] = json!(visibility);
                        body["data"]["applyToExisting"] = json!(apply);
                        let cmd = parse(path, &body);
                        if (path == RECIPES && domain != "recipes")
                            || (path == WATCHING && domain != "watching")
                            || (domain == "recipes" && visibility == "public")
                        {
                            assert!(cmd.is_none());
                            continue;
                        }
                        let cmd = cmd.unwrap();
                        assert_eq!(cmd.data.domain, domain);
                        assert_eq!(cmd.data.default_visibility, visibility);
                        assert_eq!(cmd.data.apply_to_existing, apply);
                        assert_eq!(cmd.key, (path == MOBILE).then(|| parse_uuid(KEY).unwrap()));
                        assert_eq!(cmd.hash, (path == MOBILE).then(|| "a9".repeat(32)));
                    }
                }
            }
        }
    }

    #[test]
    fn requires_exact_objects_and_rejects_duplicate_fields_before_normalization() {
        for path in [RECIPES, MOBILE] {
            let body = envelope(path, "recipes");
            let raw = body.to_string();
            let data = body["data"].to_string();
            for invalid in [
                raw.replace(&data, r#"["recipes","private",false]"#),
                raw.replace(&data, &format!(r#"{data},"data":{data}"#)),
                raw.replace(r#""recipes""#, r#""watching","domain":"recipes""#),
                raw.replace("false", r#"true,"applyToExisting":false"#),
                raw.replace(r#""private""#, r#""public","defaultVisibility":"private""#),
            ] {
                assert!(command(path, invalid.as_bytes()).is_none(), "{invalid}");
            }
            for (field, value) in [
                ("userId", json!("other")),
                ("operationId", json!(KEY)),
                ("domain", json!("moviesAndTv")),
                ("domain", json!(1)),
                ("defaultVisibility", json!("friends")),
                ("defaultVisibility", json!(false)),
                ("applyToExisting", json!("false")),
                ("applyToShelf", json!(true)),
            ] {
                let mut invalid = body.clone();
                invalid["data"][field] = value;
                assert!(parse(path, &invalid).is_none());
            }
            for nested in [false, true] {
                let object = if nested { &body["data"] } else { &body };
                for name in object.as_object().unwrap().keys() {
                    for remove in [false, true] {
                        let mut invalid = body.clone();
                        let obj = if nested {
                            &mut invalid["data"]
                        } else {
                            &mut invalid
                        };
                        if remove {
                            obj.as_object_mut().unwrap().remove(name);
                        } else {
                            obj[name] = Value::Null;
                        }
                        assert!(parse(path, &invalid).is_none(), "{invalid}");
                    }
                }
            }
        }
    }

    #[test]
    fn mobile_requires_a_uuid_and_lowercase_hash_and_web_accepts_neither() {
        let mobile = envelope(MOBILE, "recipes");
        let data = &mobile["data"];
        assert!(parse(RECIPES, &json!([data])).is_none());
        assert!(parse(MOBILE, &json!([data, KEY, "a9".repeat(32)])).is_none());
        assert!(parse(RECIPES, &mobile).is_none());
        assert!(parse(RECIPES, &json!({"data":data,"key":null,"hash":null})).is_none());
        for (field, invalid) in [
            ("key", json!("bad")),
            ("key", json!(KEY.replace('-', ""))),
            ("hash", json!("a".repeat(63))),
            ("hash", json!("a".repeat(65))),
            ("hash", json!("A".repeat(64))),
            ("hash", json!("g".repeat(64))),
        ] {
            let mut bad = mobile.clone();
            bad[field] = invalid;
            assert!(parse(MOBILE, &bad).is_none());
        }
        for field in ["key", "hash"] {
            let pair = format!(r#""{field}":{}"#, mobile[field]);
            let bad = mobile.to_string().replace(&pair, &format!("{pair},{pair}"));
            assert!(command(MOBILE, bad.as_bytes()).is_none());
        }
    }

    #[test]
    fn replies_are_exact_and_never_include_saved_settings_or_counts() {
        for (mobile, value) in [
            (false, json!({"saved":true})),
            (true, json!({"status":200,"result":null,"replayed":false})),
            (true, json!({"status":200,"result":null,"replayed":true})),
        ] {
            let reply = response(Ok(value.clone()), mobile).unwrap();
            assert_eq!(reply.0, value);
            assert_eq!(reply.into_response().status(), StatusCode::OK);
            assert!(response(Ok(value.clone()), !mobile).is_err());
            let mut extra = value;
            extra["counts"] = json!({});
            assert!(response(Ok(extra), mobile).is_err());
        }
        for bad in [
            json!({"saved":false}),
            json!({"status":204,"result":null,"replayed":true}),
            json!({"status":200,"result":{},"replayed":false}),
            json!({"status":200,"replayed":false}),
            json!({"status":200,"result":null,"replayed":1}),
            json!({"code":"unexecuted"}),
            Value::Null,
        ] {
            for mobile in [false, true] {
                assert_eq!(
                    response(Ok(bad.clone()), mobile).unwrap_err().0,
                    StatusCode::INTERNAL_SERVER_ERROR
                );
            }
        }
        for (state, status, code) in [
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("22023", 400, "bad_request"),
            ("57014", 500, "internal_error"),
            ("55P03", 500, "internal_error"),
            ("K0004", 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state));
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
    }

    #[tokio::test]
    async fn only_exact_methods_paths_and_envelopes_reach_the_writer() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: Uuid::parse_str("7b99e94a-e9fd-4412-a882-9719e66841ce").unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (method, path, domain) in [
            ("PUT", RECIPES, "recipes"),
            ("PUT", WATCHING, "watching"),
            ("PATCH", MOBILE, "recipes"),
            ("PATCH", MOBILE, "watching"),
        ] {
            let valid = envelope(path, domain);
            let mut extra = valid.clone();
            extra["userId"] = json!("other");
            let other = if path == MOBILE { RECIPES } else { MOBILE };
            let wrong_method = if method == "PATCH" { "PUT" } else { "PATCH" };
            for (verb, body, status) in [
                (method, valid.clone(), 500), // closed pool
                (method, extra, 400),
                (method, envelope(other, domain), 400),
                (wrong_method, valid, 405),
            ] {
                let request = Request::builder()
                    .method(verb)
                    .uri(path)
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status().as_u16(), status);
                assert_eq!(reply.headers()["x-kamille-route"], path);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
        let mut profile = envelope(MOBILE, "recipes");
        profile["data"] = json!({"profileVisibility":"private"});
        let mut mixed = envelope(MOBILE, "watching");
        mixed["data"]["profileVisibility"] = json!("public");
        let raw = profile.to_string();
        for (body, status) in [
            (raw.clone(), 500), // valid profile reaches the closed pool
            (mixed.to_string(), 400),
            (
                raw.replace(r#""private""#, r#""public","profileVisibility":"private""#),
                400,
            ),
            (raw.replace("private", "friends"), 400),
            (format!("{raw}{}", " ".repeat(8192)), 413),
        ] {
            let request = Request::builder()
                .method("PATCH")
                .uri(MOBILE)
                .body(Body::from(body))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status().as_u16(), status);
            assert_eq!(reply.headers()["x-kamille-route"], MOBILE);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
        for path in [
            "/api/recipes/id",
            "/api/v1/nutrition/recipes/id",
            "/api/v1/settings/privacy/",
        ] {
            let request = Request::builder()
                .method("PATCH")
                .uri(path)
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                StatusCode::NOT_FOUND
            );
        }
    }
}
