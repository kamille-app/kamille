//! Local task labels and filters. The writer middleware authenticates the exact request.
//! PostgreSQL claims the operation and serializes Todoist ownership checks,
//! task changes and mobile receipts in one statement.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, nutrition::js_trim, parse_uuid, write_auth::VerifiedWrite};

// Selected once by each router. Neither the body nor a request header
// can choose the operation's SQL function or change the validation rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Label,
    Filter,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    key: Option<String>,
    hash: Option<String>,
    data: Fields,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    id: Option<String>,
    name: Option<String>,
    query: Option<String>,
    color: Option<String>,
    item_order: Option<i32>,
    is_favorite: Option<bool>,
    expected_version: Option<f64>,
}

struct Command {
    action: &'static str,
    id: Option<Uuid>,
    data: Fields,
    key: Option<Uuid>,
    hash: Option<String>,
}

// Bun validates the full filter grammar *before* signing. The Rust GET
// compiler only supports a subset, so it must not gate writes. Here the
// query is bound as text, never interpolated into a database expression.
fn normalized(value: &str, limit: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (1..=limit).contains(&value.encode_utf16().count())
}

pub(crate) fn color_valid(color: &str) -> bool {
    matches!(
        color,
        "berry_red"
            | "red"
            | "orange"
            | "yellow"
            | "olive_green"
            | "lime_green"
            | "green"
            | "mint_green"
            | "teal"
            | "sky_blue"
            | "light_blue"
            | "blue"
            | "grape"
            | "violet"
            | "lavender"
            | "magenta"
            | "salmon"
            | "charcoal"
            | "grey"
            | "taupe"
    )
}

fn command(kind: Kind, method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde permits structs encoded as arrays and treats null as a missing
    // Option. Reject both. Decode the original bounded bytes again so that
    // duplicate fields cannot disappear into a JSON map.
    let raw: Value = serde_json::from_slice(body).ok()?;
    for object in [&raw, raw.get("data")?] {
        if object.as_object()?.values().any(Value::is_null) {
            return None;
        }
    }
    let Envelope { key, hash, data } = serde_json::from_slice(body).ok()?;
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
    if let Some(name) = &data.name {
        if !normalized(name, 60) {
            return None;
        }
        // Only labels reject internal ECMAScript whitespace and @.
        if kind == Kind::Label
            && name.contains(|c: char| {
                matches!(c, '@' | '\u{feff}') || (c.is_whitespace() && c != '\u{85}')
            })
        {
            return None;
        }
    }
    if data
        .query
        .as_deref()
        .is_some_and(|query| kind != Kind::Filter || !normalized(query, 1024))
        || data
            .color
            .as_deref()
            .is_some_and(|color| !color_valid(color))
        || data
            .item_order
            .is_some_and(|n| !(-1_000_000..=1_000_000).contains(&n))
        || data
            .expected_version
            .is_some_and(|v| v < 1.0 || v.fract() != 0.0)
    {
        return None;
    }
    let changed = data.name.is_some()
        || data.query.is_some()
        || data.color.is_some()
        || data.item_order.is_some()
        || data.is_favorite.is_some();
    let (action, id) = match *method {
        Method::POST
            if data.name.is_some()
                && (kind == Kind::Label || data.query.is_some())
                && data.expected_version.is_none()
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
        Method::PATCH | Method::DELETE if data.id.is_none() => {
            let id = parse_uuid(uri.path().rsplit('/').next()?)?;
            let action = match *method {
                Method::PATCH if !mobile || (data.expected_version.is_some() && changed) => {
                    "update"
                }
                Method::DELETE if !changed && data.expected_version.is_none() => "delete",
                _ => return None,
            };
            (action, Some(id))
        }
        _ => return None,
    };
    Some(Command {
        action,
        id,
        data,
        key,
        hash,
    })
}

fn failure(kind: Kind, code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("K0008") if kind == Kind::Label => (StatusCode::CONFLICT, "name_taken"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                ?kind,
                "private task list mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn response(kind: Kind, result: Result<Value, sqlx::Error>) -> Response {
    match result {
        Ok(value) if value == json!({"code":"unexecuted"}) => {
            (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
        }
        Ok(value) if value.get("code").and_then(Value::as_str) == Some("unexecuted") => {
            failure(kind, None)
        }
        Ok(value) if value.get("code").and_then(Value::as_str) == Some("version_conflict") => {
            (StatusCode::CONFLICT, Json(value)).into_response()
        }
        Ok(value) => Json(value).into_response(),
        Err(error) => failure(
            kind,
            error.as_database_error().and_then(|e| e.code()).as_deref(),
        ),
    }
}

pub(crate) async fn write(
    Extension(kind): Extension<Kind>,
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(kind, &method, &uri, &body) else {
        return failure(kind, Some("22023"));
    };
    let statement = match kind {
        Kind::Label => {
            "SELECT public.kamille_api_write_task_label($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
        }
        Kind::Filter => {
            "SELECT public.kamille_api_write_task_filter($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"
        }
    };
    let mut query = sqlx::query_scalar::<_, Value>(statement)
        .bind(verified.user_id)
        .bind(verified.operation_id)
        .bind(cmd.action)
        .bind(cmd.id)
        .bind(cmd.data.name);
    // The filter signature has one extra argument, immediately after name.
    if kind == Kind::Filter {
        query = query.bind(cmd.data.query);
    }
    let result = async {
        let mut tx = pool.begin().await?;
        let reply = query
            .bind(cmd.data.color)
            .bind(cmd.data.item_order)
            .bind(cmd.data.is_favorite)
            .bind(cmd.data.expected_version)
            .bind(cmd.key)
            .bind(cmd.hash)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(reply)
    }
    .await;
    response(kind, result)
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

    fn mobile(data: Value) -> Value {
        json!({"data":data,"key":KEY,"hash":"a9".repeat(32)})
    }

    fn parse(kind: Kind, method: Method, app: bool, body: Value) -> Option<Command> {
        let client = if app { "/api/v1" } else { "/api" };
        let resource = match kind {
            Kind::Label => "labels",
            Kind::Filter => "filters",
        };
        let mut path = format!("{client}/tasks/{resource}");
        if method != Method::POST {
            path.push_str(&format!("/{ID}?ignored=1"));
        }
        command(
            kind,
            &method,
            &path.parse().unwrap(),
            body.to_string().as_bytes(),
        )
    }

    #[test]
    fn create_requires_the_right_fields_and_only_mobile_chooses_a_v4_id() {
        for (kind, mut data) in [
            (Kind::Label, json!({"name":"Reading"})),
            (
                Kind::Filter,
                json!({"name":"@Work today","query":"#Rock \\& Roll"}),
            ),
        ] {
            let web = |input: &Value| parse(kind, Method::POST, false, json!({"data":input}));
            let app = |input: &Value| parse(kind, Method::POST, true, mobile(input.clone()));
            let create = web(&data).unwrap();
            assert_eq!(create.action, "create");
            assert!(create.key.is_none() && create.hash.is_none() && create.id.is_none());
            assert!(app(&data).is_none());

            data["id"] = json!(KEY);
            assert!(app(&data).is_none());
            data["id"] = json!(ID);
            assert!(web(&data).is_none());
            let create = app(&data).unwrap();
            assert_eq!(create.id, parse_uuid(ID));
            assert_eq!(create.key, parse_uuid(KEY));
            assert_eq!(create.hash, Some("a9".repeat(32)));

            data["expectedVersion"] = json!(1);
            assert!(app(&data).is_none());
            assert!(app(&json!({"id":ID})).is_none());
            assert!(app(&json!({"id":ID,"query":"today"})).is_none());
        }
    }

    #[test]
    fn mobile_requires_a_change_and_a_version_but_web_allows_empty_patch() {
        for kind in [Kind::Label, Kind::Filter] {
            assert!(parse(kind, Method::PATCH, false, json!({"data":{}})).is_some());
            let data = match kind {
                Kind::Label => json!({"isFavorite":false,"expectedVersion":3000000000_i64}),
                Kind::Filter => json!({"query":"no date","expectedVersion":3000000000_i64}),
            };
            let edit = parse(kind, Method::PATCH, true, mobile(data)).unwrap();
            assert_eq!(edit.action, "update");
            assert_eq!(edit.id, parse_uuid(ID));
            assert_eq!(edit.data.expected_version, Some(3000000000.0));
            match kind {
                Kind::Label => assert_eq!(edit.data.is_favorite, Some(false)),
                Kind::Filter => assert_eq!(edit.data.query.as_deref(), Some("no date")),
            }
            for data in [
                json!({"query":"today"}),
                json!({"isFavorite":false}),
                json!({"expectedVersion":1}),
                json!({"expectedVersion":0,"name":"x"}),
                json!({"expectedVersion":1.2,"name":"x"}),
                json!({"expectedVersion":1,"order":12}),
                json!({"expectedVersion":1,"id":ID}),
            ] {
                assert!(parse(kind, Method::PATCH, true, mobile(data.clone())).is_none());
                assert!(parse(kind, Method::DELETE, true, mobile(data)).is_none());
            }
            assert_eq!(
                parse(kind, Method::DELETE, true, mobile(json!({})))
                    .unwrap()
                    .action,
                "delete"
            );
        }
    }

    #[test]
    fn names_and_queries_follow_javascript_trim_and_utf16_limits() {
        let update = |data: Value| parse(Kind::Filter, Method::PATCH, false, json!({"data":data}));
        let query = "search: ".to_owned() + &"💡".repeat(508);
        assert!(update(json!({"query":query,"name":"💡".repeat(30)})).is_some());
        assert!(update(json!({"name":"💡".repeat(31)})).is_none());
        assert!(update(json!({"query":query+"!"})).is_none());
        for bad in ["", " ", "\u{feff}x", "x\u{a0}", "\0", "x\t"] {
            assert!(update(json!({"query":bad})).is_none());
            assert!(update(json!({"name":bad})).is_none());
        }
        let edit = update(json!({"itemOrder":0,"isFavorite":false})).unwrap();
        assert_eq!(edit.data.item_order, Some(0));
        assert_eq!(edit.data.is_favorite, Some(false));
    }

    #[test]
    fn label_names_reject_internal_whitespace_and_at_signs_without_restricting_filters() {
        let label = |name: &str| {
            parse(
                Kind::Label,
                Method::PATCH,
                false,
                json!({"data":{"name":name}}),
            )
        };
        assert!(label(&"🦉".repeat(30)).is_some());
        assert!(label("a\u{85}b").is_some());
        for name in [
            "",
            "@x",
            "x y",
            "\u{feff}x",
            "x\u{a0}y",
            "a\tb",
            "\0",
            &"🦉".repeat(31),
        ] {
            assert!(label(name).is_none());
        }
        for name in ["@x", "x y", "x\u{a0}y", "a\tb"] {
            assert!(
                parse(
                    Kind::Filter,
                    Method::PATCH,
                    false,
                    json!({"data":{"name":name}})
                )
                .is_some()
            );
        }
    }

    #[test]
    fn rejects_ambiguous_or_untrusted_commands() {
        for (kind, path) in [(Kind::Label, "labels"), (Kind::Filter, "filters")] {
            let uri = format!("/api/tasks/{path}/{ID}").parse().unwrap();
            for raw in [
                r#"{"data":{"query":"today","query":"yesterday"}}"#,
                r#"{"data":{"query":null}}"#,
                r#"{"data":{"name":"x","name":"y"}}"#,
                r#"{"data":{"name":"x","color":null}}"#,
                r#"{"data":{"name":"x"},"key":null}"#,
                r#"{"data":{"userId":"other"}}"#,
                r#"{"data":{"itemOrder":-1000001}}"#,
                r#"{"data":{"itemOrder":0.3}}"#,
                r#"{"data":{"color":"pink"}}"#,
                r#"{"data":{"isFavorite":0}}"#,
                r#"{"data":[]}"#,
                r#"[{"name":"x"}]"#,
            ] {
                assert!(command(kind, &Method::PATCH, &uri, raw.as_bytes()).is_none());
            }
            for (field, invalid) in [
                ("key", "bad".into()),
                ("hash", "A".repeat(64)),
                ("hash", "a".repeat(63)),
            ] {
                let mut body = mobile(json!({}));
                body[field] = json!(invalid);
                assert!(parse(kind, Method::DELETE, true, body).is_none());
            }
            assert!(parse(kind, Method::DELETE, true, json!({"data":{}})).is_none());
            assert!(parse(kind, Method::DELETE, false, mobile(json!({}))).is_none());
        }
    }

    #[tokio::test]
    async fn only_confirmed_todoist_handoff_allows_a_bun_retry() {
        let name_taken = failure(Kind::Label, Some("K0008"));
        assert_eq!(name_taken.status(), 409);
        assert_eq!(
            to_bytes(name_taken.into_body(), 1024).await.unwrap(),
            json!({"code":"name_taken"}).to_string()
        );
        assert_eq!(failure(Kind::Filter, Some("K0008")).status(), 500);
        for kind in [Kind::Label, Kind::Filter] {
            let handoff = response(kind, Ok(json!({"code":"unexecuted"})));
            let invalid = response(kind, Ok(json!({"code":"unexecuted","extra":true})));
            assert_eq!(invalid.status(), 500);
            assert!(!invalid.headers().contains_key("x-kamille-write"));
            assert_eq!(handoff.status(), 204);
            assert_eq!(handoff.headers()["x-kamille-write"], "unexecuted");
            for (sql, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0002"), 409, "idempotency_key_reused"),
                (Some("K0003"), 409, "id_taken"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0007"), 500, "internal_error"),
                (Some("23505"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                let reply = failure(kind, sql);
                assert_eq!(reply.status(), status);
                assert!(!reply.headers().contains_key("x-kamille-write"));
                assert_eq!(
                    to_bytes(reply.into_body(), 1024).await.unwrap(),
                    json!({"code":code}).to_string()
                );
            }
            let mut snapshot = json!({"id":ID,"version":2,"order":-4});
            if kind == Kind::Filter {
                snapshot["query"] = json!("p2");
            }
            for current in [Value::Null, snapshot] {
                let conflict = json!({"code":"version_conflict","current":current});
                let reply = response(kind, Ok(conflict.clone()));
                assert_eq!(reply.status(), 409);
                assert_eq!(
                    to_bytes(reply.into_body(), 1024).await.unwrap(),
                    conflict.to_string()
                );
            }
        }
    }

    #[tokio::test]
    async fn successful_private_receipts_pass_through_even_for_public_deletes() {
        for kind in [Kind::Label, Kind::Filter] {
            for value in [
                json!({"deleted":true}),
                json!({"status":201,"result":{"id":ID},"replayed":false}),
                json!({"status":200,"result":{"id":ID},"replayed":true}),
                json!({"status":204,"result":null,"replayed":false}),
            ] {
                let reply = response(kind, Ok(value.clone()));
                assert_eq!(reply.status(), 200);
                assert!(!reply.headers().contains_key("x-kamille-write"));
                assert_eq!(
                    to_bytes(reply.into_body(), 1024).await.unwrap(),
                    value.to_string()
                );
            }
        }
    }

    #[tokio::test]
    async fn each_router_selects_its_own_contract_and_closed_pool_failure_is_final() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = crate::label_mutations::routes()
            .merge(crate::filter_mutations::routes())
            .with_state(pool)
            .layer(Extension(VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: parse_uuid(ID).unwrap(),
            }));
        for mobile_client in [false, true] {
            let client = if mobile_client { "/api/v1" } else { "/api" };
            let wrap = |data: Value| {
                if mobile_client {
                    mobile(data)
                } else {
                    json!({"data":data})
                }
            };
            let mut label = json!({"name":"x"});
            if mobile_client {
                label["id"] = json!(ID);
            }
            let mut filter = label.clone();
            filter["query"] = json!("today");
            for (resource, create, wrong) in [
                ("labels", label.clone(), filter.clone()),
                ("filters", filter.clone(), label.clone()),
            ] {
                let base = format!("{client}/tasks/{resource}");
                let path = format!("{base}/{ID}");
                let edit = if mobile_client {
                    json!({"itemOrder":1000000,"isFavorite":false,"expectedVersion":1})
                } else {
                    json!({"itemOrder":-1000000,"color":"red"})
                };
                for (method, path, body, status) in [
                    ("POST", base.clone(), create, 500),
                    ("POST", base.clone(), wrong, 400),
                    ("PATCH", path.clone(), edit, 500),
                    (
                        "PATCH",
                        path.clone(),
                        json!({"query":"today","expectedVersion":1}),
                        if resource == "labels" { 400 } else { 500 },
                    ),
                    ("DELETE", format!("{base}/invalid"), json!({}), 400),
                    ("DELETE", path, json!({}), 500),
                ] {
                    let req = Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::from(wrap(body).to_string()))
                        .unwrap();
                    let reply = app.clone().oneshot(req).await.unwrap();
                    assert_eq!(reply.status(), status);
                    assert!(!reply.headers().contains_key("x-kamille-write"));
                }
            }
        }
    }
}
