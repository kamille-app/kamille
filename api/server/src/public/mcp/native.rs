//! Stateless HTTP transport. Validate the entire batch and its budget before
//! running any operation. Never retry a partially dispatched batch.
mod food;
mod measurements;
mod private_log;
mod schema;
mod tasks;
mod watch;
mod whoop;
mod workouts;
use super::*;
use crate::database::{BUSY, state};
use kamille_platform::{catalogue::Catalogue, zones};
use std::sync::LazyLock;
static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("catalog.json")).unwrap());
const VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];
type Reply = Result<Response, Response>;

struct Account {
    id: String,
    write: bool,
    bowel: bool,
    profile: Value,
}

impl Account {
    async fn load(db: &PgPool, hash: &str, full: bool) -> Result<Self, Response> {
        let mut data = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_connector_access($1,$2)",
        )
        .bind(hash)
        .bind(full)
        .persistent(*crate::database::PREPARE)
        .fetch_one(db)
        .await
        .map_err(|e| match state(&e).as_deref() {
            Some(BUSY) => busy(),
            _ => internal(),
        })?
        .ok_or_else(|| unauthorized(true))?;
        Ok(Self {
            id: data["user"].as_str().ok_or_else(internal)?.into(),
            write: data["write"] == true,
            bowel: data["bowel"] == true,
            profile: data["profile"].take(),
        })
    }
    fn tools(&self) -> impl Iterator<Item = &'static Value> + '_ {
        CATALOG["tools"].as_array().unwrap().iter().filter(|t| {
            (self.write || t["annotations"]["readOnlyHint"] == true)
                && (self.bowel || !CATALOG["hidden"].as_array().unwrap().contains(&t["name"]))
        })
    }
    fn charge(&self, limits: &Mutex<PreAuth>, cost: u8) -> Result<(), Response> {
        if cost > 0
            && let Some(wait) =
                limits
                    .lock()
                    .unwrap()
                    .accounts
                    .take(self.id.clone(), Instant::now(), 120, cost)
        {
            return Err(limited(wait));
        }
        Ok(())
    }
}
fn oversized(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.len() > 200 || a.iter().any(oversized),
        Value::Object(o) => o.values().any(oversized),
        _ => false,
    }
}
fn valid(v: &Value) -> bool {
    if v["jsonrpc"] != "2.0" {
        return false;
    }
    if let Some(id) = v.get("id")
        && !(id.is_string() || id.is_i64() || id.is_u64())
    {
        return false;
    }
    if v["method"].is_string() {
        return v.get("params").is_none_or(Value::is_object);
    }
    v.get("id").is_some()
        && (v["result"].is_object()
            || (v["error"]["code"].is_i64() && v["error"]["message"].is_string()))
}

pub(super) async fn serve(
    reader: Option<&PgPool>,
    db: &PgPool,
    limits: &Mutex<PreAuth>,
    req: Request,
    hash: &str,
) -> Reply {
    let before = Account::load(db, hash, false).await?;
    if req.method() != Method::POST {
        let mut res = error(
            StatusCode::METHOD_NOT_ALLOWED,
            -32000,
            "Method not allowed.",
        );
        res.headers_mut()
            .insert(header::ALLOW, "POST".parse().unwrap());
        return Err(res);
    }
    before.charge(limits, 1)?;
    let catalogue = req.extensions().get::<Catalogue>().cloned();
    let data = dispatch_data(req, hash).await?;
    let account = Account::load(db, hash, true).await?;
    if account.id != before.id {
        return Err(unauthorized(true));
    }
    let bytes = STANDARD
        .decode(data["message"].as_str().ok_or_else(internal)?)
        .map_err(|_| internal())?;
    let parsed = serde_json::from_slice::<Value>(&bytes);
    let bad = |code, msg| error(StatusCode::BAD_REQUEST, code, msg);
    if let Ok(body) = &parsed {
        if oversized(body) {
            return Err(error(
                StatusCode::PAYLOAD_TOO_LARGE,
                -32000,
                "Payload Too Large: Request body must not contain an array of more than 200 items",
            ));
        }
        if let Some(batch) = body.as_array() {
            if batch.len() > 100 {
                return Err(bad(
                    -32600,
                    "Invalid Request: Batch must not exceed 100 messages",
                ));
            }
            account.charge(limits, batch.len().saturating_sub(1) as u8)?;
        }
    }
    if !data["accept"]
        .as_str()
        .is_some_and(|s| s.contains("application/json") && s.contains("text/event-stream"))
    {
        return Err(error(
            StatusCode::NOT_ACCEPTABLE,
            -32000,
            "Not Acceptable: Client must accept both application/json and text/event-stream",
        ));
    }
    if !data["contentType"]
        .as_str()
        .is_some_and(|s| s.contains("application/json"))
    {
        return Err(error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            -32000,
            "Unsupported Media Type: Content-Type must be application/json",
        ));
    }
    let body = parsed.map_err(|_| bad(-32700, "Parse error: Invalid JSON"))?;
    let messages = body
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(&body));
    if !crate::public::input::storable(&body) || !messages.iter().all(valid) {
        return Err(bad(-32700, "Parse error: Invalid JSON-RPC message"));
    }
    if messages.iter().any(|m| m["method"] == "initialize") {
        if messages.len() != 1 {
            return Err(bad(
                -32600,
                "Invalid Request: Only one initialization request is allowed",
            ));
        }
    } else if let Some(version) = data["protocolVersion"].as_str()
        && !VERSIONS.contains(&version)
    {
        return Err(bad(-32000, "Bad Request: Unsupported protocol version"));
    }

    let mut answers = Vec::new();
    for m in messages {
        if m.get("id").is_none() || !m["method"].is_string() {
            continue;
        }
        answers.push(answer(reader, db, hash, &account, catalogue.as_ref(), m).await);
    }
    Ok(match answers.len() {
        0 => StatusCode::ACCEPTED.into_response(),
        1 => Json(answers.pop().unwrap()).into_response(),
        _ => Json(answers).into_response(),
    })
}

fn refused(message: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":message}]})
}
/// The refusal of a database function, in its words. Each has its own for a
/// reused ID, and none of them says how to repeat a call.
fn reported(message: &str) -> Value {
    let reused = message.starts_with("Request ID already used")
        || message == "Send a new clientRequestId for a different entry.";
    refused(if reused {
        crate::public::contract::REUSED_ID
    } else {
        message
    })
}

async fn answer(
    reader: Option<&PgPool>,
    db: &PgPool,
    hash: &str,
    account: &Account,
    catalogue: Option<&Catalogue>,
    m: &Value,
) -> Value {
    let p = &m["params"];
    let fail = |code, message: &str| json!({"jsonrpc":"2.0","id":m["id"],"error":{"code":code,"message":message}});
    let result = match m["method"].as_str() {
        Some("initialize") => {
            let Some(version) = p["protocolVersion"].as_str() else {
                return fail(-32602, "Invalid initialization parameters");
            };
            if !p["capabilities"].is_object()
                || !p["clientInfo"]["name"].is_string()
                || !p["clientInfo"]["version"].is_string()
            {
                return fail(-32602, "Invalid initialization parameters");
            }
            json!({"protocolVersion":if VERSIONS.contains(&version){version}else{VERSIONS[0]},
             "capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"kamille","version":"1.0.0"},
             "instructions":CATALOG[if account.bowel{"instructions"}else{"standard"}]})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":account.tools().collect::<Vec<_>>()}),
        Some("tools/call") => {
            let Some(def) = account.tools().find(|t| t["name"] == p["name"]) else {
                return fail(-32602, "Tool not found");
            };
            let empty = json!({});
            let args = p.get("arguments").unwrap_or(&empty);
            if !args.is_object() {
                return fail(-32602, "Invalid arguments");
            }
            if let Some(args) = schema::input(&def["inputSchema"], args) {
                let out = match p["name"].as_str() {
                    Some("whoami") => whoami(&account.profile),
                    Some(name @ ("list_measurements" | "log_measurements")) => {
                        measurements::run(db, hash, account, name, args).await
                    }
                    Some("list_whoop_days" | "get_whoop_day") => {
                        whoop::run(db, hash, account, args).await
                    }
                    Some(name) if food::handles(name) => {
                        let Some(reader) = reader else {
                            return fail(-32603, "Internal error");
                        };
                        food::run(reader, db, &account.id, hash, name, args)
                            .await
                            .unwrap_or_else(|e| e)
                    }
                    Some(name) if watch::handles(name) => {
                        let Some(reader) = reader else {
                            return fail(-32603, "Internal error");
                        };
                        watch::run(reader, db, catalogue, &account.id, hash, name, args)
                            .await
                            .unwrap_or_else(|e| e)
                    }
                    Some(name) if workouts::handles(name) => {
                        workouts::run(db, hash, account, name, args)
                            .await
                            .unwrap_or_else(|e| e)
                    }
                    Some(name) if tasks::handles(name) => {
                        let Some(reader) = reader else {
                            return fail(-32603, "Internal error");
                        };
                        tasks::run(reader, db, &account.id, name, args)
                            .await
                            .unwrap_or_else(|r| r)
                    }
                    Some(name) if CATALOG["hidden"].as_array().unwrap().contains(&p["name"]) => {
                        private_log::run(db, hash, name, args).await
                    }
                    _ => return fail(-32601, "Method not found"),
                };
                if p["name"] != "request_food_photo_upload"
                    && out["isError"] != true
                    && def["annotations"]["readOnlyHint"] != true
                {
                    crate::public::streak::remember(db, &account.id).await;
                }
                out
            } else {
                refused("Invalid tool arguments. Check the required fields and value ranges.")
            }
        }
        _ => return fail(-32601, "Method not found"),
    };
    json!({"jsonrpc":"2.0","id":m["id"],"result":result})
}
fn content(text: &str) -> String {
    let id = hex::encode(&uuid::Uuid::new_v4().as_bytes()[..6]);
    let text = text.replace(['⟦', '〚'], "[").replace(['⟧', '〛'], "]");
    format!("⟦content {id}⟧\n{text}\n⟦/content {id}⟧")
}
fn tool(summary: String, data: &Value) -> Value {
    json!({"content":[{"type":"text","text":format!("{summary}\nData:\n{}",content(&data.to_string()))}]})
}
fn whoami(data: &Value) -> Value {
    let field = |k: &str| data[k].as_str().unwrap_or_default();
    let handle = data["username"]
        .as_str()
        .map(|s| format!("@{s}"))
        .unwrap_or_else(|| "no username".into());
    tool(
        format!(
            "{} ({handle}). Profile is {}. {} {}. Units: {}, {}.",
            field("displayName"),
            field("profileVisibility"),
            data["friends"],
            if data["friends"] == 1 {
                "friend"
            } else {
                "friends"
            },
            field("weightUnit"),
            field("distanceUnit")
        ),
        data,
    )
}

// Compute offsets for each instant, including lists spanning DST changes.
// On a lookup failure retain the original ISO values. A successful mutation
// must still be returned to the caller.
async fn localize(db: &PgPool, zone: &str, data: &mut Value) {
    fn collect<'a>(
        data: &'a mut Value,
        out: &mut Vec<(&'a mut Value, chrono::DateTime<chrono::Utc>)>,
    ) {
        match data {
            Value::Array(items) => {
                for v in items {
                    collect(v, out)
                }
            }
            Value::Object(map) => {
                for (key, v) in map {
                    if matches!(
                        key.as_str(),
                        "completedAt"
                            | "postedAt"
                            | "startTime"
                            | "endTime"
                            | "lastSyncedAt"
                            | "lastWorkoutAt"
                            | "from"
                            | "to"
                    ) {
                        if let Ok(at) = v.as_str().unwrap_or_default().parse() {
                            out.push((v, at))
                        }
                    } else {
                        collect(v, out)
                    }
                }
            }
            _ => {}
        }
    }
    let mut fields = vec![];
    collect(data, &mut fields);
    if fields.is_empty() {
        return;
    }
    let Ok(Some(zone)) = zones::zone_name(db, zone).await else {
        return;
    };
    let Ok(offsets)=sqlx::query_scalar::<_,i32>("SELECT extract(epoch FROM (ts AT TIME ZONE $1) - (ts AT TIME ZONE 'UTC'))::int FROM unnest($2::timestamptz[]) WITH ORDINALITY AS t(ts,i) ORDER BY i")
    .bind(zone).bind(fields.iter().map(|(_,at)|*at).collect::<Vec<_>>()).persistent(*crate::database::PREPARE).fetch_all(db).await else {return};
    for ((v, at), seconds) in fields.into_iter().zip(offsets) {
        if let Some(offset) = chrono::FixedOffset::east_opt(seconds) {
            *v = json!(
                at.with_timezone(&offset)
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_id_is_refused_in_one_way() {
        for message in [
            "Request ID already used for another check-in.",
            "Request ID already used for another activity.",
            "Request ID already used for a different watch change.",
            "Send a new clientRequestId for a different entry.",
        ] {
            let told = reported(message);
            assert_eq!(told, refused(crate::public::contract::REUSED_ID));
        }
        let other = "Title not found.";
        assert_eq!(reported(other), refused(other));
    }
}
