//! Single-statement keyed changes. Validate the receipt before committing,
//! then reload the current device (including on replay) without sending APNs
//! tokens, client headers or write bodies to a worker.
use super::*;
use axum::http::HeaderValue;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, postgres::PgArguments, query::QueryScalar};

pub(super) fn replay(mut response: Response, replayed: bool) -> Response {
    if replayed && response.status().is_success() {
        response
            .headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    response
}

fn receipt(value: &Value, status: u16) -> Option<bool> {
    let replayed = value["replayed"].as_bool()?;
    (*value == json!({"status":status,"result":null,"replayed":replayed})).then_some(replayed)
}

pub(super) async fn commit(
    pool: &PgPool,
    query: QueryScalar<'_, Postgres, Value, PgArguments>,
    status: u16,
) -> Result<bool, Response> {
    let failed = |e| ApiError::mobile(e).into_response();
    let mut tx = pool.begin().await.map_err(failed)?;
    let value = query
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            match e.as_database_error().and_then(|db|db.code()).as_deref() {
                Some("K0101")=>invalid(true,"firstName","Enter your first name."),
                Some("K0102")=>problem(StatusCode::CONFLICT,"username_taken","Username is already taken"),
                Some("K0103")=>invalid(true,"timeZone","must be a name such as Europe/Oslo"),
                Some(code @ ("K0104"|"K0105"))=>{
                    let (service,name)=if code=="K0104"{("github","GitHub")}else{("spotify","Spotify")};
                    (StatusCode::CONFLICT,Json(json!({"error":{"code":"not_connected","message":format!("{name} is not connected."),"service":service}}))).into_response()
                }
                Some("K0002")=>{
                problem(
                    StatusCode::CONFLICT,
                    "idempotency_key_reused",
                    "This Idempotency-Key belongs to another request.",
                )
            },_=>failed(e)}
        })?;
    if value == json!({"code":"signed_out"}) {
        return Err(Contract::App.error(StatusCode::UNAUTHORIZED));
    }
    if value == json!({"code":"not_found"}) {
        return Err(problem(
            StatusCode::NOT_FOUND,
            "not_found",
            "This iPhone is not registered.",
        ));
    }
    let replayed = receipt(&value, status)
        .ok_or_else(|| Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR))?;
    tx.commit().await.map_err(failed)?;
    Ok(replayed)
}

pub(super) async fn clear_weather(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    input: AppInput<true, false>,
) -> Response {
    let (Some(writer), Some((key, hash))) = (writer, input.receipt) else {
        return unavailable();
    };
    let query =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_clear_weather($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(key)
            .bind(hash);
    match commit(&writer, query, 204).await {
        Ok(replayed) => replay(StatusCode::NO_CONTENT.into_response(), replayed),
        Err(response) => Contract::App.repeat(response, Repeat::Safe),
    }
}

fn command(
    method: &Method,
    fields: &Map<String, Value>,
) -> Result<(&'static str, Value), Response> {
    match *method {
        Method::PUT => {
            let token = fields
                .get("token")
                .and_then(Value::as_str)
                .map(js_trim)
                .filter(|s| {
                    (32..=400).contains(&s.len())
                        && s.len().is_multiple_of(2)
                        && s.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .ok_or_else(|| {
                    invalid(
                        true,
                        "token",
                        "token must be the device token as hexadecimal digits",
                    )
                })?;
            let environment = fields
                .get("environment")
                .and_then(Value::as_str)
                .filter(|s| matches!(*s, "development" | "production"))
                .ok_or_else(|| {
                    invalid(true, "environment", "Expected development or production")
                })?;
            Ok((
                "register",
                json!({"token":token.to_ascii_lowercase(),"environment":environment}),
            ))
        }
        Method::PATCH => {
            let enabled = fields
                .get("isEnabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid(true, "isEnabled", "Expected a boolean"))?;
            Ok(("switch", json!({"enabled":enabled})))
        }
        Method::DELETE => Ok(("remove", json!({}))),
        _ => Err(Contract::App.error(StatusCode::METHOD_NOT_ALLOWED)),
    }
}

pub(super) async fn summary(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(session): Extension<AppSession>,
) -> Response {
    let Some(writer) = writer else {
        return unavailable();
    };
    static AVAILABLE: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(kamille_api::jobs::push::configured);
    let row = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_device_status($1,$2)")
        .bind(&user.id)
        .bind(hex::encode(Sha256::digest(session.id().as_bytes())))
        .persistent(*PREPARE)
        .fetch_one(&writer)
        .await;
    match row {
        Ok(mut value) if value.is_object() => {
            value["isAvailable"] = json!(*AVAILABLE);
            Json(value).into_response()
        }
        Ok(_) => unavailable(),
        Err(e) => unread(ApiError::mobile(e)),
    }
}

pub(super) async fn save_weather(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(writer), Some((key, hash))) = (writer, input.receipt) else {
        return unavailable();
    };
    let Some(name) = input
        .fields
        .get("name")
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
    else {
        return invalid(true, "name", "Enter a place name of up to 200 characters.");
    };
    let coord = |field: &str, max: f64| {
        input
            .fields
            .get(field)
            .and_then(Value::as_f64)
            .filter(|n| n.abs() <= max)
            .map(|n| (n * 10.0 + 0.5).floor() as i32)
    };
    let Some(lat) = coord("latitude", 90.0) else {
        return invalid(true, "latitude", "Expected a latitude from -90 to 90.");
    };
    let Some(lon) = coord("longitude", 180.0) else {
        return invalid(true, "longitude", "Expected a longitude from -180 to 180.");
    };
    let zone = match crate::app_zone(&reader, &user.id, &params).await {
        Ok(z) => z,
        Err(r) => return Contract::App.repeat(r, Repeat::Safe),
    };
    let query=sqlx::query_scalar("SELECT public.kamille_api_save_weather_place($1,$2,(statement_timestamp() AT TIME ZONE $3)::date,$4,$5,$6,$7,$8)")
        .bind(&user.id).bind(Uuid::new_v4()).bind(zone).bind(name).bind(lat).bind(lon).bind(key).bind(hash);
    let replayed = match commit(&writer, query, 200).await {
        Ok(r) => r,
        Err(r) => return Contract::App.repeat(r, Repeat::Safe),
    };
    let row=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('name',name,'since',effective_from) FROM public.weather_locations WHERE user_id=$1 ORDER BY effective_from DESC LIMIT 1")
        .bind(&user.id).persistent(*PREPARE).fetch_optional(&reader).await;
    match row {
        Ok(place) => replay(Json(json!({"place":place})).into_response(), replayed),
        Err(e) => ApiError::mobile(e).repeat(Repeat::Safe).into_response(),
    }
}

pub(super) async fn device<const BODY: bool>(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(session): Extension<AppSession>,
    input: AppInput<true, BODY>,
) -> Response {
    let (action, data) = match command(&input.method, &input.fields) {
        Ok(command) => command,
        Err(response) => return response,
    };
    let (Some(writer), Some((key, hash))) = (writer, input.receipt) else {
        return unavailable();
    };
    let query = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_push_device($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(action)
    .bind(hex::encode(Sha256::digest(session.id().as_bytes())))
    .bind(data)
    .bind(key)
    .bind(hash);
    let remove = action == "remove";
    let replayed = match commit(&writer, query, if remove { 204 } else { 200 }).await {
        Ok(value) => value,
        // The key makes a repeat do nothing twice.
        Err(response) => return Contract::App.repeat(response, Repeat::Safe),
    };
    let response = if remove {
        StatusCode::NO_CONTENT.into_response()
    } else {
        summary(
            Extension(Writer(Some(writer))),
            Extension(user),
            Extension(session),
        )
        .await
    };
    replay(response, replayed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_only_device_fields_and_never_queues_registration_data() {
        let fields = json!({"token":format!(" {} ","AB".repeat(16)), "environment":"production",
            "session":"other","action":"remove","enabled":false,"isEnabled":true});
        let fields = fields.as_object().unwrap();
        assert_eq!(
            command(&Method::PUT, fields).unwrap(),
            (
                "register",
                json!({"token":"ab".repeat(16),"environment":"production"})
            )
        );
        assert_eq!(
            command(&Method::PATCH, fields).unwrap(),
            ("switch", json!({"enabled":true}))
        );
        assert_eq!(
            command(&Method::DELETE, fields).unwrap(),
            ("remove", json!({}))
        );
        for token in [
            "a".repeat(31),
            "a".repeat(33),
            "a".repeat(402),
            "zz".repeat(32),
        ] {
            let body = json!({"token":token,"environment":"development"});
            assert_eq!(
                command(&Method::PUT, body.as_object().unwrap())
                    .unwrap_err()
                    .status(),
                422
            );
        }
        assert!(
            command(
                &Method::PATCH,
                json!({"enabled":false}).as_object().unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn checks_receipt_and_marks_successful_replays_only() {
        let value = json!({"status":204,"result":null,"replayed":true});
        assert_eq!(receipt(&value, 204), Some(true));
        assert_eq!(receipt(&value, 200), None);
        assert_eq!(
            receipt(
                &json!({"status":204,"result":{"id":"x"},"replayed":true}),
                204
            ),
            None
        );
        for (status, repeated, expected) in
            [(204, true, true), (200, false, false), (503, true, false)]
        {
            let response = replay(
                StatusCode::from_u16(status).unwrap().into_response(),
                repeated,
            );
            assert_eq!(
                response.headers().contains_key("idempotency-replayed"),
                expected
            );
        }
    }
}
