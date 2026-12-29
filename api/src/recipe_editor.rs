//! The gateway parses free-form ingredient quantities. The database owns
//! access checks, nutrition snapshots, food versioning and log order. The app
//! sends the same drafts with its key, an ID of its own for something new, and
//! the version an edit was made from.
use crate::{
    database::PREPARE, mutations::mobile_key, nutrition::js_trim, parse_uuid, water::calendar_date,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post, put},
};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Number, Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

pub(crate) const MAX_BODY: usize = 1_048_576;
const WEB: &str = "/api/recipes";
const APP: &str = "/api/v1/nutrition/recipes";

/// Whether a signed request may carry a whole recipe.
pub(crate) fn whole(method: &Method, path: &str) -> bool {
    [WEB, APP].iter().any(|base| match path.strip_prefix(base) {
        Some("") => *method == Method::POST,
        Some(rest) => {
            *method == Method::PUT && rest.strip_prefix('/').and_then(parse_uuid).is_some()
        }
        None => false,
    })
}

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes", post(write))
        .route("/api/recipes/{id}", put(write))
        .route("/api/recipes/{id}", patch(write))
        .route("/api/recipes/{id}/copy", post(write))
        .route("/api/recipes/{id}/log", post(write))
        .route("/api/v1/nutrition/recipes", post(write_app))
        .route("/api/v1/nutrition/recipes/{id}", put(write_app))
        .route("/api/v1/nutrition/recipes/{id}", patch(write_app))
        .route("/api/v1/nutrition/recipes/{id}/copy", post(write_app))
        .route("/api/v1/nutrition/recipes/{id}/log", post(write_app))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Recipe {
    name: String,
    description: Option<String>,
    source_url: Option<String>,
    prep_minutes: Option<u32>,
    cook_minutes: Option<u32>,
    servings: u32,
    cooked_weight_g: Option<Number>,
    steps: Vec<String>,
    visibility: Option<String>,
    ingredients: Vec<Ingredient>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ingredient {
    text: String,
    amount: Option<String>,
    amount_max: Option<String>,
    unit: Option<String>,
    name: String,
    written_grams: Option<Number>,
    #[serde(rename = "match")]
    matched: Option<Match>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Match {
    food_id: Option<String>,
    food_name: String,
    food_source: Option<String>,
    per100g: Macros,
    grams: Number,
    grams_source: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Macros {
    calories_kcal: Number,
    protein_g: Number,
    carbs_g: Number,
    fat_g: Number,
    fiber_g: Number,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Log {
    unit: String,
    amount: Number,
    local_date: String,
    logged_hour: u32,
    logged_minute: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sharing {
    visibility: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct App<T> {
    data: T,
    key: String,
    hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated_at: Option<String>,
}

fn text(s: &str, limit: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && js_trim(s) == s && s.encode_utf16().count() <= limit
}
fn visibility(s: &str) -> bool {
    matches!(s, "private" | "followers")
}
fn amount(s: &str) -> bool {
    let Some((whole, frac)) = s.split_once('.') else {
        return false;
    };
    !whole.is_empty()
        && frac.len() == 3
        && whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
}
impl Ingredient {
    fn valid(&self) -> bool {
        if !text(&self.text, 300)
            || self.name.contains('\0')
            || self.name.encode_utf16().count() > 300
            || self.unit.as_deref().is_some_and(|s| !text(s, 40))
            || !self.amount.as_deref().is_none_or(amount)
            || !self.amount_max.as_deref().is_none_or(amount)
        {
            return false;
        }
        let Some(m) = &self.matched else {
            return self
                .written_grams
                .as_ref()
                .is_none_or(|g| g.as_f64().is_some_and(|v| v >= 0.0));
        };
        let p = &m.per100g;
        self.written_grams.is_none()
            && m.food_id.as_deref().is_none_or(|s| parse_uuid(s).is_some())
            && text(&m.food_name, 200)
            && matches!(
                m.food_source.as_deref(),
                None | Some("usda" | "open_food_facts" | "custom" | "recipe")
            )
            && matches!(
                m.grams_source.as_str(),
                "weight" | "estimate" | "manual" | "serving"
            )
            && m.grams.as_f64().is_some_and(|v| v > 0.0 && v <= 50_000.0)
            && p.calories_kcal
                .as_f64()
                .is_some_and(|v| (0.0..=1000.0).contains(&v))
            && [&p.protein_g, &p.carbs_g, &p.fat_g, &p.fiber_g]
                .iter()
                .all(|n| n.as_f64().is_some_and(|v| (0.0..=100.0).contains(&v)))
    }
}

impl Recipe {
    fn valid(&self) -> bool {
        text(&self.name, 200)
            && self.description.as_deref().is_none_or(|s| text(s, 300))
            && self.source_url.as_deref().is_none_or(|s| {
                text(s, 2000)
                    && matches!(
                        s.split_once(':')
                            .map(|(protocol, _)| protocol.to_ascii_lowercase())
                            .as_deref(),
                        Some("http" | "https")
                    )
            })
            && self.visibility.as_deref().is_none_or(visibility)
            && self.prep_minutes.is_none_or(|m| m <= 10080)
            && self.cook_minutes.is_none_or(|m| m <= 10080)
            && (1..=100).contains(&self.servings)
            && self
                .cooked_weight_g
                .as_ref()
                .is_none_or(|n| n.as_f64().is_some_and(|v| v > 0.0 && v <= 100_000.0))
            && self.steps.len() <= 100
            && self.steps.iter().all(|s| text(s, 4000))
            && self.ingredients.len() <= 100
            && self.ingredients.iter().all(Ingredient::valid)
    }
}
impl Log {
    fn valid(&self) -> bool {
        calendar_date(&[("date".into(), self.local_date.clone())]).is_some()
            && self.logged_hour <= 23
            && self.logged_minute <= 59
            && matches!(self.unit.as_str(), "grams" | "servings")
            && self.amount.as_f64().is_some_and(|v| v > 0.0)
    }
}

// Serde accepts positional arrays and fills missing nullable fields.
// A replacement must explicitly supply every field, including nulls.
fn exact<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<(T, Value)> {
    let parsed: T = serde_json::from_slice(bytes).ok()?;
    let value = serde_json::to_value(&parsed).ok()?;
    (value == serde_json::from_slice::<Value>(bytes).ok()?).then_some((parsed, value))
}

/// The action and recipe that a signed path under one of the two bases names.
fn target(method: &Method, base: &str, uri: &Uri) -> Option<(&'static str, Option<Uuid>)> {
    let rest = uri.path().strip_prefix(base)?;
    if rest.is_empty() {
        return (*method == Method::POST).then_some(("create", None));
    }
    let rest = rest.strip_prefix('/')?;
    let (token, suffix) = rest
        .split_once('/')
        .map_or((rest, None), |(s, t)| (s, Some(t)));
    let action = match (method, suffix) {
        (&Method::PUT, None) => "update",
        (&Method::PATCH, None) => "visibility",
        (&Method::POST, Some("copy")) => "copy",
        (&Method::POST, Some("log")) => "log",
        _ => return None,
    };
    Some((action, Some(parse_uuid(token)?)))
}

type Command = (&'static str, Option<Uuid>, Value);
fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<Command> {
    let (action, id) = target(method, WEB, uri)?;
    let data = match action {
        "create" | "update" => exact::<Recipe>(bytes).filter(|(r, _)| r.valid())?.1,
        "visibility" => {
            exact::<Sharing>(bytes)
                .filter(|(s, _)| visibility(&s.visibility))?
                .1
        }
        // The website's copy takes no fields of its own.
        "copy" => exact::<Empty>(bytes)?.1,
        _ => exact::<Log>(bytes).filter(|(l, _)| l.valid())?.1,
    };
    Some((action, id, data))
}

#[derive(Debug, PartialEq)]
struct AppCommand {
    action: &'static str,
    recipe: Option<Uuid>,
    new_id: Option<Uuid>,
    expected: Option<NaiveDateTime>,
    data: Value,
    key: Uuid,
    hash: String,
}

fn app_command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<AppCommand> {
    fn read<T: DeserializeOwned + Serialize>(
        bytes: &[u8],
        valid: impl Fn(&T) -> bool,
    ) -> Option<(App<T>, Value)> {
        let (app, mut value) = exact::<App<T>>(bytes)?;
        let data = value.get_mut("data")?.take();
        valid(&app.data).then_some((app, data))
    }
    // An edit cannot say who sees the recipe: that leaves the version as it is.
    let edit = |r: &Recipe| r.valid() && r.visibility.is_none();
    let (action, recipe) = target(method, APP, uri)?;
    let (key, hash, id, updated_at, data) = match action {
        "create" => read(bytes, Recipe::valid).map(parts),
        "update" => read(bytes, edit).map(parts),
        "visibility" => read(bytes, |s: &Sharing| visibility(&s.visibility)).map(parts),
        "copy" => read(bytes, |_: &Empty| true).map(parts),
        _ => read(bytes, Log::valid).map(parts),
    }?;
    let new_id = match id {
        Some(raw) => Some(
            parse_uuid(&raw)
                .filter(|id| id.get_version() == Some(Version::Random) && id.to_string() == raw)?,
        ),
        None => None,
    };
    let expected = match updated_at {
        Some(raw) => {
            let at = raw.parse::<DateTime<Utc>>().ok()?;
            if at.to_rfc3339_opts(SecondsFormat::Millis, true) != raw {
                return None;
            }
            Some(at.naive_utc())
        }
        None => None,
    };
    if new_id.is_some() != matches!(action, "create" | "copy" | "log")
        || expected.is_some() != (action == "update")
    {
        return None;
    }
    Some(AppCommand {
        action,
        recipe,
        new_id,
        expected,
        data,
        key: mobile_key(&key, &hash)?,
        hash,
    })
}

type Parts = (String, String, Option<String>, Option<String>, Value);
fn parts<T>((app, data): (App<T>, Value)) -> Parts {
    (app.key, app.hash, app.id, app.updated_at, data)
}

fn app_receipt(cmd: &AppCommand, value: Value) -> Option<Response> {
    match value["code"].as_str() {
        Some("unexecuted") if value == json!({"code":"unexecuted"}) => {
            return Some(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        }
        Some("not_found") if value == json!({"code":"not_found"}) => {
            return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
        }
        Some("version_conflict")
            if cmd.action == "update" && value == json!({"code":"version_conflict"}) =>
        {
            return Some((StatusCode::CONFLICT, Json(value)).into_response());
        }
        Some(_) => return None,
        None => {}
    }
    let (status, id) = match cmd.new_id {
        Some(id) => (201, Some(id)),
        None => (200, cmd.recipe),
    };
    let replayed = value["replayed"].as_bool()?;
    (value == json!({"status":status,"result":{"id":id},"replayed":replayed}))
        .then(|| Json(value).into_response())
}

fn receipt(action: &str, id: Option<Uuid>, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) && matches!(action, "update" | "copy" | "log") {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    let saved = parse_uuid(value["id"].as_str()?)?;
    if value != json!({"id":saved})
        || (Some(saved) == id) != matches!(action, "update" | "visibility")
    {
        return None;
    }
    Some(Json(value).into_response())
}
fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "recipe editor failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some((action, id, draft)) = command(&method, &uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    // A copy hands back a stored recipe that this editor would not accept.
    let query = if action == "copy" {
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_copy_recipe($1,$2,$3)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(id)
    } else {
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_save_recipe($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(action)
            .bind(id)
            .bind(draft)
    };
    let result = query.persistent(*PREPARE).fetch_one(&mut *tx).await;
    let reply = match result {
        Ok(value) => receipt(action, id, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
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
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

pub(crate) async fn write_app(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some(cmd) = app_command(&method, &uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_mobile_recipe($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(v.user_id)
    .bind(v.operation_id)
    .bind(cmd.action)
    .bind(cmd.recipe)
    .bind(cmd.new_id)
    .bind(cmd.expected)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => app_receipt(&cmd, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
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
    // A handoff keeps the operation claim. Never let Bun continue when the
    // outcome of the commit is unknown.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "ABcdcf18-a12c-470b-a66a-257cbfe79214";

    fn recipe() -> Value {
        json!({
            "name":"Soup", "description":null, "sourceUrl":"https://example.test/soup",
            "prepMinutes":0, "cookMinutes":null, "servings":2, "cookedWeightG":200,
            "visibility":null, "steps":["Stir"],
            "ingredients":[{
                "text":"1 cup peas", "amount":"1.000", "amountMax":null,"name":"peas","unit":"cup",
                "writtenGrams":null, "match":{
                    "foodName":"Peas", "foodSource":"custom", "foodId":ID,
                    "grams":125.625, "gramsSource":"estimate", "per100g":{
                        "caloriesKcal":12.3,"proteinG":1.005,"carbsG":6,"fatG":1,"fiberG":0
                    }
                }
            }]
        })
    }

    #[test]
    fn replacement_requires_exact_bounded_fields() {
        let valid = |v: &Value| {
            command(
                &Method::POST,
                &"/api/recipes".parse().unwrap(),
                v.to_string().as_bytes(),
            )
            .is_some()
        };
        assert!(valid(&recipe()));
        for (path, bad) in [
            ("/visibility", json!("public")),
            ("/sourceUrl", json!("file:///etc/hosts")),
            ("/servings", json!(101)),
            ("/name", json!("🥣".repeat(101))),
            ("/ingredients/0/match/grams", json!(50001)),
            ("/ingredients/0/match/per100g/carbsG", json!(-1)),
            ("/ingredients/0/match/foodId", json!("bad")),
            ("/ingredients/0/amount", json!("1.0")),
            ("/ingredients/0/writtenGrams", json!(1)),
            ("/steps", json!(vec!["a"; 101])),
        ] {
            let mut r = recipe();
            *r.pointer_mut(path).unwrap() = bad;
            assert!(!valid(&r), "{path}");
        }
        for key in ["description", "steps", "ingredients"] {
            let mut r = recipe();
            r.as_object_mut().unwrap().remove(key);
            assert!(!valid(&r));
        }
        let mut r = recipe();
        r["ingredients"][0]["match"]["userId"] = json!("someone");
        assert!(!valid(&r));
    }

    #[test]
    fn canonical_paths_choose_the_action_and_target() {
        let parse = |method: Method, suffix: &str, raw: &str| {
            command(
                &method,
                &format!("/api/recipes/{ID}{suffix}").parse().unwrap(),
                raw.as_bytes(),
            )
        };
        let id = parse_uuid(ID);
        let cmd = parse(Method::PUT, "?id=other", &recipe().to_string()).unwrap();
        assert_eq!((cmd.0, cmd.1), ("update", id));
        assert_eq!(
            parse(Method::POST, "/copy", "{}"),
            Some(("copy", id, json!({})))
        );
        assert!(parse(Method::POST, "/copy", r#"{"photoFileId":null}"#).is_none());
        assert!(parse(Method::POST, "/copy/", "{}").is_none());
        assert!(parse(Method::PATCH, "", r#"{"visibility":"followers"}"#).is_some());
        assert!(
            parse(
                Method::PATCH,
                "",
                r#"{"visibility":"followers","visibility":"private"}"#
            )
            .is_none()
        );
        let log = r#"{"unit":"grams","amount":2.2,"loggedHour":9,"loggedMinute":3,"localDate":"2024-02-29"}"#;
        assert!(parse(Method::POST, "/log", log).is_some());
        assert!(parse(Method::POST, "/log", &log.replace("2024", "2025")).is_none());
        assert!(parse(Method::POST, "/copy", log).is_none());
    }

    #[test]
    fn receipts_must_match_the_command_before_commit() {
        let id = parse_uuid(ID);
        let saved = json!({"id":id});
        assert!(receipt("visibility", id, saved.clone()).is_some());
        assert!(receipt("update", id, json!({"id":Uuid::nil()})).is_none());
        assert!(receipt("copy", id, saved).is_none());
        assert!(receipt("log", id, json!({"code":"unexecuted","id":null})).is_none());
        assert!(receipt("create", None, json!({"code":"unexecuted"})).is_none());
        assert_eq!(
            receipt("copy", id, json!({"code":"unexecuted"}))
                .unwrap()
                .status(),
            204
        );
    }

    const KEY: &str = "FF697A08-2161-409C-B385-EB8BD2B5D294";
    const NEW: &str = "0b8f7f0e-4c3a-4d52-9a57-3c3f0a7a9d11";
    const AT: &str = "2026-12-01T10:11:12.345Z";

    fn app(method: Method, suffix: &str, body: &Value) -> Option<AppCommand> {
        let uri = format!("{APP}{suffix}?id=other").parse().unwrap();
        app_command(&method, &uri, body.to_string().as_bytes())
    }
    fn signed(data: Value, more: Value) -> Value {
        let mut body = json!({"data":data,"key":KEY,"hash":"a9".repeat(32)});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        body
    }

    #[test]
    fn the_app_sends_an_id_for_something_new_and_a_version_for_an_edit() {
        let one = format!("/{ID}");
        let log = json!({"unit":"servings","amount":1.5,"localDate":"2026-12-01","loggedHour":8,"loggedMinute":0});
        let new = json!({"id":NEW});
        let version = json!({"updatedAt":AT});
        for (method, suffix, data, more, action) in [
            (Method::POST, String::new(), recipe(), &new, "create"),
            (Method::PUT, one.clone(), recipe(), &version, "update"),
            (
                Method::PATCH,
                one.clone(),
                json!({"visibility":"private"}),
                &json!({}),
                "visibility",
            ),
            (Method::POST, format!("{one}/copy"), json!({}), &new, "copy"),
            (Method::POST, format!("{one}/log"), log, &new, "log"),
        ] {
            let body = signed(data.clone(), more.clone());
            let cmd = app(method.clone(), &suffix, &body).unwrap();
            assert_eq!(cmd.action, action);
            assert_eq!(cmd.data, data);
            assert_eq!(
                cmd.recipe,
                (action != "create").then(|| parse_uuid(ID).unwrap())
            );
            assert_eq!(cmd.new_id.is_some(), more.get("id").is_some());
            assert_eq!(cmd.expected.is_some(), action == "update");
            assert_eq!(cmd.key, parse_uuid(KEY).unwrap());
            // The website's plain body, another client's fields, and an ID or
            // version that is missing, in the wrong place or not canonical.
            assert!(app(method.clone(), &suffix, &data).is_none(), "{action}");
            for (field, bad) in [
                ("userId", json!("other")),
                ("key", json!("bad")),
                ("hash", json!("A9".repeat(32))),
                ("id", json!(NEW.to_uppercase())),
                ("id", json!("7b99e94a-e9fd-5412-a882-9719e66841ce")),
                ("id", Value::Null),
                ("updatedAt", json!("2026-12-01T10:11:12Z")),
            ] {
                let mut body = body.clone();
                body[field] = bad;
                assert!(
                    app(method.clone(), &suffix, &body).is_none(),
                    "{action} {field}"
                );
            }
            if let Some(field) = more.as_object().unwrap().keys().next() {
                let mut body = body.clone();
                body.as_object_mut().unwrap().remove(field);
                assert!(
                    app(method, &suffix, &body).is_none(),
                    "{action} without {field}"
                );
            }
        }
        let mut shared = recipe();
        shared["visibility"] = json!("followers");
        assert!(app(Method::PUT, &one, &signed(shared.clone(), version)).is_none());
        assert!(app(Method::POST, "", &signed(shared, new)).is_some());
    }

    #[test]
    fn an_app_receipt_names_the_requested_row() {
        let cmd = |action, new_id: Option<&str>| AppCommand {
            action,
            recipe: (action != "create").then(|| parse_uuid(ID).unwrap()),
            new_id: new_id.map(|id| parse_uuid(id).unwrap()),
            expected: None,
            data: Value::Null,
            key: parse_uuid(KEY).unwrap(),
            hash: String::new(),
        };
        let id = ID.to_lowercase();
        let copy = cmd("copy", Some(NEW));
        let update = cmd("update", None);
        let status = |cmd: &AppCommand, value: Value| {
            app_receipt(cmd, value).map(|reply| reply.status().as_u16())
        };
        for replayed in [false, true] {
            let made = json!({"status":201,"result":{"id":NEW},"replayed":replayed});
            assert_eq!(status(&copy, made.clone()), Some(200));
            assert_eq!(status(&update, made), None);
            let saved = json!({"status":200,"result":{"id":id},"replayed":replayed});
            assert_eq!(status(&update, saved.clone()), Some(200));
            assert_eq!(status(&copy, saved), None);
        }
        for (code, new, edit) in [
            ("unexecuted", Some(204), Some(204)),
            ("not_found", Some(404), Some(404)),
            ("version_conflict", None, Some(409)),
            ("replay", None, None),
        ] {
            assert_eq!(status(&copy, json!({"code":code})), new);
            assert_eq!(status(&update, json!({"code":code})), edit);
            assert_eq!(status(&update, json!({"code":code,"id":id})), None);
        }
        assert_eq!(status(&copy, json!({"id":NEW})), None);
    }

    #[test]
    fn only_a_whole_recipe_may_be_large() {
        for base in [WEB, APP] {
            assert!(whole(&Method::POST, base));
            assert!(whole(&Method::PUT, &format!("{base}/{ID}")));
            for (method, path) in [
                (Method::PUT, base.to_owned()),
                (Method::POST, format!("{base}/{ID}")),
                (Method::PATCH, format!("{base}/{ID}")),
                (Method::PUT, format!("{base}/{ID}/photo")),
                (Method::POST, format!("{base}/import")),
                (Method::PUT, format!("{base}{ID}")),
            ] {
                assert!(!whole(&method, &path), "{method} {path}");
            }
        }
    }
}
