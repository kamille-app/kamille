//! Watch diary edits and soft deletes. Bun sends stored half-star units and
//! presents the log after commit. SQL returns only a log ID or mobile receipt.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use chrono::NaiveDate;
use serde::{Deserialize, de};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/logs", post(create))
        .route("/api/watching/entries/{id}/logs", post(create))
        .route("/api/watching/logs/{id}", patch(write))
        .route("/api/watching/logs/{id}", delete(write))
        .route("/api/v1/watching/diary/{id}", patch(write))
        .route("/api/v1/watching/diary/{id}", delete(write))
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

// Keep explicit clears distinct from omissions. A plain Value would silently
// collapse repeated keys, including a null followed by a replacement.
struct Fields(Map<String, Value>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Fields;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a watch log edit object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = Map::new();
                while let Some((key, value)) = map.next_entry()? {
                    if fields.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate watch log field"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(Object)
    }
}

struct Command {
    action: &'static str,
    id: Uuid,
    patch: Value,
    expected_version: Option<i32>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &Value, limit: usize) -> bool {
    value.as_str().is_some_and(|s| {
        !s.contains('\0') && js_trim(s) == s && (1..=limit).contains(&s.encode_utf16().count())
    })
}

pub(crate) fn valid_field(name: &str, value: &Value) -> bool {
    match name {
        "watchedOn" => {
            value.is_null()
                || value.as_str().is_some_and(|s| {
                    ("1900-01-01"..="2100-12-31").contains(&s)
                        && s.parse::<NaiveDate>()
                            .is_ok_and(|date| date.to_string() == s)
                })
        }
        "rating" => value.is_null() || matches!(value.as_u64(), Some(1..=10)),
        "rewatch" => value.is_boolean(),
        "review" => value.is_null() || normalized(value, 20_000),
        "tags" => value
            .as_array()
            .is_some_and(|tags| tags.len() <= 20 && tags.iter().all(|tag| normalized(tag, 40))),
        _ => false,
    }
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Read the signed path without percent-decoding or rewriting the UUID.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/watching/diary/") {
        Some(id) => (id, true),
        None => (uri.path().strip_prefix("/api/watching/logs/")?, false),
    };
    let id = parse_uuid(target)?;
    // Serde also accepts positional arrays for the envelope structs.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (Fields(mut fields), key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    let expected_version = match fields.remove("expectedVersion") {
        Some(value) => Some(i32::try_from(value.as_u64()?).ok().filter(|v| *v > 0)?),
        None => None,
    };
    let action = match *method {
        Method::PATCH if !fields.is_empty() && fields.iter().all(|(k, v)| valid_field(k, v)) => {
            "update"
        }
        Method::DELETE if fields.is_empty() => "delete",
        _ => return None,
    };
    Some(Command {
        action,
        id,
        patch: Value::Object(fields),
        expected_version,
        key,
        hash,
    })
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private watch log mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    if cmd.key.is_some() {
        let replayed = value["replayed"].as_bool()?;
        let status = match cmd.action {
            "update" => 200,
            "delete" => 204,
            _ => return None,
        };
        if value != json!({"status":status,"result":null,"replayed":replayed}) {
            return None;
        }
    } else if value != json!({"id":cmd.id}) {
        return None;
    }
    Some(Json(value).into_response())
}

fn new_log(uri: &Uri, body: &[u8]) -> Option<(Uuid, Option<Uuid>, Value)> {
    let entry = match uri.path() {
        "/api/watching/logs" => None,
        path => Some(parse_uuid(
            path.strip_prefix("/api/watching/entries/")?
                .strip_suffix("/logs")?,
        )?),
    };
    let Fields(mut fields) = serde_json::from_slice(body).ok()?;
    let title = parse_uuid(fields.remove("titleId")?.as_str()?)?;
    if !fields.contains_key("watchedOn")
        || !fields.contains_key("tags")
        || fields.iter().any(|(name, v)| !match name.as_str() {
            "target" => matches!(v.as_str(), Some("show" | "season")),
            "seasonNumber" => matches!(v.as_u64(), Some(0..=1000)),
            "liked" => v.is_boolean(),
            "expectedVersion" => v
                .as_u64()
                .is_some_and(|n| (1..=i32::MAX as u64).contains(&n)),
            _ => valid_field(name, v),
        })
        || (fields.get("target").and_then(Value::as_str) == Some("season"))
            != fields.contains_key("seasonNumber")
    {
        return None;
    }
    Some((title, entry, Value::Object(fields)))
}

async fn create(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((title, entry, data)) = new_log(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, false);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_log_watch($1,$2,$3,$4,$5)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(title)
            .bind(entry)
            .bind(&data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let response = match result {
        Ok(v)
            if v == json!({"code":"title_gone"})
                || (data.get("expectedVersion").is_some()
                    && v == json!({"code":"version_conflict"})) =>
        {
            (StatusCode::CONFLICT, Json(v)).into_response()
        }
        Ok(v) if entry.is_some() && v == json!({"code":"not_found"}) => {
            (StatusCode::NOT_FOUND, Json(v)).into_response()
        }
        Ok(v)
            if v.as_object().is_some_and(|m| m.len() == 1)
                && v["id"].as_str().and_then(parse_uuid).is_some() =>
        {
            Json(v).into_response()
        }
        Ok(_) => return failure(None, false),
        Err(e) => {
            return failure(
                e.as_database_error().and_then(|e| e.code()).as_deref(),
                false,
            );
        }
    };
    if tx.commit().await.is_err() {
        return failure(None, false);
    }
    response
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_watch_log($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(&cmd.patch)
    .bind(cmd.expected_version)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // Both clients retain the claim on handoff. Only a confirmed commit permits it.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, mobile);
            }
            return failure(code.as_deref(), mobile);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, mobile);
    };
    if tx.commit().await.is_err() {
        return failure(None, mobile);
    }
    reply
}

#[cfg(test)]
mod tests {
    #[test]
    fn manual_log_requires_a_real_date_or_explicit_null_and_corresponding_season() {
        let uri = Uri::from_static("/api/watching/logs");
        let valid = json!({"titleId":Uuid::nil(),"watchedOn":null,"tags":["good"]});
        assert!(new_log(&uri, valid.to_string().as_bytes()).is_some());
        for extra in [
            json!({"target":"season"}),
            json!({"seasonNumber":1}),
            json!({"userId":"other"}),
            json!({"watchedOn":"2026-02-29"}),
            json!({"liked":null}),
        ] {
            let mut bad = valid.clone();
            bad.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(new_log(&uri, bad.to_string().as_bytes()).is_none());
        }
    }

    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn path(mobile: bool) -> Uri {
        let prefix = if mobile {
            "/api/v1/watching/diary"
        } else {
            "/api/watching/logs"
        };
        format!("{prefix}/{ID}?version=99").parse().unwrap()
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, method: Method, data: Value) -> Option<Command> {
        command(
            &method,
            &path(mobile),
            envelope(mobile, data).to_string().as_bytes(),
        )
    }

    #[test]
    fn preserves_partial_changes_clears_and_ordered_duplicate_tags() {
        for mobile in [false, true] {
            for patch in [
                json!({"watchedOn":null}),
                json!({"rating":null}),
                json!({"review":null}),
                json!({"rewatch":false}),
                json!({"tags":[]}),
                json!({"watchedOn":"1900-01-01","rating":1}),
                json!({"watchedOn":"2100-12-31","rating":10}),
                json!({"watchedOn":"2000-02-29","rating":7,"review":"A\nB","rewatch":true,
                       "tags":["z","a","z"]}),
                json!({"tags":vec!["💡".repeat(20);20],"review":"\u{85}film"}),
            ] {
                let cmd = parse(mobile, Method::PATCH, patch.clone()).unwrap();
                assert_eq!(cmd.action, "update");
                assert_eq!(cmd.id.to_string(), ID.to_lowercase());
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
                assert_eq!(cmd.expected_version, None);
                assert_eq!(cmd.patch, patch);
                assert!(parse(mobile, Method::DELETE, patch).is_none());
            }
        }
    }

    #[test]
    fn separates_optional_versions_and_restricts_changes_by_method() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"expectedVersion":1}),
                json!({"expectedVersion":i32::MAX}),
            ] {
                let delete = parse(mobile, Method::DELETE, data.clone()).unwrap();
                assert_eq!(delete.action, "delete");
                assert_eq!(delete.patch, json!({}));
                assert_eq!(
                    delete.expected_version.map(i64::from),
                    data["expectedVersion"].as_i64()
                );
                assert!(parse(mobile, Method::PATCH, data.clone()).is_none());
                let mut edit = data;
                edit["review"] = Value::Null;
                let update = parse(mobile, Method::PATCH, edit.clone()).unwrap();
                assert_eq!(update.expected_version, delete.expected_version);
                assert_eq!(update.patch, json!({"review":null}));
                assert!(parse(mobile, Method::DELETE, edit).is_none());
            }
            for v in [
                Value::Null,
                json!(0),
                json!(-1),
                json!("1"),
                json!(true),
                json!(1.5),
                json!(2147483648_i64),
            ] {
                assert!(parse(mobile, Method::DELETE, json!({"expectedVersion":v})).is_none());
                assert!(
                    parse(
                        mobile,
                        Method::PATCH,
                        json!({"expectedVersion":v,"review":null})
                    )
                    .is_none()
                );
            }
            for field in [
                "id",
                "userId",
                "entryId",
                "target",
                "logTarget",
                "seasonNumber",
                "isRewatch",
                "version",
                "loggedAt",
            ] {
                assert!(
                    parse(mobile, Method::PATCH, json!({"review":null,(field):null})).is_none()
                );
            }
        }
    }

    #[test]
    fn requires_canonical_dates_stored_ratings_and_trimmed_utf16_text() {
        for mobile in [false, true] {
            let reject = |field: &str, value: Value| {
                assert!(
                    parse(mobile, Method::PATCH, json!({(field):value})).is_none(),
                    "{field}"
                );
            };
            for day in [
                "",
                "1899-12-31",
                "2101-01-01",
                "1900-02-29",
                "2100-02-29",
                "2026-04-31",
                "2026-1-01",
                "2026-01-01T00:00:00Z",
            ] {
                reject("watchedOn", json!(day));
            }
            reject("watchedOn", json!(123));
            for rating in [
                json!(0),
                json!(-1),
                json!(11),
                json!("1"),
                json!(1.5),
                json!(true),
            ] {
                reject("rating", rating);
            }
            for bad in [Value::Null, json!(0), json!("false")] {
                reject("rewatch", bad);
            }
            for bad in [
                Value::Null,
                json!("tag"),
                json!([null]),
                json!(vec!["x"; 21]),
                json!(["💡".repeat(20) + "x"]),
            ] {
                reject("tags", bad);
            }
            for bad in [
                json!(""),
                json!(" x"),
                json!("x\u{a0}"),
                json!("\u{feff}x"),
                json!("a\0b"),
                json!(false),
                json!(["a"]),
            ] {
                reject("review", bad.clone());
                reject("tags", json!(["first", bad]));
            }
        }
        // The byte limit normally applies before this domain limit.
        let max = "💡".repeat(10_000);
        assert!(valid_field("review", &json!(max)));
        assert!(!valid_field("review", &json!(max + "x")));
    }

    #[test]
    fn rejects_ambiguous_objects_and_wrong_client_credentials() {
        for raw in [
            r#"{}"#,
            r#"{"data":null}"#,
            r#"{"data":[1,null,null,false,null,[]]}"#,
            r#"[{"rating":1}]"#,
            r#"{"data":{"rating":1},"key":null}"#,
            r#"{"data":{"rating":1},"hash":null}"#,
            r#"{"data":{},"data":{"rating":1}}"#,
            r#"{"data":{"rating":null,"rat\u0069ng":7}}"#,
            r#"{"data":{"expectedVersion":1,"expectedVersion":2,"rating":1}}"#,
            r#"{"data":{"review":"\ud800"}}"#,
            r#"{"data":{"tags":["\udfff"]}}"#,
        ] {
            assert!(
                command(&Method::PATCH, &path(false), raw.as_bytes()).is_none(),
                "{raw}"
            );
        }
        for mobile in [false, true] {
            let mut body = envelope(mobile, json!({"rating":7}));
            assert!(command(&Method::PATCH, &path(!mobile), body.to_string().as_bytes()).is_none());
            body["userId"] = json!("other");
            assert!(command(&Method::PATCH, &path(mobile), body.to_string().as_bytes()).is_none());
        }
        let valid = envelope(true, json!({"rating":7}));
        let reject =
            |body: String| assert!(command(&Method::PATCH, &path(true), body.as_bytes()).is_none());
        reject(json!([valid["data"], KEY, valid["hash"]]).to_string());
        for field in ["data", "key", "hash"] {
            let mut missing = valid.clone();
            missing.as_object_mut().unwrap().remove(field);
            reject(missing.to_string());
            reject(format!(
                r#"{{"{field}":{},{}"#,
                valid[field],
                &valid.to_string()[1..]
            ));
            let mut null = valid.clone();
            null[field] = Value::Null;
            reject(null.to_string());
        }
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", ID.replace("5412", "9412")),
            ("hash", "A".repeat(64)),
            ("hash", "f".repeat(63)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = valid.clone();
            body[field] = json!(bad);
            reject(body.to_string());
        }
    }

    async fn expect_json(reply: Response, status: u16, value: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            value.to_string()
        );
    }

    #[tokio::test]
    async fn requires_the_exact_log_id_or_method_specific_mobile_receipt() {
        for (method, data, status, wrong_status) in [
            (Method::PATCH, json!({"review":null}), 200, 204),
            (Method::DELETE, json!({}), 204, 200),
        ] {
            let web = parse(false, method.clone(), data.clone()).unwrap();
            let mobile = parse(true, method, data).unwrap();
            let log = json!({"id":ID.to_lowercase()});
            expect_json(checked_reply(&web, log.clone()).unwrap(), 200, log.clone()).await;
            assert!(checked_reply(&mobile, log).is_none());
            for bad in [
                json!({"id":ID}),
                json!({"id":KEY.to_lowercase()}),
                json!({"id":ID.to_lowercase(),"extra":null}),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"version_conflict"}),
                json!({}),
                Value::Null,
            ] {
                assert!(checked_reply(&web, bad.clone()).is_none());
                assert!(checked_reply(&mobile, bad).is_none());
            }
            for replayed in [false, true] {
                let receipt = json!({"status":status,"result":null,"replayed":replayed});
                expect_json(
                    checked_reply(&mobile, receipt.clone()).unwrap(),
                    200,
                    receipt.clone(),
                )
                .await;
                assert!(checked_reply(&web, receipt.clone()).is_none());
                for field in ["result", "replayed", "status"] {
                    let mut missing = receipt.clone();
                    missing.as_object_mut().unwrap().remove(field);
                    assert!(checked_reply(&mobile, missing).is_none());
                }
                for (field, bad) in [
                    ("status", json!(wrong_status)),
                    ("status", json!(status.to_string())),
                    ("result", json!({"id":ID.to_lowercase()})),
                    ("replayed", json!(0)),
                    ("extra", Value::Null),
                ] {
                    let mut wrong = receipt.clone();
                    wrong[field] = bad;
                    assert!(checked_reply(&mobile, wrong).is_none());
                }
            }
        }
    }

    #[tokio::test]
    async fn only_retained_claims_can_hand_off() {
        let marker = json!({"code":"unexecuted"});
        for (method, data) in [
            (Method::PATCH, json!({"rating":1})),
            (Method::DELETE, json!({})),
        ] {
            let web = parse(false, method.clone(), data.clone()).unwrap();
            let mobile = parse(true, method, data).unwrap();
            for reply in [
                checked_reply(&web, marker.clone()).unwrap(),
                checked_reply(&mobile, marker.clone()).unwrap(),
            ] {
                assert_eq!(reply.status(), 204);
                assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
                assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            }
        }
        for mobile in [false, true] {
            for (sql, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0003"), 500, "internal_error"),
                (Some("K0007"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(sql, mobile), status, json!({"code":code})).await;
            }
        }
        for state in ["K0007", "K0002"] {
            expect_json(
                failure(Some(state), false),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_patch_and_delete_with_a_raw_uuid_reach_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(KEY).unwrap(),
        }));
        for mobile in [false, true] {
            for (method, data) in [("PATCH", json!({"review":"💡"})), ("DELETE", json!({}))] {
                let body = envelope(mobile, data).to_string();
                let room = 8192 - body.len();
                for (verb, id, padding, status) in [
                    ("POST", ID.to_owned(), 0, 405),
                    (method, ID.replace('-', ""), 0, 400),
                    (method, ID.replacen('7', "%37", 1), 0, 400),
                    (method, ID.to_owned(), room + 1, 413),
                    (method, ID.to_owned(), room, 500),
                    (method, ID.to_lowercase(), 0, 500),
                ] {
                    let req = Request::builder()
                        .method(verb)
                        .uri(path(mobile).to_string().replace(ID, &id))
                        .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                        .unwrap();
                    let reply = app.clone().oneshot(req).await.unwrap();
                    assert_eq!(reply.status(), status);
                    assert!(!reply.headers().contains_key("x-kamille-write"));
                }
            }
        }
    }
}
