//! Season ratings use a watch entry ID on the web and a title ID on mobile.
//! Bun converts stars to stored units and presents the mobile title after commit.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::put,
};
use serde::{Deserialize, de};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/watching/entries/{id}/seasons/{seasonNumber}/rating",
            put(write),
        )
        .route(
            "/api/v1/watching/titles/{id}/seasons/{seasonNumber}/rating",
            put(write),
        )
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Web {
    data: Data,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mobile {
    data: Data,
    key: String,
    hash: String,
}

struct Data {
    rating: Option<i32>,
    expected_version: Option<i32>,
}

// Only rating can be null, and only expectedVersion can be omitted. Read the
// map directly so a duplicate key cannot silently change a clear into a set.
impl<'de> Deserialize<'de> for Data {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> de::Visitor<'de> for Object {
            type Value = Data;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a season rating object")
            }

            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Data, A::Error> {
                let mut rating = None;
                let mut expected_version = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "rating" if rating.is_none() => {
                            rating = Some(map.next_value::<Option<i32>>()?);
                        }
                        "expectedVersion" if expected_version.is_none() => {
                            expected_version = Some(map.next_value::<i32>()?);
                        }
                        _ => {
                            return Err(de::Error::custom(
                                "unknown or repeated season rating field",
                            ));
                        }
                    }
                }
                let Some(rating) = rating else {
                    return Err(de::Error::missing_field("rating"));
                };
                if rating.is_some_and(|r| !(1..=10).contains(&r))
                    || expected_version.is_some_and(|v| v < 1)
                {
                    return Err(de::Error::custom("invalid season rating or version"));
                }
                Ok(Data {
                    rating,
                    expected_version,
                })
            }
        }
        d.deserialize_map(Object)
    }
}

struct Command {
    id: Uuid,
    season_number: i32,
    data: Data,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Inspect the raw signed path, before any percent decoding.
    let (target, mobile) = match uri.path().strip_prefix("/api/v1/watching/titles/") {
        Some(target) => (target, true),
        None => (uri.path().strip_prefix("/api/watching/entries/")?, false),
    };
    let (id, season) = target.strip_suffix("/rating")?.split_once("/seasons/")?;
    let id = parse_uuid(id)?;
    let season_number = season.parse::<i32>().ok()?;
    if !(0..=1000).contains(&season_number) || season_number.to_string() != season {
        return None;
    }
    // Serde also accepts positional arrays for the envelope structs.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let (data, key, hash) = if mobile {
        let Mobile { data, key, hash } = serde_json::from_slice(body).ok()?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        (data, Some(parse_uuid(&key)?), Some(hash))
    } else {
        let Web { data } = serde_json::from_slice(body).ok()?;
        (data, None, None)
    };
    Some(Command {
        id,
        season_number,
        data,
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
                "private season rating mutation failed"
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
    // A fresh mutation, even a clear, must be able to increment the version.
    // Mobile replay is resolved before the version check.
    if cmd.data.expected_version == Some(i32::MAX)
        && (cmd.key.is_none() || value["replayed"].as_bool() != Some(true))
    {
        return None;
    }
    let expected = if cmd.key.is_some() {
        let replayed = value["replayed"].as_bool()?;
        json!({"status":200,"result":null,"replayed":replayed})
    } else if let Some(rating) = cmd.data.rating {
        let version = i32::try_from(value["rating"]["version"].as_u64()?).ok()?;
        if version < 1 || cmd.data.expected_version.is_some_and(|v| v != version - 1) {
            return None;
        }
        json!({"rating":{"seasonNumber":cmd.season_number,"rating":rating,"version":version}})
    } else {
        json!({"rating":null})
    };
    (value == expected).then(|| Json(value).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.key.is_some();
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_season_rating($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(cmd.season_number)
    .bind(cmd.data.rating)
    .bind(cmd.data.expected_version)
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
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn path(mobile: bool, season: &str) -> Uri {
        let prefix = if mobile {
            "/api/v1/watching/titles"
        } else {
            "/api/watching/entries"
        };
        format!("{prefix}/{ID}/seasons/{season}/rating?seasonNumber=99")
            .parse()
            .unwrap()
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, season: &str, data: Value) -> Option<Command> {
        command(
            &path(mobile, season),
            envelope(mobile, data).to_string().as_bytes(),
        )
    }

    #[test]
    fn accepts_specials_stored_units_and_explicit_clears() {
        for mobile in [false, true] {
            for season in [0, 1, 1000] {
                for rating in [None, Some(1), Some(7), Some(10)] {
                    for version in [None, Some(1), Some(i32::MAX)] {
                        let mut data = json!({"rating":rating});
                        if let Some(v) = version {
                            data["expectedVersion"] = json!(v);
                        }
                        let cmd = parse(mobile, &season.to_string(), data).unwrap();
                        assert_eq!(cmd.id, parse_uuid(ID).unwrap());
                        assert_eq!(cmd.season_number, season);
                        assert_eq!(cmd.data.rating, rating);
                        assert_eq!(cmd.data.expected_version, version);
                        assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                        assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_noncanonical_or_out_of_range_seasons() {
        for mobile in [false, true] {
            for season in [
                "",
                "00",
                "01",
                "-0",
                "-1",
                "+1",
                "1.0",
                "1e2",
                "%31",
                "1%20",
                "1/2",
                "1001",
                "2147483648",
                "999999999999999999999999",
            ] {
                assert!(
                    parse(mobile, season, json!({"rating":null})).is_none(),
                    "{season}"
                );
            }
        }
    }

    #[test]
    fn requires_exact_data_and_positive_integer_versions() {
        for mobile in [false, true] {
            for data in [
                json!({}),
                json!({"expectedVersion":1}),
                json!([1, 2]),
                json!([null]),
                json!({"rating":11}),
                json!({"rating":null,"expectedVersion":null}),
            ] {
                assert!(parse(mobile, "1", data).is_none());
            }
            for bad in [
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
                assert!(parse(mobile, "1", json!({"rating":bad})).is_none());
                assert!(parse(mobile, "1", json!({"rating":1,"expectedVersion":bad})).is_none());
            }
            for field in [
                "id",
                "titleId",
                "entryId",
                "userId",
                "seasonNumber",
                "ratingVersion",
                "expected_version",
                "version",
            ] {
                assert!(parse(mobile, "1", json!({"rating":1,(field):1})).is_none());
            }
        }
    }

    #[test]
    fn rejects_ambiguous_objects_and_wrong_client_credentials() {
        for raw in [
            r#"{}"#,
            r#"{"data":null}"#,
            r#"{"data":[1,2]}"#,
            r#"[{"rating":1}]"#,
            r#"{"data":{"rating":1},"key":null}"#,
            r#"{"data":{"rating":1},"hash":null}"#,
            r#"{"data":{"rating":null},"data":{"rating":1}}"#,
            r#"{"data":{"rating":null,"rat\u0069ng":7}}"#,
            r#"{"data":{"expectedVersion":1,"expectedVersion":2,"rating":1}}"#,
            r#"{"data":{"rating":"\ud800"}}"#,
            r#"{"data":{"rating":["\udfff"]}}"#,
        ] {
            assert!(
                command(&path(false, "0"), raw.as_bytes()).is_none(),
                "{raw}"
            );
        }
        for mobile in [false, true] {
            let mut body = envelope(mobile, json!({"rating":7}));
            assert!(command(&path(!mobile, "0"), body.to_string().as_bytes()).is_none());
            body["userId"] = json!("other");
            assert!(command(&path(mobile, "0"), body.to_string().as_bytes()).is_none());
        }
        let valid = envelope(true, json!({"rating":7}));
        let reject = |body: String| assert!(command(&path(true, "0"), body.as_bytes()).is_none());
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
    async fn web_reply_must_match_the_requested_season_rating_and_next_version() {
        let clear = parse(false, "0", json!({"rating":null})).unwrap();
        let set = parse(false, "0", json!({"rating":7})).unwrap();
        let edit = parse(false, "0", json!({"rating":7,"expectedVersion":1})).unwrap();
        let empty = json!({"rating":null});
        expect_json(
            checked_reply(&clear, empty.clone()).unwrap(),
            200,
            empty.clone(),
        )
        .await;
        assert!(checked_reply(&set, empty).is_none());

        for version in [1, 2, 3, i32::MAX] {
            let saved = json!({"rating":{"seasonNumber":0,"rating":7,"version":version}});
            expect_json(
                checked_reply(&set, saved.clone()).unwrap(),
                200,
                saved.clone(),
            )
            .await;
            assert!(checked_reply(&clear, saved.clone()).is_none());
            assert_eq!(checked_reply(&edit, saved).is_some(), version == 2);
        }
        for bad in [
            json!({"rating":null,"extra":null}),
            json!({"rating":{"seasonNumber":1,"rating":7,"version":2}}),
            json!({"rating":{"seasonNumber":0,"rating":6,"version":2}}),
            json!({"rating":{"seasonNumber":0,"rating":7,"version":2,"extra":null}}),
            json!({"rating":{"seasonNumber":0,"rating":7,"version":2},"extra":null}),
            json!({"rating":{"seasonNumber":0,"rating":7}}),
            json!({"rating":{"rating":7,"version":2}}),
        ] {
            assert!(checked_reply(&set, bad.clone()).is_none());
            assert!(checked_reply(&clear, bad).is_none());
        }
        for version in [
            Value::Null,
            json!(0),
            json!(-1),
            json!(1.5),
            json!("2"),
            json!(2147483648_i64),
        ] {
            assert!(
                checked_reply(
                    &set,
                    json!({"rating":{"seasonNumber":0,"rating":7,"version":version}})
                )
                .is_none()
            );
        }
    }

    #[tokio::test]
    async fn mobile_requires_an_exact_receipt_for_sets_and_clears() {
        for data in [json!({"rating":null}), json!({"rating":9})] {
            let web = parse(false, "2", data.clone()).unwrap();
            let mobile = parse(true, "2", data).unwrap();
            for bad in [
                json!({"rating":null}),
                json!({"rating":{"seasonNumber":2,"rating":9,"version":1}}),
            ] {
                assert!(checked_reply(&mobile, bad).is_none());
            }
            for replayed in [false, true] {
                let receipt = json!({"status":200,"result":null,"replayed":replayed});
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
                    ("status", json!(204)),
                    ("status", json!("200")),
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

    #[test]
    fn exhausted_versions_only_allow_handoff_or_mobile_replay() {
        for rating in [Value::Null, json!(7)] {
            let data = json!({"rating":rating,"expectedVersion":i32::MAX});
            let web = parse(false, "0", data.clone()).unwrap();
            let mobile = parse(true, "0", data).unwrap();
            for cmd in [&web, &mobile] {
                assert_eq!(
                    checked_reply(cmd, json!({"code":"unexecuted"}))
                        .unwrap()
                        .status(),
                    204
                );
            }
            assert!(checked_reply(&web, json!({"rating":null})).is_none());
            assert!(
                checked_reply(
                    &web,
                    json!({"rating":{"seasonNumber":0,"rating":7,"version":1}})
                )
                .is_none()
            );
            for replayed in [false, true] {
                let receipt = json!({"status":200,"result":null,"replayed":replayed});
                assert_eq!(checked_reply(&mobile, receipt).is_some(), replayed);
            }
        }
    }

    #[tokio::test]
    async fn only_exact_retained_claims_can_hand_off() {
        for mobile in [false, true] {
            for rating in [json!(1), Value::Null] {
                let cmd = parse(mobile, "3", json!({"rating":rating,"expectedVersion":1})).unwrap();
                let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
                assert_eq!(reply.status(), 204);
                assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
                assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
                for bad in [
                    json!({"code":"unexecuted","extra":null}),
                    json!({"code":"version_conflict"}),
                    json!({"code":"not_found"}),
                    json!({}),
                    Value::Null,
                ] {
                    assert!(checked_reply(&cmd, bad).is_none());
                }
            }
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
        expect_json(
            failure(Some("K0002"), false),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_puts_with_raw_uuids_and_canonical_seasons_reach_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(KEY).unwrap(),
        }));
        for mobile in [false, true] {
            let body = envelope(mobile, json!({"rating":7})).to_string();
            let room = 8192 - body.len();
            for (verb, id, season, padding, status) in [
                ("POST", ID.to_owned(), "0", 0, 405),
                ("PATCH", ID.to_owned(), "1", 0, 405),
                ("PUT", ID.replace('-', ""), "1", 0, 400),
                ("PUT", ID.replacen('7', "%37", 1), "1", 0, 400),
                ("PUT", ID.replace("5412", "9412"), "1", 0, 400),
                ("PUT", ID.to_owned(), "%31", 0, 400),
                ("PUT", ID.to_owned(), "01", 0, 400),
                ("PUT", ID.to_owned(), "1001", 0, 400),
                ("PUT", ID.to_owned(), "0", room + 1, 413),
                ("PUT", ID.to_owned(), "0", room, 500),
                ("PUT", ID.to_lowercase(), "1000", 0, 500),
            ] {
                let req = Request::builder()
                    .method(verb)
                    .uri(path(mobile, season).to_string().replace(ID, &id))
                    .body(Body::from(format!("{body}{}", " ".repeat(padding))))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
