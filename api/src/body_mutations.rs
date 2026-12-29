//! Measurement-only progress writes. Bun converts units and rounds before
//! signing. PostgreSQL checks existing photos and ownership under the row lock.
use std::collections::HashSet;

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/progress", post(write))
        .route("/api/fitness/progress/{id}", delete(write))
        .route("/api/v1/fitness/body-check-ins", post(write))
        .route("/api/v1/fitness/body-check-ins/{id}", patch(write))
        .route("/api/v1/fitness/body-check-ins/{id}", delete(write))
}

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
    id: Option<String>,
    date: Option<String>,
    notes: Option<String>,
    measurements: Option<Vec<Measurement>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Measurement {
    name: String,
    kind: String,
    value: String,
    unit: String,
}

pub(crate) struct Command {
    action: &'static str,
    id: Option<Uuid>,
    date: Option<NaiveDate>,
    has_notes: bool,
    notes: Option<String>,
    measurements: Option<Vec<Measurement>>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, limit: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (1..=limit).contains(&value.encode_utf16().count())
}

// Keep the signed decimal string exact all the way to the numeric column.
fn amount(value: &str) -> bool {
    let Some((whole, fraction)) = value.split_once('.') else {
        return false;
    };
    (1..=5).contains(&whole.len())
        && (whole == "0" || !whole.starts_with('0'))
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.len() == 2
        && fraction.bytes().all(|b| b.is_ascii_digit())
        && value != "0.00"
}

fn valid_measurements(rows: &[Measurement], mobile: bool) -> bool {
    let mut names = HashSet::new();
    (1..=20).contains(&rows.len())
        && rows.iter().all(|row| {
            normalized(&row.name, 40)
                && normalized(&row.unit, 16)
                && amount(&row.value)
                && matches!(
                    (row.kind.as_str(), row.unit.as_str()),
                    ("weight", "kg") | ("length", "cm") | ("custom", _)
                )
                && (!mobile || names.insert(row.name.to_lowercase()))
        })
}

pub(crate) fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Check object shapes and field presence separately. Serde accepts
    // positional arrays for structs and collapses omitted and null Options.
    // Decode the original bytes into structs to reject duplicate keys too.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let fields = raw.get("data")?.as_object()?;
    let has_notes = fields.contains_key("notes");
    if raw.as_object()?.values().any(Value::is_null)
        || fields.iter().any(|(k, v)| k != "notes" && v.is_null())
    {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let mobile = uri.path().starts_with("/api/v1/");
    let key = match (mobile, key, &hash) {
        (false, None, None) => None,
        (true, Some(key), Some(hash))
            if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Some(parse_uuid(&key)?)
        }
        _ => return None,
    };
    let date = if let Some(raw) = data.date {
        let day = raw.parse::<NaiveDate>().ok()?;
        if day.to_string() != raw || !("1900-01-01"..="2100-12-31").contains(&raw.as_str()) {
            return None;
        }
        Some(day)
    } else {
        None
    };
    if data.notes.as_deref().is_some_and(|s| !normalized(s, 2000)) {
        return None;
    }
    if let Some(rows) = &data.measurements
        && (!fields
            .get("measurements")?
            .as_array()?
            .iter()
            .all(Value::is_object)
            || !valid_measurements(rows, mobile))
    {
        return None;
    }
    let path_id = || parse_uuid(uri.path().rsplit('/').next()?);
    let (action, id) = match *method {
        Method::POST
            if date.is_some()
                && has_notes
                && data.measurements.is_some()
                && data.id.is_some() == mobile =>
        {
            let id = if mobile {
                let id = parse_uuid(data.id.as_deref()?)?;
                if id.get_version() != Some(Version::Random) {
                    return None;
                }
                Some(id)
            } else {
                None
            };
            ("create", id)
        }
        Method::PATCH if mobile && data.id.is_none() => ("update", Some(path_id()?)),
        Method::DELETE if fields.is_empty() => ("delete", Some(path_id()?)),
        _ => return None,
    };
    Some(Command {
        action,
        id,
        date,
        has_notes,
        notes: data.notes,
        measurements: data.measurements,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        // Mobile rollback or an explicit web handoff with its assertion retained.
        Some("K0007") => {
            return (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response();
        }
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private body check mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(result: Result<Value, sqlx::Error>) -> Response {
    match result {
        Ok(value) if value == json!({"code":"unexecuted"}) => failure(Some("K0007")),
        Ok(value) => Json(value).into_response(),
        Err(error) => failure(error.as_database_error().and_then(|e| e.code()).as_deref()),
    }
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    execute(&pool, verified, cmd).await
}

pub(crate) async fn execute(pool: &PgPool, verified: VerifiedWrite, cmd: Command) -> Response {
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_body_check($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(cmd.date)
    .bind(cmd.has_notes)
    .bind(cmd.notes)
    .bind(cmd.measurements.map(sqlx::types::Json))
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await;
    response(result)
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
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";
    const WEB: &str = "/api/fitness/progress";
    const APP: &str = "/api/v1/fitness/body-check-ins";

    fn create() -> Value {
        json!({"date":"2024-02-29","notes":null,"measurements":[
            {"name":"Weight","kind":"weight","value":"70.00","unit":"kg"},
            {"name":"Waist","kind":"length","value":"80.50","unit":"cm"},
            {"name":"Score","kind":"custom","value":"0.01","unit":"pts"}
        ]})
    }

    fn mobile(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(method: Method, path: &str, body: Value) -> Option<Command> {
        command(&method, &path.parse().unwrap(), body.to_string().as_bytes())
    }

    fn update(data: Value) -> Option<Command> {
        parse(Method::PATCH, &format!("{APP}/{ID}"), mobile(data))
    }

    #[test]
    fn creates_preserve_order_and_require_client_specific_identity() {
        let mut data = create();
        let web = parse(Method::POST, WEB, json!({"data":data})).unwrap();
        assert_eq!(web.action, "create");
        assert!(web.id.is_none() && web.key.is_none() && web.hash.is_none());
        assert!(web.has_notes && web.notes.is_none());
        assert_eq!(web.date.unwrap().to_string(), "2024-02-29");
        assert_eq!(json!(web.measurements), data["measurements"]);
        assert!(parse(Method::POST, APP, mobile(data.clone())).is_none());
        data["id"] = json!(ID);
        let app = parse(Method::POST, APP, mobile(data.clone())).unwrap();
        assert_eq!(app.id, parse_uuid(ID));
        assert_eq!(app.key, parse_uuid(KEY));
        assert_eq!(app.hash, Some("a9".repeat(32)));
        assert!(parse(Method::POST, WEB, json!({"data":data})).is_none());
        assert!(update(data.clone()).is_none());
        data["id"] = json!(KEY);
        assert!(parse(Method::POST, APP, mobile(data)).is_none());
        for field in ["date", "notes", "measurements"] {
            let mut data = create();
            data.as_object_mut().unwrap().remove(field);
            assert!(parse(Method::POST, WEB, json!({"data":data})).is_none());
        }
    }

    #[test]
    fn empty_patch_preserves_fields_and_explicit_null_clears_notes() {
        let cmd = update(json!({})).unwrap();
        assert_eq!(cmd.id, parse_uuid(ID));
        assert_eq!(cmd.action, "update");
        assert!(!cmd.has_notes && cmd.notes.is_none());
        assert!(cmd.date.is_none() && cmd.measurements.is_none());
        let clear = update(json!({"notes":null})).unwrap();
        assert!(clear.has_notes && clear.notes.is_none());
        let note = "💡".repeat(1000);
        let set = update(json!({"notes":note})).unwrap();
        assert!(set.has_notes);
        assert_eq!(set.notes.unwrap(), note);
        for invalid in ["", " x", "x\u{feff}", "x\0y", &(note + "!")] {
            assert!(update(json!({"notes":invalid})).is_none());
        }
        for date in ["1900-01-01", "2100-12-31"] {
            assert!(update(json!({"date":date})).is_some());
        }
        for date in ["1899-12-31", "2101-01-01", "2025-02-29", "2026-2-01"] {
            assert!(update(json!({"date":date})).is_none());
        }
    }

    #[test]
    fn only_fixed_point_canonical_measurements_cross_the_boundary() {
        for value in ["0.01", "0.10", "1.00", "99999.99"] {
            assert!(amount(value));
        }
        for value in [
            "0.00",
            "00.01",
            "1",
            "1.0",
            "1.000",
            "1e1.00",
            "-1.00",
            "+1.00",
            ".01",
            "1.0x",
            "100000.00",
        ] {
            assert!(!amount(value));
        }
        for (field, bad) in [
            ("name", json!("💡".repeat(21))),
            ("name", json!(" Name")),
            ("kind", json!("mass")),
            ("value", json!(1.23)),
            ("unit", json!("lbs")),
            ("fileId", json!(ID)),
        ] {
            let mut row = create()["measurements"][0].clone();
            row[field] = bad;
            assert!(update(json!({"measurements":[row]})).is_none(), "{field}");
        }
        let mut data = create();
        data["measurements"][1]["unit"] = json!("in");
        assert!(update(data).is_none());
        let mut data = create();
        data["measurements"][2]["unit"] = json!("💡".repeat(9));
        assert!(update(data).is_none());
        let mut data = create();
        data["measurements"][1]["name"] = json!("weight");
        assert!(update(data.clone()).is_none());
        assert!(parse(Method::POST, WEB, json!({"data":data})).is_some());
        let mut rows: Vec<_> = (0..20)
            .map(|i| {
                json!({
                    "name":format!("Entry {i}"),"kind":"custom","unit":"pts","value":"1.00"
                })
            })
            .collect();
        assert!(update(json!({"measurements":rows})).is_some());
        rows.push(create()["measurements"][0].clone());
        assert!(update(json!({"measurements":rows})).is_none());
    }

    #[test]
    fn rejects_photos_ambiguous_fields_and_invalid_receipt_metadata() {
        for data in [
            json!([]),
            json!({"id":null}),
            json!({"date":null}),
            json!({"notes":false}),
            json!({"measurements":null}),
            json!({"measurements":[]}),
            json!({"measurements":[["Weight","weight","1.00","kg"]]}),
            json!({"photoIds":[]}),
            json!({"photoIds":[ID]}),
            json!({"fileIds":[]}),
            json!({"userId":"other"}),
        ] {
            assert!(update(data).is_none());
        }
        let uri = WEB.parse().unwrap();
        for body in [
            r#"{"data":{"date":"2026-01-01","notes":null,"notes":"x","measurements":[{"name":"x","kind":"weight","value":"1.00","unit":"kg"}]}}"#,
            r#"{"data":{"date":"2026-01-01","notes":null,"measurements":[{"name":"x","kind":"weight","value":"0.01","value":"1.00","unit":"kg"}]}}"#,
        ] {
            assert!(command(&Method::POST, &uri, body.as_bytes()).is_none());
        }
        let path = format!("{APP}/{ID}");
        for bad in [
            mobile(json!({"notes":null})),
            json!({"data":{}}),
            json!({"data":{},"key":KEY,"hash":"A".repeat(64)}),
            json!({"data":{},"key":KEY,"hash":"a".repeat(63)}),
            json!({"data":{},"key":"bad","hash":"a".repeat(64)}),
        ] {
            assert!(parse(Method::DELETE, &path, bad).is_none());
        }
        let delete = parse(Method::DELETE, &path, mobile(json!({}))).unwrap();
        assert_eq!(delete.action, "delete");
        assert!(!delete.has_notes && delete.measurements.is_none() && delete.date.is_none());
        assert!(parse(Method::DELETE, &format!("{WEB}/{ID}"), mobile(json!({}))).is_none());
        assert!(parse(Method::DELETE, &format!("{WEB}/bad"), json!({"data":{}})).is_none());
    }

    #[tokio::test]
    async fn only_explicit_rollback_permits_retry_and_receipts_stay_json() {
        let web = response(Ok(json!({"code":"unexecuted"})));
        assert_eq!(web.status(), 204);
        assert_eq!(web.headers()["x-kamille-write"], "unexecuted");
        let handoff = failure(Some("K0007"));
        assert_eq!(handoff.status(), 204);
        assert_eq!(handoff.headers()["x-kamille-write"], "unexecuted");
        assert!(
            to_bytes(handoff.into_body(), 1024)
                .await
                .unwrap()
                .is_empty()
        );
        for (sql, status, reason) in [
            (Some("K0001"), 409, "replay"),
            (Some("K0002"), 409, "idempotency_key_reused"),
            (Some("K0003"), 409, "id_taken"),
            (Some("K0004"), 404, "not_found"),
            (Some("22023"), 400, "bad_request"),
            (Some("57014"), 500, "internal_error"),
            (None, 500, "internal_error"),
        ] {
            let reply = failure(sql);
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 1024).await.unwrap(),
                json!({"code":reason}).to_string()
            );
        }
        for receipt in [
            json!({"id":ID}),
            json!({"deleted":true}),
            json!({"status":201,"result":{"id":ID},"replayed":false}),
            json!({"status":200,"result":{"id":ID},"replayed":true}),
            json!({"status":204,"result":null,"replayed":false}),
        ] {
            let reply = response(Ok(receipt.clone()));
            assert_eq!(reply.status(), 200);
            assert!(!reply.headers().contains_key("x-kamille-write"));
            assert_eq!(
                to_bytes(reply.into_body(), 1024).await.unwrap(),
                receipt.to_string()
            );
        }
    }

    #[tokio::test]
    async fn five_routes_dispatch_and_closed_pool_failure_is_final() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ID).unwrap(),
        }));
        let mut data = create();
        data["id"] = json!(ID);
        for (method, path, body, status) in [
            ("POST", WEB.to_owned(), json!({"data":create()}), 500),
            ("DELETE", format!("{WEB}/{ID}"), json!({"data":{}}), 500),
            ("PATCH", format!("{WEB}/{ID}"), json!({"data":{}}), 405),
            ("POST", APP.to_owned(), mobile(data), 500),
            ("PATCH", format!("{APP}/{ID}"), mobile(json!({})), 500),
            ("DELETE", format!("{APP}/{ID}"), mobile(json!({})), 500),
            (
                "PATCH",
                format!("{APP}/{ID}"),
                mobile(json!({"photoIds":[]})),
                400,
            ),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(&path)
                .body(Body::from(body.to_string()))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), status, "{method} {path}");
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
