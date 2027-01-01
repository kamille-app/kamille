//! Translate app fields into the stored diary commands. Unsupported shapes
//! stay with the full v1 schema, including errors with per-field diagnostics.
use super::*;
use crate::{
    database::BUSY, diary_mutations, js_trim, media_reads, mobile_watching_mutations, not_found,
    parse_uuid, watch_delete, write_auth::VerifiedWrite,
};
use axum::{
    Json,
    body::{Bytes, to_bytes},
    http::{HeaderValue, Method},
};
use serde_json::{Map, Value};
use uuid::Uuid;

type Fields = Map<String, Value>;

pub(super) enum Change {
    Log(Uuid, Value),
    Edit(Uuid, Value),
    DeleteLog(Value),
    DeleteTitle,
}

pub(super) fn log_fields(fields: &Fields, create: bool) -> Option<Value> {
    let mut data = json!({});
    if let Some(day) = fields.get("watchedOn") {
        data["watchedOn"] = day.clone();
    } else if create {
        // The phone must explicitly send null for an unknown day.
        return None;
    }
    if let Some(stars) = fields.get("rating") {
        if !stars.is_null() {
            let halves = stars.as_f64()? * 2.0;
            if halves.fract() != 0.0 || !(1.0..=10.0).contains(&halves) {
                return None;
            }
            data["rating"] = json!(halves as u8);
        } else if !create {
            data["rating"] = Value::Null;
        }
    }
    if let Some(flag) = fields.get("isRewatch").filter(|v| !create || !v.is_null()) {
        data["rewatch"] = json!(flag.as_bool()?);
    }
    if create || fields.contains_key("review") {
        data["review"] = match fields.get("review") {
            Some(v) if !v.is_null() => {
                let text = js_trim(v.as_str()?);
                json!((!text.is_empty()).then_some(text))
            }
            _ => Value::Null,
        };
    }
    if create || fields.contains_key("tags") {
        data["tags"] = match fields.get("tags") {
            None | Some(Value::Null) if create => json!([]),
            Some(Value::Array(tags)) if tags.len() <= 20 => Value::Array(
                tags.iter()
                    .map(|v| Some(json!(js_trim(v.as_str()?))))
                    .collect::<Option<_>>()?,
            ),
            _ => return None,
        };
    }
    let patch = data.as_object()?;
    if patch.is_empty()
        || !patch
            .iter()
            .all(|(k, v)| diary_mutations::valid_field(k, v))
    {
        return None;
    }
    Some(data)
}

pub(super) fn delete_version(query: &str) -> Option<Value> {
    let Some((_, value)) =
        url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "version")
    else {
        return Some(json!({}));
    };
    if value.len() > 9 || value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(json!({"expectedVersion":value.parse::<i32>().ok()?}))
}

pub(super) fn prepare(
    action: &str,
    params: &Params,
    fields: &Fields,
    query: &str,
) -> Option<Change> {
    let id = || parse_uuid(params.get("id")?);
    Some(match action {
        "watching.log" => {
            // A title version conflict needs a full, refresh-free title.
            if fields.get("titleVersion").is_some_and(|v| !v.is_null()) {
                return None;
            }
            let log =
                parse_uuid(fields.get("id")?.as_str()?).filter(|id| id.get_version_num() == 4)?;
            let title = parse_uuid(fields.get("titleId")?.as_str()?)?;
            let mut data = log_fields(fields, true)?;
            data["id"] = json!(log);
            data["titleId"] = json!(title);
            if let Some(v) = fields.get("seasonNumber").filter(|v| !v.is_null()) {
                data["seasonNumber"] = json!(v.as_u64().filter(|n| *n <= 1000)?);
            }
            if let Some(v) = fields.get("isFavorite").filter(|v| !v.is_null()) {
                data["liked"] = json!(v.as_bool()?);
            }
            Change::Log(log, data)
        }
        "watching.editLog" if !fields.contains_key("seasonNumber") => {
            let mut data = log_fields(fields, false)?;
            if let Some(v) = fields.get("version").filter(|v| !v.is_null()) {
                data["expectedVersion"] =
                    json!(v.as_u64().filter(|n| (1..=i32::MAX as u64).contains(n))?);
            }
            Change::Edit(id()?, data)
        }
        "watching.deleteLog" => {
            id()?;
            Change::DeleteLog(delete_version(query)?)
        }
        "watching.deleteTitle" if delete_version(query)? == json!({}) => {
            id()?;
            Change::DeleteTitle
        }
        _ => return None,
    })
}

impl Change {
    // Only an explicit no-change handoff may run the worker after dispatch.
    // A lost or malformed receipt must leave the original key for a retry.
    pub(super) async fn execute(
        self,
        writer: &PgPool,
        reader: &PgPool,
        user: &User,
        uri: Uri,
        (key, hash): &(Uuid, String),
    ) -> Option<Response> {
        let pool = State(writer.clone());
        let verified = Extension(VerifiedWrite {
            user_id: user.id.clone(),
            operation_id: Uuid::new_v4(),
        });
        let encode =
            |data: Value| Bytes::from(json!({"data":data,"key":key,"hash":hash}).to_string());
        let title = matches!(&self, Self::DeleteTitle | Self::Log(..));
        let (reply, id, status) = match self {
            Self::Log(id, data) => (
                mobile_watching_mutations::write(pool, verified, Method::POST, uri, encode(data))
                    .await,
                Some(id),
                StatusCode::CREATED,
            ),
            Self::Edit(id, data) => (
                diary_mutations::write(pool, verified, Method::PATCH, uri, encode(data)).await,
                Some(id),
                StatusCode::OK,
            ),
            Self::DeleteLog(data) => (
                diary_mutations::write(pool, verified, Method::DELETE, uri, encode(data)).await,
                None,
                StatusCode::NO_CONTENT,
            ),
            Self::DeleteTitle => (
                watch_delete::write(pool, verified, uri, encode(json!({}))).await,
                None,
                StatusCode::NO_CONTENT,
            ),
        };
        if reply.status() == StatusCode::NO_CONTENT
            && reply
                .headers()
                .get("x-kamille-write")
                .is_some_and(|v| v == "unexecuted")
        {
            return None;
        }
        Some(present(reader, user, reply, id, status, title).await)
    }
}

fn conflict(code: &str, message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code, "message":message}})),
    )
        .into_response()
}

async fn present(
    reader: &PgPool,
    user: &User,
    reply: Response,
    id: Option<Uuid>,
    status: StatusCode,
    title: bool,
) -> Response {
    let bad = || Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR);
    let received = reply.status();
    let Ok(bytes) = to_bytes(reply.into_body(), 4096).await else {
        return bad();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return bad();
    };
    match (received, value["code"].as_str()) {
        (StatusCode::NOT_FOUND, Some("not_found")) => {
            return not_found(if title {
                "Title not found."
            } else {
                "Diary entry not found."
            });
        }
        (StatusCode::CONFLICT, Some("id_taken")) => {
            return conflict("id_taken", "That id is already in use.");
        }
        (StatusCode::CONFLICT, Some("idempotency_key_reused")) => {
            return conflict(
                "idempotency_key_reused",
                "This Idempotency-Key belongs to another request.",
            );
        }
        (StatusCode::SERVICE_UNAVAILABLE, Some(BUSY)) => return Contract::App.busy(Repeat::Safe),
        (StatusCode::OK, None) => {}
        _ => return bad(),
    }
    let Some(replayed) = value["replayed"].as_bool() else {
        return bad();
    };
    if value != json!({"status":status.as_u16(), "result":null, "replayed":replayed}) {
        return bad();
    }
    let mut answer = if let Some(id) = id {
        let mut answer = media_reads::entry(
            State(reader.clone()),
            Extension(user.clone()),
            Path(id.to_string()),
        )
        .await
        .into_response();
        if !answer.status().is_success() {
            return answer;
        }
        *answer.status_mut() = status;
        answer
    } else {
        status.into_response()
    };
    if replayed {
        answer
            .headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diary_uses_only_public_fields_and_preserves_explicit_clears() {
        let id = Uuid::new_v4();
        let title = Uuid::new_v4();
        let fields = json!({
            "id":id.to_string().to_uppercase(), "titleId": title, "watchedOn":null,
            "rating":3.5, "isFavorite":false, "review":"  ", "tags":[" a ", "a"],
            "expectedVersion":3, "userId":"another", "rewatch":true, "target":"show"
        });
        let Some(Change::Log(saved, data)) = prepare(
            "watching.log",
            &Params::new(),
            fields.as_object().unwrap(),
            "",
        ) else {
            panic!()
        };
        assert_eq!(saved, id);
        assert_eq!(
            data,
            json!({"id":id,"titleId":title,"watchedOn":null,"rating":7,"liked":false,"review":null,"tags":["a","a"]})
        );
        let params = Params::from([("id".into(), id.to_string())]);
        let patch = json!({"rating":null,"isRewatch":false,"version":2,"liked":true});
        let Some(Change::Edit(_, data)) =
            prepare("watching.editLog", &params, patch.as_object().unwrap(), "")
        else {
            panic!()
        };
        assert_eq!(
            data,
            json!({"rating":null,"rewatch":false,"expectedVersion":2})
        );
    }

    #[test]
    fn incomplete_or_invalid_fields_never_reach_a_private_writer() {
        let params = Params::from([("id".into(), Uuid::new_v4().to_string())]);
        for patch in [
            json!({"rating":3.25}),
            json!({"rating":0}),
            json!({"rating":5.5}),
            json!({"version":1}),
            json!({"tags":[" "]}),
            json!({"tags":null}),
            json!({"tags":["🦀".repeat(21)]}),
            json!({"watchedOn":"2026-02-29"}),
            json!({"rating":1,"seasonNumber":null}),
            json!({"rewatch":true}),
        ] {
            assert!(
                prepare("watching.editLog", &params, patch.as_object().unwrap(), "").is_none(),
                "{patch}"
            );
        }
        let missing_day = json!({"id":Uuid::new_v4(),"titleId":Uuid::new_v4()});
        assert!(
            prepare(
                "watching.log",
                &params,
                missing_day.as_object().unwrap(),
                ""
            )
            .is_none()
        );
        for version in ["", "0", "01", "1000000000", "+1", "-1"] {
            assert!(delete_version(&format!("version={version}")).is_none());
        }
        assert_eq!(
            delete_version("version=%32&version=4"),
            Some(json!({"expectedVersion":2}))
        );
    }

    #[tokio::test]
    async fn delete_requires_a_confirmed_receipt_and_marks_replays() {
        let reader = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        reader.close().await;
        let user = User {
            id: "reader".into(),
        };
        for (receipt, expected) in [
            (
                json!({"status":204,"replayed":true,"result":null}),
                StatusCode::NO_CONTENT,
            ),
            (
                json!({"status":200,"replayed":true,"result":null}),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (
                json!({"status":204,"result":null}),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let res = present(
                &reader,
                &user,
                Json(receipt).into_response(),
                None,
                StatusCode::NO_CONTENT,
                false,
            )
            .await;
            assert_eq!(res.status(), expected);
            assert_eq!(
                res.headers().contains_key("idempotency-replayed"),
                expected == StatusCode::NO_CONTENT
            );
        }
    }
}
