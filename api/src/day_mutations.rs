//! Bun signs normalized day edits and reloads the day after a confirmed write
//! or mobile replay. Only an explicit null in the signed patch clears notes.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Fields,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    date: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

struct Command {
    date: NaiveDate,
    status: Option<String>,
    has_notes: bool,
    notes: Option<String>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Struct decoding rejects duplicate fields but accepts positional arrays
    // and folds missing and null together. Check presence on the objects too.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let fields = raw.get("data")?.as_object()?;
    let has_notes = fields.contains_key("notes");
    if raw.as_object()?.values().any(Value::is_null)
        || fields.iter().any(|(k, v)| k != "notes" && v.is_null())
    {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    if let Some(status) = data.status.as_deref()
        && !matches!(status, "normal" | "fasting" | "incomplete")
    {
        return None;
    }
    if let Some(notes) = data.notes.as_deref()
        && (notes.contains('\0')
            || js_trim(notes) != notes
            || !(1..=2000).contains(&notes.encode_utf16().count()))
    {
        return None;
    }

    let (raw_date, key) = if uri.path() == "/api/nutrition/day" {
        if key.is_some() || hash.is_some() || data.status.is_none() || !has_notes {
            return None;
        }
        (data.date.as_deref()?, None)
    } else {
        // Use the raw signed segment. Query parameters cannot override it.
        let date = uri.path().strip_prefix("/api/v1/nutrition/days/")?;
        let digest = hash.as_deref()?;
        if data.date.is_some()
            || (data.status.is_none() && !has_notes)
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        (date, Some(parse_uuid(&key?)?))
    };
    let date = raw_date.parse::<NaiveDate>().ok()?;
    if date.to_string() != raw_date || !("1900-01-01"..="2100-12-31").contains(&raw_date) {
        return None;
    }
    Some(Command {
        date,
        status: data.status,
        has_notes,
        notes: data.notes,
        key,
        hash,
    })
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
                "nutrition day write failed"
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
        value == json!({"success":true})
    };
    if !valid {
        return Err(failure(None));
    }
    Ok(Json(value))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    if headers.contains_key("x-kamille-write") {
        return Err(failure(Some("22023")));
    }
    let cmd = command(&uri, &body).ok_or_else(|| failure(Some("22023")))?;
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_nutrition_day($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.date)
    .bind(cmd.status)
    .bind(cmd.has_notes)
    .bind(cmd.notes)
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    response(result, cmd.key.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, middleware};
    use tower::ServiceExt;

    const WEB: &str = "/api/nutrition/day";
    const MOBILE: &str = "/api/v1/nutrition/days/2000-02-29";
    const KEY: &str = "F2303C03-B110-4D37-A8B2-78E8C683FE44";

    fn routes() -> axum::Router<PgPool> {
        use axum::{Router, routing::patch};

        Router::new()
            .route("/api/nutrition/day", patch(write))
            .route("/api/v1/nutrition/days/{date}", patch(write))
    }

    fn web(date: &str, status: &str, notes: Value) -> Value {
        json!({"data":{"date":date,"status":status,"notes":notes}})
    }

    fn mobile(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(path: &str, body: Value) -> Option<Command> {
        command(&path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn web_always_replaces_both_fields_and_never_takes_a_mobile_key() {
        for status in ["normal", "fasting", "incomplete"] {
            let cmd = parse(WEB, web("2000-02-29", status, Value::Null)).unwrap();
            assert_eq!(cmd.date.to_string(), "2000-02-29");
            assert_eq!(cmd.status.as_deref(), Some(status));
            assert!(cmd.has_notes);
            assert_eq!((cmd.notes, cmd.key, cmd.hash), (None, None, None));
        }
        let body = web("2000-02-29", "normal", json!("lunch"));
        assert_eq!(
            parse(WEB, body.clone()).unwrap().notes.as_deref(),
            Some("lunch")
        );
        for field in ["date", "status", "notes"] {
            let mut bad = body.clone();
            bad["data"].as_object_mut().unwrap().remove(field);
            assert!(parse(WEB, bad).is_none());
        }
        for field in ["key", "hash"] {
            let mut bad = body.clone();
            bad[field] = Value::Null;
            assert!(parse(WEB, bad.clone()).is_none());
            bad[field] = mobile(json!({}))[field].clone();
            assert!(parse(WEB, bad).is_none());
        }
    }

    #[test]
    fn mobile_preserves_omissions_and_distinguishes_a_clear_from_no_change() {
        for (data, status, has_notes, notes) in [
            (json!({"notes":null}), None, true, None),
            (json!({"notes":"tea"}), None, true, Some("tea")),
            (json!({"status":"fasting"}), Some("fasting"), false, None),
            (
                json!({"status":"normal","notes":null}),
                Some("normal"),
                true,
                None,
            ),
            (
                json!({"status":"incomplete","notes":"tea"}),
                Some("incomplete"),
                true,
                Some("tea"),
            ),
        ] {
            let cmd = parse(
                &format!("{MOBILE}?date=2026-01-01&userId=other"),
                mobile(data),
            )
            .unwrap();
            assert_eq!(cmd.date.to_string(), "2000-02-29");
            assert_eq!(cmd.status.as_deref(), status);
            assert_eq!(cmd.has_notes, has_notes);
            assert_eq!(cmd.notes.as_deref(), notes);
            assert_eq!(cmd.key, parse_uuid(KEY));
            assert_eq!(cmd.hash, Some("a9".repeat(32)));
        }
        for invalid in [
            json!({}),
            json!({"status":null,"notes":"x"}),
            json!({"status":"FASTING"}),
            json!({"date":null,"notes":null}),
            json!({"date":"2000-02-29","notes":null}),
            json!({"userId":"other","notes":null}),
            json!({"notes":false}),
            json!([null, "normal", null]),
        ] {
            assert!(parse(MOBILE, mobile(invalid)).is_none());
        }
    }

    #[test]
    fn requires_a_canonical_calendar_day_in_the_delegated_range() {
        for (date, valid) in [
            ("1900-01-01", true),
            ("2000-02-29", true),
            ("2100-12-31", true),
            ("1899-12-31", false),
            ("2101-01-01", false),
            ("1900-02-29", false),
            ("2100-02-29", false),
            ("2025-04-31", false),
            ("2026-1-01", false),
            ("2026-01-1", false),
            ("+2026-01-01", false),
            ("2026%2D01-01", false),
        ] {
            let path = format!("/api/v1/nutrition/days/{date}");
            assert_eq!(
                parse(WEB, web(date, "normal", Value::Null)).is_some(),
                valid,
                "{date}"
            );
            assert_eq!(
                parse(&path, mobile(json!({"notes":null}))).is_some(),
                valid,
                "{date}"
            );
        }
    }

    #[test]
    fn requires_canonical_notes_within_the_utf16_limit() {
        for (notes, valid) in [
            ("🍎".repeat(1000), true),
            ("\u{85}tea\u{85}".into(), true),
            ("a".repeat(2001), false),
            (format!("{}x", "🍎".repeat(1000)), false),
            ("".into(), false),
            (" \n".into(), false),
            ("\u{feff}x".into(), false),
            ("x\u{a0}".into(), false),
            ("a\0b".into(), false),
        ] {
            assert_eq!(
                parse(WEB, web("2000-02-29", "normal", json!(notes))).is_some(),
                valid
            );
            assert_eq!(
                parse(MOBILE, mobile(json!({"notes":notes}))).is_some(),
                valid
            );
        }
    }

    #[test]
    fn rejects_extra_duplicate_positional_and_malformed_fields() {
        let body = web("2000-02-29", "normal", json!("note")).to_string();
        for invalid in [
            body.replace("normal", "unknown"),
            body.replace("\"normal\"", "null"),
            body.replace("\"note\"", r#""\ud800""#),
            body.replace("\"note\"", r#""\udfff""#),
            body.replace("\"note\"", r#"null,"notes":"new""#),
            body.replace("\"date\"", r#""userId":"other","date""#),
            body.replacen('{', r#"{"operationId":"other","#, 1),
            format!(r#"{{"data":{{}},{}}}"#, &body[1..body.len() - 1]),
            r#"{"data":["2000-02-29","normal",null]}"#.into(),
            r#"[{"date":"2000-02-29","status":"normal","notes":null},null,null]"#.into(),
        ] {
            assert!(
                command(&WEB.parse().unwrap(), invalid.as_bytes()).is_none(),
                "{invalid}"
            );
        }
        let keyed = mobile(json!({"notes":null})).to_string();
        for bad in [
            keyed.replace("null", r#"null,"notes":"new""#),
            keyed.replace("\"key\":", &format!(r#""key":"{KEY}","key":"#)),
            keyed.replacen('{', r#"{"userId":"other","#, 1),
        ] {
            assert!(command(&MOBILE.parse().unwrap(), bad.as_bytes()).is_none());
        }
    }

    #[test]
    fn mobile_requires_a_uuid_and_lowercase_hex_digest() {
        for field in ["key", "hash"] {
            let mut bad = mobile(json!({"notes":null}));
            bad.as_object_mut().unwrap().remove(field);
            assert!(parse(MOBILE, bad.clone()).is_none());
            bad[field] = Value::Null;
            assert!(parse(MOBILE, bad).is_none());
        }
        for (field, value) in [
            ("key", KEY.replace('-', "")),
            ("key", "invalid".into()),
            ("hash", "a".repeat(63)),
            ("hash", "a".repeat(65)),
            ("hash", "A".repeat(64)),
            ("hash", "g".repeat(64)),
        ] {
            let mut bad = mobile(json!({"notes":null}));
            bad[field] = json!(value);
            assert!(parse(MOBILE, bad).is_none());
        }
    }

    #[test]
    fn only_exact_web_success_and_mobile_receipts_confirm_writes() {
        let web = json!({"success":true});
        assert_eq!(response(Ok(web.clone()), false).unwrap().0, web);
        assert!(response(Ok(web), true).is_err());
        for invalid in [
            json!({"success":false}),
            json!({"success":true,"notes":"private"}),
        ] {
            assert!(response(Ok(invalid), false).is_err());
        }
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            assert_eq!(response(Ok(receipt.clone()), true).unwrap().0, receipt);
            assert!(response(Ok(receipt), false).is_err());
        }
        for invalid in [
            json!({"status":201,"result":null,"replayed":false}),
            json!({"status":200,"replayed":true}),
            json!({"status":200,"result":"private","replayed":true}),
            json!({"status":200,"result":null,"replayed":1}),
            json!({"status":200,"result":null,"replayed":false,"notes":null}),
        ] {
            assert_eq!(
                response(Ok(invalid), true).unwrap_err().0,
                StatusCode::INTERNAL_SERVER_ERROR
            );
        }
    }

    #[test]
    fn maps_only_known_states_and_never_hands_off() {
        for (state, status, code) in [
            ("22023", 400, "bad_request"),
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("K0007", 500, "internal_error"),
            ("23503", 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state));
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":code}));
        }
    }

    #[tokio::test]
    async fn only_matching_patches_reach_the_pool_and_fail_closed() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(KEY).unwrap(),
            }))
            .layer(middleware::from_fn(crate::tests::matched_route));
        let full = web("2000-02-29", "normal", Value::Null);
        let partial = mobile(json!({"notes":null}));
        for (path, template, valid, invalid) in [
            (WEB, WEB, &full, &partial),
            (MOBILE, "/api/v1/nutrition/days/{date}", &partial, &full),
        ] {
            for (method, body, marker, status) in [
                ("PATCH", valid, false, 500), // closed pool
                ("PATCH", invalid, false, 400),
                ("PATCH", valid, true, 400),
                ("POST", valid, false, 405),
            ] {
                let mut request = Request::builder()
                    .method(method)
                    .uri(format!("{path}?userId=other"));
                if marker {
                    request = request.header("x-kamille-write", "unexecuted");
                }
                let reply = app
                    .clone()
                    .oneshot(request.body(Body::from(body.to_string())).unwrap())
                    .await
                    .unwrap();
                assert_eq!(reply.status().as_u16(), status);
                assert_eq!(reply.headers()["x-kamille-route"], template);
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }
}
