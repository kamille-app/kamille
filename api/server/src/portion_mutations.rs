//! Patch one nutrition entry. The caller normalizes amounts first. SQL
//! decides under lock whether the requested edit can run here.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    js_trim, mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Fields,
    key: String,
    hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    local_date: Option<String>,
    logged_hour: Option<i32>,
    logged_minute: Option<i32>,
    name: Option<String>,
    calories_kcal100: Option<i32>,
    protein_g100: Option<i32>,
    carbs_g100: Option<i32>,
    fat_g100: Option<i32>,
    fiber_g100: Option<i32>,
    volume_ml10: Option<i32>,
    serving_quantity100: Option<i32>,
}

impl Fields {
    fn quick_add_only(&self) -> bool {
        self.name.is_some()
            || [
                self.calories_kcal100,
                self.protein_g100,
                self.carbs_g100,
                self.fat_g100,
                self.fiber_g100,
            ]
            .iter()
            .any(Option::is_some)
    }

    fn valid(&self) -> bool {
        self.local_date.as_deref().is_none_or(|s| {
            ("1900-01-01"..="2100-12-31").contains(&s)
                && s.parse::<NaiveDate>().is_ok_and(|day| day.to_string() == s)
        }) && matches!(self.logged_hour, None | Some(0..=23))
            && matches!(self.logged_minute, None | Some(0..=59))
            && self.logged_hour.is_some() == self.logged_minute.is_some()
            && self.name.as_deref().is_none_or(|s| {
                js_trim(s) == s
                    && !s.contains('\0')
                    && (1..=120).contains(&s.encode_utf16().count())
            })
            && matches!(self.calories_kcal100, None | Some(0..=1_000_000))
            && [
                self.protein_g100,
                self.carbs_g100,
                self.fat_g100,
                self.fiber_g100,
            ]
            .into_iter()
            .all(|n| matches!(n, None | Some(0..=100_000)))
            && matches!(self.volume_ml10, None | Some(1..=50_000))
            && matches!(self.serving_quantity100, None | Some(1..=10_000))
            && (self.serving_quantity100.is_none() || !self.quick_add_only())
    }
}

struct Command {
    id: Uuid,
    // Keep the original sparse object for SQL, including an explicit volume clear.
    data: Value,
    key: Uuid,
    hash: String,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Read the path segment verbatim. Query parameters cannot supply an ID.
    let id = parse_uuid(uri.path().strip_prefix("/api/v1/nutrition/entries/")?)?;
    // Serde accepts positional structs and folds null into None. Check shape
    // separately, then decode the original bytes to reject duplicate keys.
    let mut raw: Value = serde_json::from_slice(body).ok()?;
    let patch = raw.get("data")?.as_object()?;
    if raw.as_object()?.values().any(Value::is_null)
        || patch.is_empty()
        || patch.iter().any(|(k, v)| k != "volumeMl10" && v.is_null())
    {
        return None;
    }
    let Envelope {
        data: fields,
        key,
        hash,
    } = serde_json::from_slice(body).ok()?;
    let key = mobile_key(&key, &hash)?;
    fields.valid().then(|| Command {
        id,
        data: raw["data"].take(),
        key,
        hash,
    })
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    if value != json!({"status":200,"result":{"id":cmd.id},"replayed":replayed}) {
        return None;
    }
    Some(Json(value).into_response())
}

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private nutrition entry patch failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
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
        "SELECT public.kamille_api_patch_nutrition_entry($1,$2,$3,$4,$5,$6)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.id)
    .bind(sqlx::types::Json(&cmd.data))
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // A handoff retains the operation claim. Never signal it to Bun until
    // the exact result has been checked and the commit is confirmed.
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
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref());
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

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const OTHER: &str = "aa668e3d-36a1-54a4-aeec-75e72eb4d330";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, extract::DefaultBodyLimit, routing::patch};

        Router::new()
            .route("/api/v1/nutrition/entries/{id}", patch(write))
            .layer(DefaultBodyLimit::max(8192))
    }

    fn uri(id: &str) -> Uri {
        format!("/api/v1/nutrition/entries/{id}?id={OTHER}")
            .parse()
            .unwrap()
    }

    fn envelope(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(data: Value) -> Option<Command> {
        command(&uri(ID), envelope(data).to_string().as_bytes())
    }

    #[test]
    fn preserves_sparse_fields_and_uses_only_the_signed_path_id() {
        for data in [
            json!({"volumeMl10":null}),
            json!({"name":"🍎".repeat(60)}),
            json!({"localDate":"2000-02-29","loggedHour":23,"loggedMinute":59}),
            json!({"localDate":"1900-01-01","servingQuantity100":1,"volumeMl10":1}),
            json!({"localDate":"2100-12-31","servingQuantity100":10000,"volumeMl10":null}),
            json!({"loggedHour":0,"loggedMinute":0,"name":"Quick add","caloriesKcal100":1000000,
                   "proteinG100":0,"carbsG100":100000,"fatG100":1,"fiberG100":0,"volumeMl10":50000}),
        ] {
            let cmd = parse(data.clone()).unwrap();
            assert_eq!(cmd.id, parse_uuid(ID).unwrap());
            assert_eq!(cmd.data, data);
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            assert_eq!(cmd.hash, "a9".repeat(32));
        }
        let body = envelope(json!({"volumeMl10":1})).to_string();
        for id in [
            ID.replace('-', ""),
            ID.replacen('7', "%37", 1),
            ID.replace("4412", "9412"),
            format!("{ID}/restore"),
            String::new(),
        ] {
            assert!(command(&uri(&id), body.as_bytes()).is_none(), "{id}");
        }
        assert_eq!(
            command(&uri(OTHER), body.as_bytes()).unwrap().id,
            parse_uuid(OTHER).unwrap()
        );
        for time in [json!({"loggedHour":0}), json!({"loggedMinute":59})] {
            assert!(parse(time).is_none());
        }
    }

    #[test]
    fn rejects_invalid_dates_names_and_unsupported_edits() {
        for day in [
            "1899-12-31",
            "2101-01-01",
            "1900-02-29",
            "2100-02-29",
            "2026-04-31",
            "2000-2-29",
            "2000-02-29T00:00:00Z",
        ] {
            assert!(parse(json!({"localDate":day})).is_none(), "{day}");
        }
        for name in [
            "",
            " tea",
            "Tea\u{a0}",
            "\u{feff}Tea",
            "a\0b",
            &("🍎".repeat(60) + "!"),
        ] {
            assert!(parse(json!({"name":name})).is_none());
        }
        for data in [
            Value::Null,
            json!({}),
            json!([]),
            json!(["2000-02-29"]),
            json!({"localDate":null}),
            json!({"name":null}),
            json!({"name":42}),
            json!({"servingLabel":"cup"}),
            json!({"nutrients":{}}),
            json!({"id":ID,"volumeMl10":null}),
            json!({"entryId":ID}),
            json!({"name":"Tea","servingQuantity100":100}),
            json!({"name":"Tea","foodId":OTHER}),
            json!({"foodKey":"tea"}),
            json!({"sortOrder":0}),
            json!({"extraNutrients":{}}),
        ] {
            assert!(parse(data.clone()).is_none(), "{data}");
        }
        for bad in [r"\ud800", r"\udc00"] {
            let raw = envelope(json!({"name":"Tea"})).to_string();
            assert!(command(&uri(ID), raw.replace("Tea", bad).as_bytes()).is_none());
        }
    }

    #[test]
    fn requires_bounded_integer_units_and_keeps_quantity_separate_from_macros() {
        for (field, min, max) in [
            ("loggedHour", 0, 23),
            ("loggedMinute", 0, 59),
            ("caloriesKcal100", 0, 1_000_000),
            ("proteinG100", 0, 100_000),
            ("carbsG100", 0, 100_000),
            ("fatG100", 0, 100_000),
            ("fiberG100", 0, 100_000),
            ("volumeMl10", 1, 50_000),
            ("servingQuantity100", 1, 10_000),
        ] {
            let mut data = json!({"loggedHour":0,"loggedMinute":0});
            for n in [min, max] {
                data[field] = json!(n);
                assert!(parse(data.clone()).is_some(), "{data}");
            }
            for bad in [
                json!(min - 1),
                json!(max + 1),
                json!(1.5),
                json!("1"),
                json!(true),
                json!({}),
            ] {
                data[field] = bad;
                assert!(parse(data.clone()).is_none(), "{data}");
            }
            data[field] = Value::Null;
            assert_eq!(
                parse(data.clone()).is_some(),
                field == "volumeMl10",
                "{data}"
            );
            if min == 0 && field.ends_with("100") {
                data[field] = json!(0);
                data["servingQuantity100"] = json!(200);
                assert!(parse(data.clone()).is_none(), "{data}");
            }
        }
    }

    #[test]
    fn rejects_wrong_client_extra_and_duplicate_fields_even_when_escaped() {
        let uri = uri(ID);
        let body = envelope(json!({"volumeMl10":null}));
        let raw = body.to_string();
        let reject = |s: String| assert!(command(&uri, s.as_bytes()).is_none(), "{s}");
        reject(json!({"data":body["data"]}).to_string());
        reject(json!([body["data"], KEY, body["hash"]]).to_string());
        reject(raw.replacen('{', r#"{"userId":"other","#, 1));
        reject(raw.replacen('{', r#"{"id":"other","#, 1));
        reject(raw.replacen('{', r#"{"data":{},"#, 1));
        reject(raw.replace(r#""volumeMl10":"#, r#""\u0076olumeMl10":1,"volumeMl10":"#));
        for field in ["key", "hash"] {
            let mut bad = body.clone();
            bad[field] = Value::Null;
            reject(bad.to_string());
            bad.as_object_mut().unwrap().remove(field);
            reject(bad.to_string());
            reject(format!(r#"{{"{field}":{},{}"#, body[field], &raw[1..]));
        }
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("key", KEY.replace("509C", "909C")),
            ("hash", "1".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut body = envelope(json!({"volumeMl10":1}));
            body[field] = json!(bad);
            assert!(command(&uri, body.to_string().as_bytes()).is_none());
        }
    }

    fn entry() -> Value {
        json!({
            "id":ID.to_lowercase(),"localDate":"2000-02-29","loggedHour":23,"loggedMinute":59,
            "entryKind":"quick_add","foodId":null,"foodName":"Tea","brand":null,
            "servingLabel":null,"servingQuantity":1.25,"gramWeight":null,
            "caloriesKcal":2,"proteinG":0.29,"carbsG":0,"fatG":0.01,"fiberG":1.55,"volumeMl":125.5
        })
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
    async fn mobile_requires_exact_fresh_or_replayed_receipts_for_this_entry() {
        let mobile = parse(json!({"name":"Tea"})).unwrap();
        assert!(checked_reply(&mobile, entry()).is_none());
        for replayed in [false, true] {
            let valid = json!({"status":200,"result":{"id":ID.to_lowercase()},"replayed":replayed});
            expect_json(
                checked_reply(&mobile, valid.clone()).unwrap(),
                200,
                valid.clone(),
            )
            .await;
            for field in ["status", "result", "replayed"] {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(checked_reply(&mobile, missing).is_none(), "{field}");
            }
            for (field, bad) in [
                ("status", json!(201)),
                ("status", json!("200")),
                ("replayed", json!(0)),
                ("result", Value::Null),
                ("result", json!({"id":ID})),
                ("result", json!({"id":OTHER})),
                ("result", json!({"id":ID.to_lowercase(),"extra":null})),
                ("extra", Value::Null),
            ] {
                let mut wrong = valid.clone();
                wrong[field] = bad;
                assert!(checked_reply(&mobile, wrong).is_none(), "{field}");
            }
        }
    }

    #[tokio::test]
    async fn only_the_exact_retained_claim_marker_allows_handoff() {
        let cmd = parse(json!({"servingQuantity100":200})).unwrap();
        let reply = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(reply.status(), 204);
        assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
        assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        for bad in [
            Value::Null,
            json!({}),
            json!("unexecuted"),
            json!({"code":"unexecuted","extra":null}),
            json!({"code":"K0007"}),
            json!({"code":"not_found"}),
        ] {
            assert!(checked_reply(&cmd, bad).is_none());
        }
        for (state, status, code) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0003"), 500, "internal_error"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "invalid"),
            (Some("K0007"), 500, "internal_error"),
            (Some(BUSY), 503, BUSY),
            (None, 500, "internal_error"),
        ] {
            expect_json(failure(state), status, json!({"code":code})).await;
        }
        expect_json(
            failure(Some("K0002")),
            409,
            json!({"code":"idempotency_key_reused"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_bounded_valid_patches_reach_the_pool_and_connection_failure_is_final() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ID).unwrap(),
        }));
        let input = json!({"volumeMl10":null});
        let body = envelope(input.clone()).to_string();
        let room = 8192 - body.len();
        for (verb, payload, status) in [
            ("POST", body.clone(), 405),
            ("PATCH", json!({"data":input}).to_string(), 400),
            ("PATCH", format!("{body}{}", " ".repeat(room + 1)), 413),
            ("PATCH", format!("{body}{}", " ".repeat(room)), 500),
            ("PATCH", body, 500),
        ] {
            let req = Request::builder()
                .method(verb)
                .uri(uri(ID))
                .body(Body::from(payload))
                .unwrap();
            let reply = app.clone().oneshot(req).await.unwrap();
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
