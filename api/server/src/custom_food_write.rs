//! The caller normalizes per-serving amounts to integer hundredths per 100 g.
//! The database claims the operation, writes the food and handles
//! mobile receipts in one statement.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{
    database::{BUSY, PREPARE, state},
    js_trim, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Food {
    id: Option<String>,
    name: String,
    brand: Option<String>,
    barcode: Option<String>,
    serving_label: String,
    serving_grams: f64,
    calories_kcal: i32,
    protein_g: i32,
    carbs_g: i32,
    fat_g: i32,
    fiber_g: i32,
    fluid_ml_per_100g: Option<i32>,
    keep_volume: bool,
}

struct Command {
    action: &'static str,
    id: Option<Uuid>,
    food: Option<Food>,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn normalized(value: &str, limit: usize) -> bool {
    !value.contains('\0')
        && js_trim(value) == value
        && (1..=limit).contains(&value.encode_utf16().count())
}

fn valid(food: &Food, mobile: bool) -> bool {
    // Web limits apply before per-serving conversion. Mobile also limits
    // the normalized values, independently of the numeric column widths.
    let (calories, grams, fluid) = if mobile {
        (100_000, 10_000, 9_999_900)
    } else {
        (99_999_999, 99_999_999, 9_999_999)
    };
    normalized(&food.name, 200)
        && normalized(&food.serving_label, 80)
        && food.brand.as_deref().is_none_or(|s| normalized(s, 120))
        && food
            .barcode
            .as_deref()
            .is_none_or(|s| (8..=14).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
        && (0.01..=10_000.0).contains(&food.serving_grams)
        && (0..=calories).contains(&food.calories_kcal)
        && [food.protein_g, food.carbs_g, food.fat_g, food.fiber_g]
            .into_iter()
            .all(|value| (0..=grams).contains(&value))
        && food
            .fluid_ml_per_100g
            .is_none_or(|n| (1..=fluid).contains(&n))
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde accepts positional arrays for structs and treats missing Option
    // fields as null. Check presence, then decode the original bytes again
    // so duplicate fields cannot disappear into the JSON map.
    let raw: Value = serde_json::from_slice(body).ok()?;
    let data = raw.get("data")?.as_object()?;
    let mobile = uri.path().starts_with("/api/v1/");
    if raw.get("key").is_some() != mobile || raw.get("hash").is_some() != mobile {
        return None;
    }
    let (food, key, hash) = if *method == Method::DELETE {
        if !data.is_empty() {
            return None;
        }
        let Envelope { key, hash, .. }: Envelope<Value> = serde_json::from_slice(body).ok()?;
        (None, key, hash)
    } else {
        if data.contains_key("id") != (mobile && *method == Method::POST)
            || !data.contains_key("brand")
            || !data.contains_key("barcode")
            || !data.contains_key("fluidMlPer100g")
        {
            return None;
        }
        let Envelope { data, key, hash }: Envelope<Food> = serde_json::from_slice(body).ok()?;
        if !valid(&data, mobile)
            || (data.keep_volume && (*method != Method::PUT || data.fluid_ml_per_100g.is_some()))
        {
            return None;
        }
        (Some(data), key, hash)
    };
    let key = if mobile {
        let digest = hash.as_deref()?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        Some(parse_uuid(key.as_deref()?)?)
    } else {
        None
    };
    let path_id = || parse_uuid(uri.path().rsplit('/').next()?);
    let (action, id) = match *method {
        Method::POST if mobile => {
            let id = parse_uuid(food.as_ref()?.id.as_deref()?)?;
            if id.get_version() != Some(Version::Random) {
                return None;
            }
            ("create", Some(id))
        }
        Method::POST => ("create", None),
        Method::PATCH if !mobile => ("update", Some(path_id()?)),
        Method::PUT if mobile => ("update", Some(path_id()?)),
        Method::DELETE => ("delete", Some(path_id()?)),
        _ => return None,
    };
    Some(Command {
        action,
        id,
        food,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> (StatusCode, Json<Value>) {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private custom food mutation failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason})))
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let cmd = command(&method, &uri, &body).ok_or_else(|| failure(Some("22023")))?;
    let food = cmd.food.as_ref();
    sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_custom_food(
            $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(food.map(|f| f.name.as_str()))
    .bind(food.and_then(|f| f.brand.as_deref()))
    .bind(food.and_then(|f| f.barcode.as_deref()))
    .bind(food.map(|f| f.serving_label.as_str()))
    .bind(food.map(|f| f.serving_grams))
    .bind(food.map(|f| f.calories_kcal))
    .bind(food.map(|f| f.protein_g))
    .bind(food.map(|f| f.carbs_g))
    .bind(food.map(|f| f.fat_g))
    .bind(food.map(|f| f.fiber_g))
    .bind(food.and_then(|f| f.fluid_ml_per_100g))
    .bind(food.is_some_and(|f| f.keep_volume))
    .bind(cmd.key)
    .bind(cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map(Json)
    .map_err(|error| failure(state(&error).as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    const ID: &str = "7B99E94A-E9FD-4412-A882-9719E66841CE";
    const KEY: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";
    const WEB: &str = "/api/nutrition/foods/custom";
    const APP: &str = "/api/v1/nutrition/custom-foods";

    fn routes() -> axum::Router<PgPool> {
        use axum::{
            Router,
            routing::{delete, patch, post, put},
        };

        Router::new()
            .route("/api/nutrition/foods/custom", post(write))
            .route("/api/nutrition/foods/custom/{id}", patch(write))
            .route("/api/nutrition/foods/custom/{id}", delete(write))
            .route("/api/v1/nutrition/custom-foods", post(write))
            .route("/api/v1/nutrition/custom-foods/{id}", put(write))
            .route("/api/v1/nutrition/custom-foods/{id}", delete(write))
    }

    fn food() -> Value {
        json!({
            "name":"Tea", "brand":null, "barcode":"00123456",
            "servingLabel":"Cup", "servingGrams":123.456,
            "caloriesKcal":1234, "proteinG":12, "carbsG":34, "fatG":0, "fiberG":1,
            "fluidMlPer100g":null, "keepVolume":false
        })
    }

    fn mobile(data: Value) -> Value {
        json!({"data":data, "key":KEY, "hash":"a9".repeat(32)})
    }

    fn parse(method: Method, path: &str, body: Value) -> Option<Command> {
        command(&method, &path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn create_ids_and_converted_amounts_are_client_specific() {
        let mut data = food();
        data["proteinG"] = json!(10_001);
        data["fluidMlPer100g"] = json!(9_999_999);
        let web = parse(Method::POST, WEB, json!({"data":data})).unwrap();
        assert!(web.id.is_none() && web.key.is_none() && web.hash.is_none());
        let row = web.food.unwrap();
        assert_eq!(row.serving_grams, 123.456);
        assert_eq!(row.protein_g, 10_001);
        assert_eq!(row.fluid_ml_per_100g, Some(9_999_999));

        data["id"] = json!(ID);
        assert!(parse(Method::POST, APP, mobile(data.clone())).is_none());
        data["proteinG"] = json!(10_000);
        data["fluidMlPer100g"] = json!(9_999_900);
        let app = parse(Method::POST, APP, mobile(data.clone())).unwrap();
        assert_eq!(app.action, "create");
        assert_eq!(app.id, parse_uuid(ID));
        assert_eq!(app.key, parse_uuid(KEY));
        assert_eq!(app.hash, Some("a9".repeat(32)));
        assert!(parse(Method::POST, WEB, json!({"data":data})).is_none());
        data["id"] = json!(KEY);
        assert!(parse(Method::POST, APP, mobile(data)).is_none());
        assert!(parse(Method::POST, APP, mobile(food())).is_none());
    }

    #[test]
    fn only_mobile_replacements_can_keep_an_omitted_volume() {
        let path = format!("{APP}/{ID}");
        let mut data = food();
        for keep in [true, false] {
            data["keepVolume"] = json!(keep);
            let cmd = parse(Method::PUT, &path, mobile(data.clone())).unwrap();
            assert_eq!(cmd.action, "update");
            assert_eq!(cmd.id, parse_uuid(ID));
            assert_eq!(cmd.food.unwrap().keep_volume, keep);
        }
        data["keepVolume"] = json!(true);
        assert!(parse(Method::PATCH, &format!("{WEB}/{ID}"), json!({"data":data})).is_none());
        data["id"] = json!(ID);
        assert!(parse(Method::POST, APP, mobile(data.clone())).is_none());
        data.as_object_mut().unwrap().remove("id");
        data["fluidMlPer100g"] = json!(125);
        assert!(parse(Method::PUT, &path, mobile(data.clone())).is_none());
        data["keepVolume"] = json!(false);
        assert!(parse(Method::PUT, &path, mobile(data.clone())).is_some());
        data["id"] = Value::Null;
        assert!(parse(Method::PUT, &path, mobile(data)).is_none());
        let delete = parse(Method::DELETE, &path, mobile(json!({}))).unwrap();
        assert_eq!(delete.action, "delete");
        assert!(delete.food.is_none());
    }

    #[test]
    fn reject_malformed_and_ambiguous_payloads() {
        for (field, value) in [
            ("name", json!("🍵".repeat(101))),
            ("brand", json!("")),
            ("barcode", json!("abcdefgh")),
            ("servingLabel", json!("Cup ")),
            ("servingGrams", json!(0)),
            ("caloriesKcal", json!(100_000_000)),
            ("proteinG", json!(1.5)),
            ("carbsG", json!(-1)),
            ("fluidMlPer100g", json!(0)),
            ("userId", json!("other")),
        ] {
            let mut data = food();
            data[field] = value;
            assert!(
                parse(Method::POST, WEB, json!({"data":data})).is_none(),
                "{field}"
            );
        }
        for field in ["brand", "barcode", "fluidMlPer100g", "keepVolume"] {
            let mut data = food();
            data.as_object_mut().unwrap().remove(field);
            assert!(parse(Method::POST, WEB, json!({"data":data})).is_none());
        }
        let duplicate = format!(
            r#"{{"data":{{"name":"other",{} }}"#,
            &food().to_string()[1..]
        );
        assert!(command(&Method::POST, &WEB.parse().unwrap(), duplicate.as_bytes()).is_none());
        let path = format!("{APP}/{ID}");
        for bad in [
            mobile(json!([])),
            mobile(json!({"brand":null})),
            json!({"data":{}, "key":KEY, "hash":"A".repeat(64)}),
            json!({"data":{}, "key":"bad", "hash":"a".repeat(64)}),
        ] {
            assert!(parse(Method::DELETE, &path, bad).is_none());
        }
        assert!(parse(Method::DELETE, &format!("{WEB}/bad"), json!({"data":{}})).is_none());
    }

    #[tokio::test]
    async fn all_six_routes_dispatch_only_their_signed_body_shape() {
        // A closed pool distinguishes attempted dispatch from preflight rejection.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ID).unwrap(),
        }));
        let mut create = food();
        create["id"] = json!(ID);
        for (method, path, body) in [
            ("POST", WEB.to_owned(), json!({"data":food()})),
            ("PATCH", format!("{WEB}/{ID}"), json!({"data":food()})),
            ("DELETE", format!("{WEB}/{ID}"), json!({"data":{}})),
            ("POST", APP.to_owned(), mobile(create)),
            ("PUT", format!("{APP}/{ID}"), mobile(food())),
            ("DELETE", format!("{APP}/{ID}"), mobile(json!({}))),
        ] {
            let mut extra = body.clone();
            extra["userId"] = json!("other");
            for (body, status) in [
                (body, StatusCode::INTERNAL_SERVER_ERROR),
                (extra, StatusCode::BAD_REQUEST),
            ] {
                let request = Request::builder()
                    .method(method)
                    .uri(path.as_str())
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let reply = app.clone().oneshot(request).await.unwrap();
                assert_eq!(reply.status(), status, "{method} {path}");
                assert!(!reply.headers().contains_key("x-kamille-write"));
            }
        }
    }

    #[test]
    fn exposes_only_known_errors() {
        for (state, status, reason) in [
            ("K0001", 409, "replay"),
            ("K0002", 409, "idempotency_key_reused"),
            ("K0003", 409, "id_taken"),
            ("K0004", 404, "not_found"),
            ("22023", 400, "bad_request"),
            ("23505", 500, "internal_error"),
        ] {
            let (actual, Json(body)) = failure(Some(state));
            assert_eq!(actual.as_u16(), status);
            assert_eq!(body, json!({"code":reason}));
        }
    }
}
