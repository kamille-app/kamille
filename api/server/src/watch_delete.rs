//! The app removes a title from its shelf by the catalogue title. Only the
//! envelope supplies the version, even when the URL has a query.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, de};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Data,
    key: String,
    hash: String,
}

struct Data {
    expected_version: Option<i32>,
}

// An omitted version is valid. Nulls, positional arrays and repeated fields are not.
impl<'de> Deserialize<'de> for Data {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Data;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a watch deletion object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Data, A::Error> {
                let mut expected_version = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key != "expectedVersion" || expected_version.is_some() {
                        return Err(de::Error::custom(
                            "unknown or repeated watch deletion field",
                        ));
                    }
                    let version = map.next_value::<i32>()?;
                    if version < 1 {
                        return Err(de::Error::custom("invalid watch entry version"));
                    }
                    expected_version = Some(version);
                }
                Ok(Data { expected_version })
            }
        }
        d.deserialize_map(Object)
    }
}

struct Command {
    id: Uuid,
    expected_version: Option<i32>,
    key: Uuid,
    hash: String,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Inspect the raw path, before any percent decoding.
    let id = parse_uuid(uri.path().strip_prefix("/api/v1/watching/titles/")?)?;
    // Serde also accepts positional arrays for the envelope struct.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let key = mobile_key(&key, &hash)?;
    Some(Command {
        id,
        expected_version: data.expected_version,
        key,
        hash,
    })
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private watch deletion failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if cmd.expected_version.is_some() && value == json!({"code":"version_conflict"}) {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    // A fresh deletion must bump the entry version. A replay precedes that check.
    let replayed = value["replayed"].as_bool()?;
    if value != json!({"status":204,"result":null,"replayed":replayed})
        || (cmd.expected_version == Some(i32::MAX) && !replayed)
    {
        return None;
    }
    Some(Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_delete_watch_entry($1,$2,$3,$4,$5,$6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(cmd.expected_version)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // A handoff retains the claim. Only a confirmed commit permits it.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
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
    };
    use tower::ServiceExt;

    const ENTRY: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const TITLE: &str = "C57D9B77-7DF3-402E-8B90-D1FA5DD28EDF";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::delete};

        Router::new()
            .route("/api/v1/watching/titles/{id}", delete(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn path() -> Uri {
        format!("/api/v1/watching/titles/{TITLE}?version=99")
            .parse()
            .unwrap()
    }

    fn envelope(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(data: Value) -> Option<Command> {
        command(&path(), envelope(data).to_string().as_bytes())
    }

    #[test]
    fn uses_raw_path_ids_and_only_the_signed_body_version() {
        for version in [None, Some(1), Some(999_999_999), Some(i32::MAX)] {
            let mut data = json!({});
            if let Some(v) = version {
                data["expectedVersion"] = json!(v);
            }
            let cmd = parse(data).unwrap();
            assert_eq!(cmd.id, parse_uuid(TITLE).unwrap());
            assert_eq!(cmd.expected_version, version);
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            assert_eq!(cmd.hash, "a9".repeat(32));
        }
    }

    #[test]
    fn requires_exact_objects_and_positive_int4_versions() {
        for data in [Value::Null, json!([]), json!([1]), json!(1), json!("")] {
            assert!(parse(data).is_none());
        }
        for bad in [
            Value::Null,
            json!(-1),
            json!(0),
            json!(1.5),
            json!(1.0),
            json!("1"),
            json!(true),
            json!([1]),
            json!({}),
            json!(2147483648_i64),
        ] {
            assert!(parse(json!({"expectedVersion":bad})).is_none());
        }
        for field in [
            "id",
            "titleId",
            "entryId",
            "userId",
            "expected_version",
            "version",
        ] {
            assert!(parse(json!({(field):ENTRY})).is_none());
            let mut body = envelope(json!({}));
            body[field] = json!(ENTRY);
            assert!(command(&path(), body.to_string().as_bytes()).is_none());
        }
    }

    #[test]
    fn rejects_wrong_envelopes_duplicate_fields_and_invalid_credentials() {
        let valid = envelope(json!({}));
        let reject = |body: String| assert!(command(&path(), body.as_bytes()).is_none(), "{body}");
        reject(String::new());
        reject(json!({"data":{}}).to_string());
        reject(
            valid
                .to_string()
                .replace("{}", r#"{"expectedVersion":1,"expected\u0056ersion":2}"#),
        );
        for field in valid.as_object().unwrap().keys() {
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
        for raw in [
            r#"[{}]"#,
            r#"{"data":{},"key":null}"#,
            r#"{"data":{},"hash":null}"#,
        ] {
            assert!(command(&path(), raw.as_bytes()).is_none());
        }
        let valid = envelope(json!({}));
        let reject = |body: String| assert!(command(&path(), body.as_bytes()).is_none());
        reject(json!([{}, KEY, valid["hash"]]).to_string());
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", ENTRY.replace("5412", "9412")),
            ("hash", "A".repeat(64)),
            ("hash", "f".repeat(63)),
            ("hash", "f".repeat(65)),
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
    async fn mobile_requires_an_exact_204_receipt() {
        let mobile = parse(json!({"expectedVersion":1})).unwrap();
        let conflict = json!({"code":"version_conflict"});
        expect_json(
            checked_reply(&mobile, conflict.clone()).unwrap(),
            409,
            conflict,
        )
        .await;
        let deleted = json!({"id":ENTRY.to_lowercase()});
        assert!(checked_reply(&mobile, deleted).is_none());
        for replayed in [false, true] {
            let receipt = json!({"status":204,"result":null,"replayed":replayed});
            expect_json(
                checked_reply(&mobile, receipt.clone()).unwrap(),
                200,
                receipt.clone(),
            )
            .await;
            for field in ["result", "replayed", "status"] {
                let mut missing = receipt.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(checked_reply(&mobile, missing).is_none());
            }
            for (field, bad) in [
                ("status", json!(200)),
                ("status", json!("204")),
                ("status", json!(204.0)),
                ("result", json!({"id":TITLE.to_lowercase()})),
                ("replayed", json!(0)),
                ("extra", Value::Null),
            ] {
                let mut wrong = receipt.clone();
                wrong[field] = bad;
                assert!(checked_reply(&mobile, wrong).is_none());
            }
        }
    }

    #[test]
    fn exhausted_versions_only_allow_handoff_or_replay() {
        let data = json!({"expectedVersion":i32::MAX});
        let mobile = parse(data).unwrap();
        assert_eq!(
            checked_reply(&mobile, json!({"code":"unexecuted"}))
                .unwrap()
                .status(),
            204
        );
        for replayed in [false, true] {
            let receipt = json!({"status":204,"result":null,"replayed":replayed});
            assert_eq!(checked_reply(&mobile, receipt).is_some(), replayed);
        }
    }

    #[tokio::test]
    async fn only_exact_retained_claims_can_hand_off() {
        let cmd = parse(json!({"expectedVersion":1})).unwrap();
        let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        for bad in [
            json!({"code":"unexecuted","extra":null}),
            json!({"code":"version_conflict","extra":null}),
            json!({"code":"not_found"}),
            json!({}),
            Value::Null,
        ] {
            assert!(checked_reply(&cmd, bad).is_none());
        }
        for (sql, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("K0003"), 500, "internal_error"),
            (Some("K0007"), 500, "internal_error"),
            (Some("22003"), 500, "internal_error"),
            (Some("57014"), 500, "internal_error"),
            (None, 500, "internal_error"),
        ] {
            expect_json(failure(sql), status, json!({"code":code})).await;
        }
        expect_json(
            failure(Some("K0002")),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_deletes_with_raw_uuids_reach_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(KEY).unwrap(),
        }));
        let body = envelope(json!({})).to_string();
        let room = 8192 - body.len();
        let target = TITLE;
        for (verb, id, padding, status) in [
            ("POST", target.to_owned(), 0, 405),
            ("PUT", target.to_owned(), 0, 405),
            ("DELETE", target.replace('-', ""), 0, 400),
            ("DELETE", ENTRY.replacen('7', "%37", 1), 0, 400),
            ("DELETE", ENTRY.replace("5412", "9412"), 0, 400),
            ("DELETE", target.to_owned(), room + 1, 413),
            ("DELETE", target.to_owned(), room, 500),
            ("DELETE", target.to_lowercase(), 0, 500),
        ] {
            let req = Request::builder()
                .method(verb)
                .uri(path().to_string().replace(target, &id))
                .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                .unwrap();
            let reply = app.clone().oneshot(req).await.unwrap();
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }

    #[tokio::test]
    async fn no_free_connection_is_busy() {
        // Nothing listens there, so the wait for a connection ends without one.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let verified = Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: Uuid::new_v4(),
        });
        let body = envelope(json!({})).to_string();
        let reply = write(State(pool), verified, path(), body.into()).await;
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
