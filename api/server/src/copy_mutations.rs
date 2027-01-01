//! Copy stored nutrition entries. SQL orders the inserts and returns web
//! snapshots or a mobile receipt in the original request order.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::{Uuid, Version};

use crate::{
    database::{BUSY, PREPARE, state},
    parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Data,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Data {
    local_date: String,
    logged_hour: Option<i32>,
    logged_minute: Option<i32>,
    copies: Vec<EntryCopy>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct EntryCopy {
    id: String,
    entry_id: String,
}

struct Command {
    data: Data,
    date: NaiveDate,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn canonical_uuid(raw: &str) -> Option<Uuid> {
    let id = parse_uuid(raw)?;
    (id.to_string() == raw).then_some(id)
}

fn command(body: &[u8], mobile: bool) -> Option<Command> {
    // Serde accepts positional structs and treats null as an absent Option.
    // Check shape first, then decode the original bytes to catch duplicate keys.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
    }
    let copies = raw["data"]["copies"].as_array()?;
    if !(1..=100).contains(&copies.len()) || !copies.iter().all(Value::is_object) {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let key = match (mobile, key, hash.as_deref()) {
        (false, None, None) => None,
        (true, Some(key), Some(digest))
            if digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Some(parse_uuid(&key)?)
        }
        _ => return None,
    };
    let date = data.local_date.parse::<NaiveDate>().ok()?;
    if date.to_string() != data.local_date
        || !("1900-01-01"..="2100-12-31").contains(&data.local_date.as_str())
        || !matches!(data.logged_hour, None | Some(0..=23))
        || !matches!(data.logged_minute, None | Some(0..=59))
        || data.logged_minute.is_some() != (mobile && data.logged_hour.is_some())
    {
        return None;
    }
    // SQL checks target collisions after the mobile replay lookup. A source
    // may appear any number of times, including in non-adjacent positions.
    for copy in &data.copies {
        if canonical_uuid(&copy.id)?.get_version() != Some(Version::Random) {
            return None;
        }
        canonical_uuid(&copy.entry_id)?;
    }
    Some(Command {
        data,
        date,
        key,
        hash,
    })
}

fn valid_entry(entry: &Value, id: &str, data: &Data) -> bool {
    let Some(fields) = entry.as_object() else {
        return false;
    };
    // Require all 17 viewEntry fields, including explicit nulls. A stored
    // row with extra columns must never be exposed as a web snapshot.
    fields.len() == 17
        && fields.iter().all(|(name, v)| match name.as_str() {
            "id" => v.as_str() == Some(id),
            "localDate" => v.as_str() == Some(data.local_date.as_str()),
            "loggedHour" => {
                matches!(v.as_u64(), Some(0..=23))
                    && data
                        .logged_hour
                        .is_none_or(|h| v.as_i64() == Some(i64::from(h)))
            }
            "loggedMinute" => matches!(v.as_u64(), Some(0..=59)),
            "entryKind" => matches!(v.as_str(), Some("food" | "quick_add")),
            "foodId" => v.is_null() || v.as_str().and_then(canonical_uuid).is_some(),
            "foodName" => v.is_string(),
            "brand" | "servingLabel" => v.is_null() || v.is_string(),
            "servingQuantity" | "caloriesKcal" | "proteinG" | "carbsG" | "fatG" | "fiberG" => {
                v.is_number()
            }
            "gramWeight" | "volumeMl" => v.is_null() || v.is_number(),
            _ => false,
        })
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // No successful write or stored receipt can represent two new rows
    // with one target ID. The expected collision is a SQL error (K0003).
    let copies = &cmd.data.copies;
    let mut targets = HashSet::with_capacity(copies.len());
    if !copies.iter().all(|copy| targets.insert(&copy.id)) {
        return None;
    }
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if cmd.key.is_some() {
        let replayed = value["replayed"].as_bool()?;
        let ids: Vec<_> = copies.iter().map(|copy| &copy.id).collect();
        if value != json!({"status":201,"result":{"ids":ids},"replayed":replayed}) {
            return None;
        }
    } else {
        let entries = value["entries"].as_array()?;
        if value.as_object()?.len() != 1
            || entries.len() != copies.len()
            || !entries
                .iter()
                .zip(copies)
                .all(|(entry, copy)| valid_entry(entry, &copy.id, &cmd.data))
        {
            return None;
        }
    }
    Some(Json(value).into_response())
}

fn failure(state: Option<&str>, mobile: bool) -> Response {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private nutrition entry copy failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

pub(crate) async fn write<const MOBILE: bool>(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&body, MOBILE) else {
        return failure(Some("22023"), MOBILE);
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref(), MOBILE),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_entry_copies($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.date)
    .bind(cmd.data.logged_hour)
    .bind(cmd.data.logged_minute)
    .bind(sqlx::types::Json(&cmd.data.copies))
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // Even a handoff requires a committed claim. Neither a failed transaction
    // nor a malformed result permits a second writer to run.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
            if tx.rollback().await.is_err() {
                return failure(None, MOBILE);
            }
            return failure(code.as_deref(), MOBILE);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, MOBILE);
    };
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref(), MOBILE);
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

    const FIRST: &str = "7b99e94a-e9fd-4412-a882-9719e66841ce";
    const SECOND: &str = "2d107f53-a1a7-469e-915c-71cb143bb53a";
    const SOURCE: &str = "aa668e3d-36a1-54a4-aeec-75e72eb4d330";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::post};

        Router::new()
            .route("/api/nutrition/entries/copy", post(write::<false>))
            .route("/api/v1/nutrition/entries/copy", post(write::<true>))
            .layer(DefaultBodyLimit::max(16_384))
    }

    fn data() -> Value {
        json!({"localDate":"2000-02-29","copies":[
            {"id":FIRST,"entryId":SOURCE},{"id":SECOND,"entryId":SOURCE}
        ]})
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, data: Value) -> Option<Command> {
        command(envelope(mobile, data).to_string().as_bytes(), mobile)
    }

    #[test]
    fn preserves_order_repeated_sources_and_client_specific_overrides() {
        for mobile in [false, true] {
            for (day, time) in [
                ("2000-02-29", None),
                ("1900-01-01", Some((0, 0))),
                ("2100-12-31", Some((23, 59))),
            ] {
                let mut input = data();
                input["localDate"] = json!(day);
                if let Some((hour, minute)) = time {
                    input["loggedHour"] = json!(hour);
                    if mobile {
                        input["loggedMinute"] = json!(minute);
                    }
                }
                let cmd = parse(mobile, input.clone()).unwrap();
                assert_eq!(cmd.date.to_string(), day);
                assert_eq!(cmd.data.logged_hour, time.map(|t| t.0));
                assert_eq!(cmd.data.logged_minute, time.filter(|_| mobile).map(|t| t.1));
                assert_eq!(json!(cmd.data.copies), input["copies"]);
                assert_eq!(cmd.key, mobile.then(|| parse_uuid(KEY).unwrap()));
                assert_eq!(cmd.hash, mobile.then(|| "a9".repeat(32)));
            }
            let mut input = data();
            input["copies"][1]["id"] = json!(FIRST);
            // Keep target collisions for SQL to classify after replay checks.
            let duplicate = parse(mobile, input).unwrap();
            let impossible = if mobile {
                json!({"status":201,"result":{"ids":[FIRST,FIRST]},"replayed":true})
            } else {
                json!({"entries":[entry(FIRST),entry(FIRST)]})
            };
            assert!(checked_reply(&duplicate, impossible).is_none());
            let mut single = data();
            single["copies"] = json!([{"id":FIRST,"entryId":Uuid::nil()}]);
            assert!(parse(mobile, single).is_some());
        }
    }

    #[test]
    fn rejects_impossible_dates_and_incomplete_or_invalid_times() {
        for mobile in [false, true] {
            for day in [
                "1899-12-31",
                "2101-01-01",
                "1900-02-29",
                "2100-02-29",
                "2026-04-31",
                "2000-2-29",
                "2000-02-29T00:00:00Z",
            ] {
                let mut input = data();
                input["localDate"] = json!(day);
                assert!(parse(mobile, input).is_none(), "{day}");
            }
            for hour in [
                Value::Null,
                json!(-1),
                json!(24),
                json!(1.5),
                json!("1"),
                json!(true),
            ] {
                let mut input = data();
                input["loggedHour"] = hour;
                if mobile {
                    input["loggedMinute"] = json!(0);
                }
                assert!(parse(mobile, input).is_none());
            }
            let mut input = data();
            input["loggedMinute"] = json!(0);
            assert!(parse(mobile, input).is_none());
        }
        let mut input = data();
        input["loggedHour"] = json!(0);
        assert!(parse(true, input.clone()).is_none());
        for minute in [
            Value::Null,
            json!(-1),
            json!(60),
            json!(1.5),
            json!("1"),
            json!(true),
        ] {
            input["loggedMinute"] = minute;
            assert!(parse(true, input.clone()).is_none());
            assert!(parse(false, input.clone()).is_none());
        }
        input["loggedMinute"] = json!(59);
        assert!(parse(false, input).is_none());
    }

    #[test]
    fn requires_bounded_object_pairs_with_canonical_ids() {
        for mobile in [false, true] {
            for copies in [
                Value::Null,
                json!([]),
                json!({}),
                json!([null]),
                json!([[FIRST, SOURCE]]),
                json!([{"id":FIRST}]),
                json!([{"entryId":SOURCE}]),
                json!([{"id":FIRST,"entryId":SOURCE,"sortOrder":0}]),
                json!([{"id":SOURCE,"entryId":FIRST}]),
                json!(vec![data()["copies"][0].clone(); 101]),
            ] {
                let mut input = data();
                input["copies"] = copies;
                assert!(parse(mobile, input).is_none());
            }
            for (field, id) in [("id", SECOND), ("entryId", SOURCE)] {
                for bad in [
                    Value::Null,
                    json!(42),
                    json!(id.to_uppercase()),
                    json!(id.replace('-', "")),
                    json!("00000000-0000-9000-8000-000000000000"),
                    json!("00000000-0000-4000-0000-000000000000"),
                ] {
                    let mut input = data();
                    input["copies"][1][field] = bad;
                    assert!(parse(mobile, input).is_none(), "{field}");
                }
            }
        }
    }

    #[test]
    fn rejects_extra_duplicate_positional_and_wrong_client_fields() {
        for mobile in [false, true] {
            let body = envelope(mobile, data());
            let raw = body.to_string();
            assert!(command(raw.as_bytes(), !mobile).is_none());
            let reject = |s: String| assert!(command(s.as_bytes(), mobile).is_none(), "{s}");
            reject(json!([data(), KEY, body["hash"]]).to_string());
            reject(json!([data()]).to_string());
            reject(raw.replacen('{', r#"{"operationId":"other","#, 1));
            reject(raw.replacen(r#""localDate":"#, r#""userId":"other","localDate":"#, 1));
            for field in ["data", "localDate", "copies", "id", "entryId"] {
                let label = format!(r#""{field}":"#);
                reject(raw.replacen(&label, &format!("{label}null,{label}"), 1));
            }
            reject(raw.replacen(r#""id":"#, r#""\u0069d":null,"id":"#, 1));
            for value in [
                Value::Null,
                json!({}),
                json!(["2000-02-29", 0, 0, data()["copies"]]),
                json!({"localDate":"2000-02-29"}),
                json!({"copies":data()["copies"]}),
            ] {
                reject(envelope(mobile, value).to_string());
            }
            for field in ["key", "hash"] {
                let mut invalid = body.clone();
                invalid[field] = Value::Null;
                reject(invalid.to_string());
                if mobile {
                    invalid.as_object_mut().unwrap().remove(field);
                    reject(invalid.to_string());
                    reject(format!(r#"{{"{field}":{},{}"#, body[field], &raw[1..]));
                }
            }
        }
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", KEY.replace("509C", "909C")),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(true, data());
            body[field] = json!(bad);
            assert!(command(body.to_string().as_bytes(), true).is_none());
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

    fn entry(id: &str) -> Value {
        json!({
            "id":id,"localDate":"2000-02-29","loggedHour":23,"loggedMinute":59,
            "entryKind":"food","foodId":SOURCE,"foodName":"Tea","brand":"Example",
            "servingLabel":"cup","servingQuantity":1.25,"gramWeight":125.5,
            "caloriesKcal":2,"proteinG":0.3,"carbsG":0,"fatG":0,"fiberG":0,"volumeMl":125.5
        })
    }

    #[tokio::test]
    async fn web_requires_exact_ordered_snapshots_on_the_requested_day_and_hour() {
        let mut input = data();
        input["loggedHour"] = json!(23);
        let web = parse(false, input).unwrap();
        let mut quick = entry(SECOND);
        quick["entryKind"] = json!("quick_add");
        quick["loggedMinute"] = json!(0);
        for field in ["foodId", "brand", "servingLabel", "gramWeight", "volumeMl"] {
            quick[field] = Value::Null;
        }
        let valid = json!({"entries":[entry(FIRST),quick]});
        expect_json(
            checked_reply(&web, valid.clone()).unwrap(),
            200,
            valid.clone(),
        )
        .await;
        assert!(checked_reply(&parse(true, data()).unwrap(), valid.clone()).is_none());
        for bad in [
            json!({"entries":[entry(FIRST)]}),
            json!({"entries":[entry(FIRST),quick,quick]}),
            json!({"entries":[quick,entry(FIRST)]}),
            json!({"entries":[entry(FIRST),null]}),
            json!({"entries":valid["entries"],"extra":null}),
            valid["entries"].clone(),
        ] {
            assert!(checked_reply(&web, bad).is_none());
        }
        for name in quick.as_object().unwrap().keys() {
            let mut missing = valid.clone();
            missing["entries"][1].as_object_mut().unwrap().remove(name);
            assert!(checked_reply(&web, missing).is_none(), "{name}");
        }
        for (field, bad) in [
            ("id", json!(FIRST)),
            ("id", json!(SECOND.to_uppercase())),
            ("localDate", json!("2000-03-01")),
            ("loggedHour", json!(22)),
            ("loggedHour", json!(24)),
            ("loggedMinute", json!(60)),
            ("loggedMinute", json!(1.5)),
            ("entryKind", json!("recipe")),
            ("foodId", json!(KEY)),
            ("foodName", Value::Null),
            ("brand", json!(false)),
            ("servingLabel", json!([])),
            ("gramWeight", json!("100")),
            ("caloriesKcal", Value::Null),
            ("volumeMl", json!({})),
            ("userId", json!("other")),
            ("extraNutrients", Value::Null),
        ] {
            let mut wrong = valid.clone();
            wrong["entries"][1][field] = bad;
            assert!(checked_reply(&web, wrong).is_none(), "{field}");
        }
        let mut multi = valid;
        multi["entries"][1]["loggedHour"] = json!(0);
        assert!(checked_reply(&parse(false, data()).unwrap(), multi).is_some());
    }

    #[tokio::test]
    async fn mobile_requires_exact_ordered_ids_for_fresh_and_replayed_receipts() {
        let mobile = parse(true, data()).unwrap();
        let web = parse(false, data()).unwrap();
        for replayed in [false, true] {
            let valid = json!({"status":201,"result":{"ids":[FIRST,SECOND]},"replayed":replayed});
            expect_json(
                checked_reply(&mobile, valid.clone()).unwrap(),
                200,
                valid.clone(),
            )
            .await;
            assert!(checked_reply(&web, valid.clone()).is_none());
            for field in ["status", "result", "replayed"] {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(checked_reply(&mobile, missing).is_none());
            }
            for (field, bad) in [
                ("status", json!(200)),
                ("status", json!("201")),
                ("replayed", json!(0)),
                ("result", Value::Null),
                ("result", json!({"ids":[SECOND,FIRST]})),
                ("result", json!({"ids":[FIRST]})),
                ("result", json!({"ids":[FIRST,FIRST]})),
                ("result", json!({"ids":[FIRST,SECOND.to_uppercase()]})),
                ("result", json!({"ids":[FIRST,SECOND],"extra":null})),
                ("extra", Value::Null),
            ] {
                let mut wrong = valid.clone();
                wrong[field] = bad;
                assert!(checked_reply(&mobile, wrong).is_none(), "{field}");
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_claim_marker_allows_handoff() {
        for mobile in [false, true] {
            let cmd = parse(mobile, data()).unwrap();
            let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            for bad in [
                Value::Null,
                json!({}),
                json!({"code":"unexecuted","extra":null}),
                json!({"code":"id_taken"}),
                json!({"code":"K0007"}),
                json!("unexecuted"),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
            for (state, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0003"), 409, "id_taken"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "invalid"),
                (Some("K0007"), 500, "internal_error"),
                (Some(BUSY), 503, BUSY),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, mobile), status, json!({"code":code})).await;
            }
        }
        expect_json(
            failure(Some("K0002"), true),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
        expect_json(
            failure(Some("K0002"), false),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_post_requests_for_the_right_client_reach_the_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(FIRST).unwrap(),
        }));
        let mut input = data();
        input["copies"] = Value::Array(
            (0..100)
                .map(|i| {
                    json!({
                        "id":format!("7b99e94a-e9fd-4412-a882-{i:012x}"),"entryId":SOURCE
                    })
                })
                .collect(),
        );
        for (mobile, path) in [
            (false, "/api/nutrition/entries/copy"),
            (true, "/api/v1/nutrition/entries/copy"),
        ] {
            let body = envelope(mobile, input.clone()).to_string();
            assert!(body.len() > 8192);
            let room = 16_384 - body.len();
            for (verb, payload, status) in [
                ("PATCH", body.clone(), 405),
                ("POST", envelope(!mobile, input.clone()).to_string(), 400),
                ("POST", format!("{body}{}", " ".repeat(room + 1)), 413),
                ("POST", format!("{body}{}", " ".repeat(room)), 500),
                ("POST", body, 500),
            ] {
                let req = Request::builder()
                    .method(verb)
                    .uri(path)
                    .body(Body::from(payload))
                    .unwrap();
                let reply = app.clone().oneshot(req).await.unwrap();
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
