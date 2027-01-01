use super::{Repeat, Writer, bootstrap::Account, input::Input};
use crate::{ApiError, User, database::PREPARE, js_trim};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post, put},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/account/delete", get(deletion_info).post(erase))
        .route("/api/profile/get-picture", get(crate::file_reads::picture))
        .route("/api/settings/notifications", get(notifications))
        .route("/api/settings/timezone", put(timezone))
        .route("/api/settings/social", post(social))
        .route("/api/profile/update", post(profile))
        .route(
            "/api/profile/get-accounts",
            get(crate::account_links::accounts),
        )
        .route("/api/oauth/grants", get(crate::account_links::grants))
}

fn invalid(message: &'static str) -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, message)
}
fn bad() -> ApiError {
    invalid("Invalid request data")
}
type Reply = Result<Json<Value>, ApiError>;

async fn save(writer: &Writer, user: &User, kind: &str, data: Value) -> Result<Value, ApiError> {
    let pool = writer.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Settings unavailable",
    ))?;
    let cmd = match kind {
        "profile" => sqlx::query_scalar("SELECT public.kamille_api_profile_names($1,$2,$3)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(data),
        _ => {
            let query = if kind == "notifications" || data["website"].is_string() {
                "SELECT public.kamille_api_direct_settings($1,$2,$3,$4)"
            } else {
                "SELECT public.kamille_api_write_settings($1,$2,$3,$4,NULL,NULL)"
            };
            sqlx::query_scalar(query)
                .bind(&user.id)
                .bind(Uuid::new_v4())
                .bind(kind)
                .bind(data)
        }
    };
    let reply: Value = cmd
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        // One statement, which sets the same values when it is repeated.
        .map_err(|e| ApiError::database(e, "Could not save settings").repeat(Repeat::Safe))?;
    match reply["code"].as_str() {
        Some("taken") => Err(invalid("Username is already taken")),
        Some("unexecuted") => Err(invalid("Unknown time zone")),
        Some(_) => Err(ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not save settings",
        )),
        None => Ok(reply),
    }
}

async fn notifications(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Account(account)): Extension<Account>,
    Extension(writer): Extension<Writer>,
) -> Reply {
    let read = || async {
        sqlx::query_scalar::<_,Value>("SELECT coalesce(preferences->'notifications','{}'::jsonb) FROM public.user_preferences WHERE user_id=$1")
        .bind(&user.id).persistent(*PREPARE).fetch_optional(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch notification preferences").repeat(Repeat::Safe))
    };
    let stored = if let Some(value) = read().await? {
        value
    } else {
        save(&writer, &user, "notifications", json!({})).await?;
        read().await?.unwrap_or_default()
    };
    let mut reply = crate::notice_settings::preferences(&stored);
    let email = account["email"].as_str().ok_or_else(bad)?;
    reply["account"] = json!({"email":email,"emailVerified":account["emailVerified"]==true});
    let trouble = &stored["summaryTrouble"];
    if let Some(address) = trouble["address"].as_str()
        && address == hex::encode(Sha256::digest(js_trim(email).to_lowercase().as_bytes()))
    {
        reply["summaryTrouble"] = json!(if trouble["stopped"] == true {
            "stopped"
        } else {
            "failing"
        });
    }
    Ok(Json(reply))
}

async fn timezone(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    input: Input<false>,
) -> Reply {
    let zone = input
        .fields
        .get("timeZone")
        .and_then(Value::as_str)
        .filter(|s| s.encode_utf16().count() <= 64)
        .ok_or_else(bad)?;
    let zone = js_trim(zone);
    let unknown = || invalid("Unknown time zone");
    if zone.is_empty()
        || !zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+-/".contains(&b))
    {
        return Err(unknown());
    }
    let canonical=match zone.to_ascii_uppercase().as_str(){
        "GMT"|"UTC"|"ETC/UTC"|"ETC/GMT"|"UCT"|"ETC/UCT"|"ZULU"|"UNIVERSAL"=>"UTC".to_owned(),
        _=>sqlx::query_scalar::<_,String>("SELECT name FROM pg_catalog.pg_timezone_names
            WHERE lower(name)=lower($1) AND name LIKE '%/%' AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%' LIMIT 1")
            .bind(zone).persistent(*PREPARE).fetch_optional(&pool).await.map_err(|e|ApiError::database(e,"Failed to save time zone").repeat(Repeat::Safe))?.ok_or_else(unknown)?
    };
    save(&writer, &user, "timezone", json!({"timeZone":canonical}))
        .await
        .map(Json)
}

async fn social(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    input: Input<false>,
) -> Reply {
    let fields = input.fields;
    let visibility = fields
        .get("profile_visibility")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "public" | "private"))
        .ok_or_else(bad)?;
    let optional = |key: &str, max: usize| match fields.get(key) {
        Some(Value::String(s)) if s.encode_utf16().count() <= max => {
            Ok((!s.is_empty()).then_some(s.as_str()))
        }
        None | Some(Value::Null) => Ok(None),
        _ => Err(bad()),
    };
    // The spaces around it don't count, as in the app.
    let website = optional("website", usize::MAX)?
        .map(js_trim)
        .filter(|s| !s.is_empty());
    if website.is_some_and(|s| s.encode_utf16().count() > 2048) {
        return Err(bad());
    }
    if website.is_some_and(|s| {
        !(s.starts_with("http://") || s.starts_with("https://")) || url::Url::parse(s).is_err()
    }) {
        return Err(invalid("Validation error"));
    }
    save(&writer,&user,"social",json!({"profileVisibility":visibility,"bio":optional("bio",500)?,"location":optional("location",100)?,"website":website})).await.map(Json)
}

async fn profile(
    Extension(user): Extension<User>,
    Extension(Account(mut current)): Extension<Account>,
    Extension(writer): Extension<Writer>,
    input: Input<false>,
) -> Reply {
    let field = |key: &str| {
        input
            .fields
            .get(key)
            .map(|v| v.as_str().map(js_trim).ok_or_else(bad))
            .transpose()
    };
    let mut data = json!({});
    if let Some(raw) = field("username")? {
        let name = raw.trim_start_matches('@').to_lowercase();
        if !name.is_empty() {
            if name.encode_utf16().count() < 3 {
                return Err(invalid("Username must be at least 3 characters"));
            }
            if name.encode_utf16().count() > 30 {
                return Err(invalid("Username must be at most 30 characters"));
            }
            if !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            {
                return Err(invalid(
                    "Username can only contain lowercase letters, numbers, hyphens, and underscores",
                ));
            }
        }
        data["username"] = json!((!name.is_empty()).then_some(name));
    }
    let (first, last) = (field("firstName")?, field("lastName")?);
    if first.is_some() || last.is_some() {
        let current_first = current["firstName"].as_str().unwrap_or_default();
        let current_last = current["lastName"].as_str().unwrap_or_default();
        let (shown_first, shown_last) = if current_first.is_empty() && current_last.is_empty() {
            let mut words = current["name"]
                .as_str()
                .unwrap_or_default()
                .split_whitespace();
            (
                words.next().unwrap_or_default(),
                words.collect::<Vec<_>>().join(" "),
            )
        } else {
            (current_first, current_last.to_owned())
        };
        let first = first.unwrap_or(shown_first);
        let last = last.unwrap_or(&shown_last);
        if first.is_empty() {
            if first != current_first || last != current_last {
                return Err(invalid("Enter your first name."));
            }
        } else if first != current_first || last != current_last {
            if first.encode_utf16().count() > 100 {
                return Err(invalid("First name must be at most 100 characters"));
            }
            if last.encode_utf16().count() > 100 {
                return Err(invalid("Last name must be at most 100 characters"));
            }
            data["firstName"] = json!(first);
            data["lastName"] = json!((!last.is_empty()).then_some(last));
            current["name"] = json!(format!("{first} {last}").trim());
        }
    }
    let changes = data.as_object().unwrap();
    if !changes.is_empty() {
        save(&writer, &user, "profile", data.clone()).await?;
    }
    let fields = current.as_object_mut().ok_or_else(bad)?;
    fields.extend(changes.clone());
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "id" | "name" | "firstName" | "lastName" | "username" | "email" | "image"
        )
    });
    Ok(Json(json!({"user":current})))
}

async fn deletion_info(
    axum::extract::State(pool): axum::extract::State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Account(me)): Extension<Account>,
    Extension(sign): Extension<super::SignIn>,
) -> Reply {
    let (pw,providers,last):(Option<bool>,Vec<String>,bool)= sqlx::query_as("SELECT has_password, providers, last_admin FROM public.kamille_api_deletion_status WHERE user_id=$1")
        .bind(&user.id).persistent(*PREPARE).fetch_one(&pool).await.map_err(|e|ApiError::database(e,"Could not load account information.").repeat(Repeat::Safe))?;
    let unavail = || {
        ApiError::Web(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not load account information.",
        )
    };
    let until = chrono::DateTime::from_timestamp_millis(sign.until()).ok_or_else(unavail)?;
    let confirm = me["username"]
        .as_str()
        .filter(|v| !v.is_empty())
        .or_else(|| me["email"].as_str())
        .ok_or_else(unavail)?;
    Ok(Json(
        json!({"username":me["username"],"confirmText":confirm,
        "proof":if pw.ok_or_else(unavail)? {"password"}else{"recent_sign_in"},
        "recentSignIn":until>chrono::Utc::now(),"recentSignInUntil":until.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
        "providers":providers,"lastAdmin":last}),
    ))
}

async fn erase(
    Extension(identity): Extension<std::sync::Arc<super::Identity>>,
    Extension(user): Extension<User>,
    Extension(Account(me)): Extension<Account>,
    Extension(sign): Extension<super::SignIn>,
    Extension(limits): Extension<std::sync::Arc<super::Limits>>,
    headers: axum::http::HeaderMap,
    body: Result<Input<false>, axum::response::Response>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if let Some(wait) = limits.hit(super::Bucket::Erasure(user.id.clone())) {
        return super::Contract::Web.limited(wait);
    }
    let invalid = || {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code":"invalid_request","error":"Invalid request"})),
        )
            .into_response()
    };
    let Ok(body) = body else { return invalid() };
    let Some(name) = body
        .fields
        .get("confirmUsername")
        .and_then(Value::as_str)
        .filter(|v| v.encode_utf16().count() <= 200)
    else {
        return invalid();
    };
    let password = match body.fields.get("password") {
        None => "",
        Some(Value::String(p)) if p.encode_utf16().count() <= 1024 => p.as_str(),
        _ => return invalid(),
    };
    let username = me["username"].as_str().filter(|s| !s.is_empty());
    let Some(expected) = username.or_else(|| me["email"].as_str()) else {
        return invalid();
    };
    let typed = js_trim(name);
    if typed.strip_prefix('@').unwrap_or(typed).to_lowercase() != expected.to_lowercase() {
        let message = if username.is_some() {
            "Type your username exactly as shown to confirm."
        } else {
            "Type your email address exactly as shown to confirm."
        };
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"code":"confirm_mismatch","error":message})),
        )
            .into_response();
    }
    identity.erase_self(headers,&user.id,sign.id(),expected,password).await.unwrap_or_else(|e| match e {
        // The deletion has not begun.
        super::CheckError::Busy => super::Contract::Web.busy(Repeat::Safe),
        _ => (StatusCode::SERVICE_UNAVAILABLE,Json(json!({"code":"unavailable","error":"Could not check your account. Please try again."}))).into_response(),
    })
}
