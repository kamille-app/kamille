use super::*;

pub(super) async fn run(db: &PgPool, hash: &str, name: &str, mut args: Value) -> Value {
    let action = name.split_once('_').unwrap().0;
    for k in ["time", "note", "clientRequestId"] {
        if let Some(s) = args[k].as_str() {
            let text = s.trim();
            if text.is_empty() && k != "note" {
                return refused("A time or request ID cannot be blank.");
            }
            args[k] = if text.is_empty() {
                Value::Null
            } else {
                json!(text)
            };
        }
    }
    if action == "log" {
        let values = json!([args["time"], args["bristolType"], args["note"]]);
        args["hash"] = json!(hex::encode(Sha256::digest(values.to_string())));
    }
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_connector_private_log($1,$2,$3)")
            .bind(hash)
            .bind(action)
            .bind(args)
            .persistent(*crate::database::PREPARE)
            .fetch_one(db)
            .await;
    let result = match result {
        Ok(v) => v,
        Err(e) => {
            return refused(
                match e.as_database_error().and_then(|d| d.code()).as_deref() {
                    Some("K0011") => {
                        "Send time with a UTC offset because the account has no saved time zone."
                    }
                    Some("K0012") => {
                        "That local time does not exist because the clocks moved forward."
                    }
                    Some("22023" | "22007" | "22008" | "22009") => {
                        "Check the date, time and request ID."
                    }
                    _ => "Could not process the entry.",
                },
            );
        }
    };
    if let Some(message) = result["error"].as_str() {
        return reported(message);
    }
    let summary = match action {
        "delete" => format!(
            "Deleted the entry with id {}.",
            result["entryId"].as_str().unwrap_or_default()
        ),
        "list" => format!(
            "{} entries from {} to {} ({}), newest first.",
            result["total"],
            result["from"].as_str().unwrap_or_default(),
            result["to"].as_str().unwrap_or_default(),
            result["timeZone"].as_str().unwrap_or_default()
        ),
        _ => {
            let verb = if result["replayed"] == true {
                "Already logged"
            } else if action == "log" {
                "Logged"
            } else {
                "Updated"
            };
            let e = &result["entry"];
            format!(
                "{verb} {} {} ({}). Id {}.",
                e["localDate"].as_str().unwrap_or_default(),
                e["localTime"].as_str().unwrap_or_default(),
                result["timeZone"].as_str().unwrap_or_default(),
                e["id"].as_str().unwrap_or_default()
            )
        }
    };
    tool(summary, &result)
}
