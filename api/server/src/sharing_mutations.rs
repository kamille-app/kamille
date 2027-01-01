//! The recipe sharing default of the website. The caller reloads the settings
//! after commit. Recipe edits stay separate.
use axum::{Extension, Json, body::Bytes, extract::State, http::StatusCode};
use serde::{Deserialize, de};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    #[serde(deserialize_with = "data_object")]
    data: Data,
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

fn command(body: &[u8]) -> Option<Data> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Web { data } = serde_json::from_slice(body).ok()?;
    match (data.domain.as_str(), data.default_visibility.as_str()) {
        ("recipes", "private" | "followers") => Some(data),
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
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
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

fn response(result: Result<Value, sqlx::Error>) -> Reply {
    let value = result.map_err(|e| failure(state(&e).as_deref()))?;
    if value != json!({"saved":true}) {
        return Err(failure(None));
    }
    Ok(Json(value))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Reply {
    let data = command(&body).ok_or_else(|| failure(Some("22023")))?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_sharing($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(data.domain)
    .bind(data.default_visibility)
    .bind(data.apply_to_existing)
    // The website sends no idempotency key.
    .bind(None::<Uuid>)
    .bind(None::<String>)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use axum::{body::Body, http::Request, middleware};
    use tower::ServiceExt;

    const RECIPES: &str = "/api/recipes/sharing";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::put};

        Router::new()
            .route("/api/recipes/sharing", put(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn envelope(domain: &str) -> Value {
        let data = json!({"domain":domain,"defaultVisibility":"private","applyToExisting":false});
        json!({"data":data})
    }

    fn parse(value: &Value) -> Option<Data> {
        command(value.to_string().as_bytes())
    }

    #[test]
    fn accepts_only_private_or_followers_recipes() {
        for domain in ["recipes", "watching"] {
            for visibility in ["private", "followers", "public"] {
                for apply in [false, true] {
                    let mut body = envelope(domain);
                    body["data"]["defaultVisibility"] = json!(visibility);
                    body["data"]["applyToExisting"] = json!(apply);
                    let cmd = parse(&body);
                    if domain != "recipes" || visibility == "public" {
                        assert!(cmd.is_none());
                        continue;
                    }
                    let cmd = cmd.unwrap();
                    assert_eq!(cmd.domain, domain);
                    assert_eq!(cmd.default_visibility, visibility);
                    assert_eq!(cmd.apply_to_existing, apply);
                }
            }
        }
    }

    #[test]
    fn requires_exact_objects_and_rejects_duplicate_fields_before_normalization() {
        let body = envelope("recipes");
        let raw = body.to_string();
        let data = body["data"].to_string();
        for invalid in [
            raw.replace(&data, r#"["recipes","private",false]"#),
            raw.replace(&data, &format!(r#"{data},"data":{data}"#)),
            raw.replace(r#""recipes""#, r#""watching","domain":"recipes""#),
            raw.replace("false", r#"true,"applyToExisting":false"#),
            raw.replace(r#""private""#, r#""public","defaultVisibility":"private""#),
        ] {
            assert!(command(invalid.as_bytes()).is_none(), "{invalid}");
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
            assert!(parse(&invalid).is_none());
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
                    assert!(parse(&invalid).is_none(), "{invalid}");
                }
            }
        }
    }

    #[test]
    fn web_accepts_neither_a_key_nor_a_hash() {
        let body = envelope("recipes");
        let data = &body["data"];
        assert!(parse(&json!([data])).is_none());
        assert!(parse(&json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})).is_none());
        assert!(parse(&json!({"data":data,"key":null,"hash":null})).is_none());
    }

    #[test]
    fn replies_are_exact_and_never_include_saved_settings_or_counts() {
        let value = json!({"saved":true});
        let reply = response(Ok(value.clone())).unwrap();
        assert_eq!(reply.0, value);
        assert_eq!(reply.into_response().status(), StatusCode::OK);
        let mut extra = value;
        extra["counts"] = json!({});
        assert!(response(Ok(extra)).is_err());
        for bad in [
            json!({"saved":false}),
            json!({"status":200,"result":null,"replayed":false}),
            json!({"status":200,"result":null,"replayed":true}),
            json!({"status":204,"result":null,"replayed":true}),
            json!({"status":200,"result":{},"replayed":false}),
            json!({"status":200,"replayed":false}),
            json!({"status":200,"result":null,"replayed":1}),
            json!({"code":"unexecuted"}),
            Value::Null,
        ] {
            assert_eq!(
                response(Ok(bad.clone())).unwrap_err().0,
                StatusCode::INTERNAL_SERVER_ERROR
            );
        }
        for (state, status, code) in [
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("22023", 400, "bad_request"),
            (BUSY, 503, BUSY),
            ("40P01", 500, "internal_error"),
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
            .layer(middleware::from_fn(crate::tests::matched_route));
        let valid = envelope("recipes");
        let mut extra = valid.clone();
        extra["userId"] = json!("other");
        let mut keyed = valid.clone();
        keyed["key"] = json!(KEY);
        keyed["hash"] = json!("a9".repeat(32));
        for (verb, body, status) in [
            ("PUT", valid.clone(), 500), // closed pool
            ("PUT", extra, 400),
            ("PUT", keyed, 400),
            ("PATCH", valid, 405),
        ] {
            let request = Request::builder()
                .method(verb)
                .uri(RECIPES)
                .body(Body::from(body.to_string()))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status().as_u16(), status);
            assert_eq!(reply.headers()["x-kamille-route"], RECIPES);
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
