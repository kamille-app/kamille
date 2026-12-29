//! Bun canonicalizes zones and validates profile text before signing. The
//! sharing router owns mobile privacy and forwards profile visibility here.
use std::sync::LazyLock;

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post, put},
};
use regex::Regex;
use serde::{Deserialize, de};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE, mutations::mobile_key, nutrition::js_trim, write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/settings/timezone", put(write))
        .route("/api/profile/update", post(write))
        .route("/api/settings/social", post(write))
        .route("/api/v1/me", patch(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Fields,
    key: String,
    hash: String,
}

// A map preserves omitted vs null. Reject duplicates before the second
// value can replace the first, even if the first was an explicit clear.
struct Fields(Map<String, Value>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Fields;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a settings object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = Map::new();
                while let Some((name, value)) = map.next_entry::<String, Option<String>>()? {
                    if fields.insert(name, Value::from(value)).is_some() {
                        return Err(de::Error::custom("duplicate setting"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(Object)
    }
}

struct Command {
    kind: &'static str,
    data: Value,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn valid_field(kind: &str, name: &str, value: &Value) -> bool {
    static ZONE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(UTC|[A-Za-z][A-Za-z0-9_+-]*(/[A-Za-z0-9_+-]+)+)$").unwrap()
    });
    match (kind, name) {
        ("profile", "username") => {
            value.is_null()
                || value.as_str().is_some_and(|s| {
                    (3..=30).contains(&s.len())
                        && s.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                        })
                })
        }
        ("profile", "firstName" | "lastName") => {
            (name == "lastName" && value.is_null())
                || value.as_str().is_some_and(|s| {
                    !s.contains('\0')
                        && (1..=100).contains(&s.encode_utf16().count())
                        && js_trim(s) == s
                })
        }
        ("timezone" | "me", "timeZone") => value
            .as_str()
            .is_some_and(|s| s.len() <= 64 && ZONE.is_match(s)),
        ("social" | "privacy", "profileVisibility") => {
            matches!(value.as_str(), Some("public" | "private"))
        }
        ("social" | "me", "website") => value.is_null(),
        ("social" | "me", "bio" | "location") => {
            let max = if name == "bio" { 500 } else { 100 };
            value.is_null()
                || value.as_str().is_some_and(|s| {
                    !s.contains('\0')
                        && (1..=max).contains(&s.encode_utf16().count())
                        && (kind == "social" || js_trim(s) == s)
                })
        }
        _ => false,
    }
}

fn command(path: &str, body: &[u8]) -> Option<Command> {
    // Serde also accepts positional arrays for envelope structs.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (kind, mobile) = match path {
        "/api/settings/timezone" => ("timezone", false),
        "/api/profile/update" => ("profile", false),
        "/api/settings/social" => ("social", false),
        "/api/v1/me" => ("me", true),
        "/api/v1/settings/privacy" => ("privacy", true),
        _ => return None,
    };
    let (Fields(fields), key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        (data, Some(mobile_key(&key, &hash)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    // Profile name changes are paired. /me accepts a subset. All four distinct social fields are required.
    if fields.is_empty()
        || (kind == "profile"
            && fields.contains_key("firstName") != fields.contains_key("lastName"))
        || (kind == "social" && fields.len() != 4)
        || !fields.iter().all(|(k, v)| valid_field(kind, k, v))
    {
        return None;
    }
    Some(Command {
        kind,
        data: Value::Object(fields),
        key,
        hash,
    })
}

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "settings write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // Only a zone that Postgres does not recognize permits a local fallback.
    if cmd.data.get("timeZone").is_some() && value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let expected = match cmd.kind {
        "timezone" => {
            json!({"timeZone":cmd.data["timeZone"],"changed":value["changed"].as_bool()?})
        }
        "profile" if value == json!({"code":"taken"}) => {
            return Some((StatusCode::CONFLICT, Json(value)).into_response());
        }
        "profile" | "social" => json!({"success":true}),
        "me" | "privacy" => {
            json!({"status":200,"result":null,"replayed":value["replayed"].as_bool()?})
        }
        _ => return None,
    };
    (value == expected).then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(uri.path(), &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = if cmd.kind == "profile" {
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_profile_names($1,$2,$3)")
            .bind(&verified.user_id)
            .bind(verified.operation_id)
            .bind(&cmd.data)
    } else {
        sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_settings($1, $2, $3, $4, $5, $6)",
        )
        .bind(verified.user_id)
        .bind(verified.operation_id)
        .bind(cmd.kind)
        .bind(&cmd.data)
        .bind(cmd.key)
        .bind(cmd.hash.as_deref())
    }
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // Validate before commit. Even a handoff must commit its operation claim.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        middleware,
    };
    use tower::ServiceExt;

    const TIMEZONE: &str = "/api/settings/timezone";
    const SOCIAL: &str = "/api/settings/social";
    const ME: &str = "/api/v1/me";
    const PRIVACY: &str = "/api/v1/settings/privacy";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";

    fn envelope(path: &str, data: Value) -> Value {
        if matches!(path, ME | PRIVACY) {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(path: &str, data: Value) -> Option<Command> {
        command(path, envelope(path, data).to_string().as_bytes())
    }

    #[test]
    fn profile_names_require_both_fields_and_exclude_auth_data() {
        let path = "/api/profile/update";
        assert!(
            parse(
                path,
                json!({"firstName":"Ren","lastName":null,"username":"ren_1"})
            )
            .is_some()
        );
        assert!(parse(path, json!({"username":null})).is_some());
        for data in [
            json!({"username":"Ren"}),
            json!({"username":"bad name"}),
            json!({"firstName":"Only"}),
            json!({"firstName":null,"lastName":"Test"}),
            json!({"firstName":"😀".repeat(51),"lastName":null}),
            json!({"accountType":"admin"}),
            json!({"email":"x@y.test"}),
        ] {
            assert!(parse(path, data).is_none());
        }
    }

    fn social() -> Value {
        json!({"profileVisibility":"private","bio":"  hi \n","location":" ","website":null})
    }

    #[test]
    fn web_replaces_all_texts_verbatim_and_mobile_preserves_omissions_and_clears() {
        let data = social();
        let web = parse(SOCIAL, data.clone()).unwrap();
        assert_eq!(web.kind, "social");
        assert_eq!(web.data, data);
        assert_eq!((web.key, web.hash), (None, None));
        for field in ["profileVisibility", "bio", "location", "website"] {
            let mut missing = data.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(parse(SOCIAL, missing).is_none());
        }
        let cleared =
            json!({"profileVisibility":"public","bio":null,"location":null,"website":null});
        assert_eq!(parse(SOCIAL, cleared.clone()).unwrap().data, cleared);
        for patch in [
            json!({"bio":null}),
            json!({"location":"Oslo"}),
            json!({"website":null}),
            json!({"timeZone":"UTC"}),
            json!({"timeZone":"America/New_York","bio":"Hi","location":null,"website":null}),
        ] {
            let cmd = parse(ME, patch.clone()).unwrap();
            assert_eq!(cmd.kind, "me");
            assert_eq!(cmd.data, patch);
            assert_eq!(cmd.key, Some(Uuid::parse_str(KEY).unwrap()));
            assert_eq!(cmd.hash, Some("a9".repeat(32)));
        }
        for visibility in ["public", "private"] {
            let data = json!({"profileVisibility":visibility});
            let cmd = parse(PRIVACY, data.clone()).unwrap();
            assert_eq!(cmd.kind, "privacy");
            assert_eq!(cmd.data, data);
            assert!(parse(ME, data).is_none());
        }
    }

    #[test]
    fn checks_zone_shape_without_rewriting_spelling() {
        for path in [TIMEZONE, ME] {
            for zone in [
                "UTC",
                "Europe/Oslo",
                "Etc/GMT+4",
                "America/Argentina/Buenos_Aires",
                &format!("A/{}", "b".repeat(62)),
            ] {
                let data = json!({"timeZone":zone});
                assert_eq!(parse(path, data.clone()).unwrap().data, data);
            }
            for zone in [
                "",
                "GMT",
                "utc",
                "1/A",
                "/A",
                "A/",
                "A//B",
                "A/..",
                "É/Paris",
                "Europe/Oslo\n",
                &format!("A/{}", "b".repeat(63)),
            ] {
                assert!(parse(path, json!({"timeZone":zone})).is_none(), "{zone}");
            }
            assert!(parse(path, json!({"timeZone":null})).is_none());
        }
    }

    #[test]
    fn rejects_untrimmed_mobile_text_and_enforces_utf16_limits_on_both_clients() {
        for path in [ME, SOCIAL] {
            for (field, max) in [("bio", 500), ("location", 100)] {
                let mut data = if path == ME { json!({}) } else { social() };
                let limit = "🦀".repeat(max / 2);
                data[field] = json!(limit);
                assert!(parse(path, data.clone()).is_some());
                for value in [
                    json!(""),
                    json!("\0"),
                    json!(format!("{limit}a")),
                    json!(true),
                    json!([]),
                ] {
                    data[field] = value;
                    assert!(parse(path, data.clone()).is_none());
                }
            }
        }
        for value in [" x", "x\n", "\u{feff}x", " "] {
            assert!(parse(ME, json!({"bio":value})).is_none());
        }
        assert!(parse(ME, json!({"bio":"\u{85}"})).is_some());
    }

    #[test]
    fn rejects_mixed_or_unsupported_edits_in_full() {
        for path in [ME, SOCIAL, PRIVACY, TIMEZONE] {
            assert!(parse(path, json!({})).is_none());
            let mut data = match path {
                SOCIAL => social(),
                PRIVACY => json!({"profileVisibility":"public"}),
                _ => json!({"timeZone":"UTC"}),
            };
            for field in [
                "provider",
                "username",
                "firstName",
                "lastName",
                "units",
                "domain",
                "website",
            ] {
                data[field] = json!("https://example.com");
                assert!(parse(path, data.clone()).is_none());
                data.as_object_mut().unwrap().remove(field);
            }
        }
        for value in [
            json!(null),
            json!("friends"),
            json!("followers"),
            json!(false),
        ] {
            let mut data = social();
            data["profileVisibility"] = value.clone();
            assert!(parse(SOCIAL, data).is_none());
            assert!(parse(PRIVACY, json!({"profileVisibility":value})).is_none());
        }
        assert!(parse(PRIVACY, json!({"profileVisibility":"private","bio":null})).is_none());
        assert!(parse(TIMEZONE, json!({"timeZone":"UTC","bio":null})).is_none());
    }

    #[test]
    fn rejects_positional_duplicate_and_wrong_client_envelopes() {
        let raw = envelope(ME, json!({"bio":null})).to_string();
        for bad in [
            raw.replace(r#""bio":null"#, r#""bio":null,"b\u0069o":"x""#),
            raw.replace(r#""bio":null"#, r#""bio":"\ud800""#),
            raw.replace(r#""data":"#, r#""data":{},"data":"#),
            raw.replace(r#""key":"#, r#""key":null,"key":"#),
            raw.replace(r#""hash":"#, r#""hash":"","hash":"#),
            raw.replace(r#"{"bio":null}"#, "[null]"),
            raw.replace(KEY, &KEY.replace('-', "")),
            raw.replace(&"a9".repeat(32), &"A9".repeat(32)),
            raw.replace(&"a9".repeat(32), &"a".repeat(63)),
        ] {
            assert!(command(ME, bad.as_bytes()).is_none(), "{bad}");
        }
        for invalid in [
            json!([{"timeZone":"UTC"}]),
            json!([{"timeZone":"UTC"},KEY,"a9".repeat(32)]),
            json!({"data":{"timeZone":"UTC"},"key":null,"hash":null}),
            json!({"data":{"timeZone":"UTC"},"userId":"other"}),
        ] {
            for path in [TIMEZONE, ME] {
                assert!(command(path, invalid.to_string().as_bytes()).is_none());
            }
        }
        let data = json!({"timeZone":"UTC"});
        assert!(command(ME, envelope(TIMEZONE, data.clone()).to_string().as_bytes()).is_none());
        assert!(command(TIMEZONE, envelope(ME, data).to_string().as_bytes()).is_none());
        assert!(command(SOCIAL, br#"{"data":{"profileVisibility":"private","bio":null,"bio":null,"location":null,"website":null}}"#).is_none());
    }

    async fn body(reply: Response) -> Value {
        let bytes = to_bytes(reply.into_body(), 8192).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn accepts_exact_success_and_replay_replies_only() {
        let timezone = parse(TIMEZONE, json!({"timeZone":"UTC"})).unwrap();
        let social = parse(SOCIAL, social()).unwrap();
        let me = parse(ME, json!({"bio":null})).unwrap();
        let privacy = parse(PRIVACY, json!({"profileVisibility":"private"})).unwrap();
        for cmd in [&timezone, &social, &me, &privacy] {
            for flag in [false, true] {
                let mut valid = match cmd.kind {
                    "timezone" => json!({"timeZone":"UTC","changed":flag}),
                    "social" => json!({"success":true}),
                    _ => json!({"status":200,"result":null,"replayed":flag}),
                };
                let reply = checked_reply(cmd, valid.clone()).unwrap();
                assert_eq!(reply.status(), StatusCode::OK);
                assert!(!reply.headers().contains_key("x-kamille-write"));
                assert_eq!(body(reply).await, valid);
                valid["extra"] = Value::Null;
                assert!(checked_reply(cmd, valid).is_none());
            }
            for invalid in [
                json!({"timeZone":"Europe/Oslo","changed":true}),
                json!({"timeZone":"UTC","changed":1}),
                json!({"success":false}),
                json!({"status":200,"replayed":false}),
                json!({"status":200,"result":{},"replayed":false}),
                json!({"status":200,"result":null,"replayed":1}),
                json!({"status":204,"result":null,"replayed":true}),
                json!({"code":"unexecuted","extra":null}),
                Value::Null,
            ] {
                assert!(checked_reply(cmd, invalid).is_none());
            }
        }
        let combined = parse(ME, json!({"timeZone":"Europe/Oslo","bio":null})).unwrap();
        for cmd in [&timezone, &combined] {
            let reply = checked_reply(cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), StatusCode::NO_CONTENT);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 1).await.unwrap().is_empty());
        }
        for cmd in [&social, &me, &privacy] {
            assert!(checked_reply(cmd, json!({"code":"unexecuted"})).is_none());
        }
        for (state, status, code) in [
            ("22023", 400, "bad_request"),
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("K0007", 500, "internal_error"),
            ("57014", 500, "internal_error"),
        ] {
            let reply = failure(Some(state));
            assert_eq!(reply.status().as_u16(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(body(reply).await, json!({"code":code}));
        }
    }

    #[tokio::test]
    async fn mounts_alongside_sharing_and_never_marks_a_failed_dispatch() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .merge(crate::sharing_mutations::routes())
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: Uuid::parse_str("7b99e94a-e9fd-4412-a882-9719e66841ce").unwrap(),
            }))
            .layer(middleware::from_fn(crate::observe));
        for (method, path, data) in [
            ("PUT", TIMEZONE, json!({"timeZone":"UTC"})),
            ("POST", SOCIAL, social()),
            ("PATCH", ME, json!({"bio":null})),
            ("PATCH", PRIVACY, json!({"profileVisibility":"public"})),
        ] {
            let raw = envelope(path, data).to_string();
            let bounded = format!("{raw}{}", " ".repeat(8192 - raw.len()));
            for (verb, payload, status) in [
                (method, bounded.clone(), 500), // closed pool
                (method, format!("{bounded} "), 413),
                (method, "{}".to_string(), 400),
                ("DELETE", raw, 405),
            ] {
                let request = Request::builder()
                    .method(verb)
                    .uri(path)
                    .body(Body::from(payload))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status().as_u16(), status, "{verb} {path}");
                assert_eq!(reply.headers()["x-kamille-route"], path);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
