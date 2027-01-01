use super::*;
use crate::public::contract::{self, Contract};
use kamille_platform::files;

pub(in crate::public) async fn mobile(
    pool: State<PgPool>,
    writer: Extension<Writer>,
    user: Extension<User>,
    path: Path<String>,
    uri: Uri,
    params: Query<Params>,
) -> Response {
    if parse_uuid(&path.0).is_none() {
        return crate::not_found("Workout not found.");
    }
    match workout(pool, writer, user, path, uri, params).await {
        Ok(resp) => resp,
        Err(ApiError::Web(StatusCode::NOT_FOUND, _)) => crate::not_found("Workout not found."),
        Err(e) => match contract::busy(&e.into_response()) {
            Some(repeat) => Contract::App.busy(repeat),
            None => Contract::App.error(StatusCode::SERVICE_UNAVAILABLE),
        },
    }
}

pub(super) async fn workout(
    State(pool): State<PgPool>,
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Web {
    let missing = || ApiError::not_found("Workout not found");
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let app = uri.path().starts_with("/api/v1/");
    let zone = if app {
        match crate::app_zone(&pool, &user.id, &params).await {
            Ok(z) => z,
            Err(r) => return Ok(r),
        }
    } else {
        timezone(&pool, &user.id, param(&params, "tz")).await?
    };
    let result =
        crate::workout_reads::detail(State(pool.clone()), Extension(user.clone()), Path(raw), uri)
            .await?;
    if !result.status().is_success() {
        return Ok(result);
    }
    let unavailable = || ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, "Could not load workout");
    let raw = axum::body::to_bytes(result.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|_| unavailable())?;
    let mut body: Value = serde_json::from_slice(&raw).map_err(|_| unavailable())?;

    let facts = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_api_fitness_details($1,$2,$3)",
    )
    .bind(&user.id)
    .bind(id)
    .bind(zone)
    .persistent(*PREPARE)
    .fetch_one(&writer(write.clone())?)
    .await
    .map_err(failed)?
    .ok_or_else(missing)?;
    if !facts["whoop"]["strain"].is_null() || !facts["whoop"]["recoveryScore"].is_null() {
        body["whoop"] = facts["whoop"].clone();
    }
    body["hevy"] = hevy(&facts["hevy"]);
    if let Some(id) = facts["strava"]["providerActivityId"].as_str() {
        let s = &facts["strava"];
        let mut photos = s["photos"].clone();
        if photos == json!([])
            && let Some(url) = photo(&s["urls"]).or_else(|| photo(&s["summaryUrls"]))
        {
            photos = json!([{"id":format!("{id}-primary"),"url":url,"width":null,"height":null,"isPrimary":true,"orderIndex":0}]);
        }
        if app {
            body["routePolyline"] = s["route"].as_str().filter(|s| !s.is_empty()).into();
            let profile = elevation(&s["altitude"], &s["distance"]);
            if let Some(rows) = profile["samples"].as_array() {
                body["elevationProfile"]=Value::Array(rows.iter().map(|p|json!({"distanceMeters":(profile["hasDistance"]==true).then_some(&p["distanceM"]),"elevationMeters":p["elevationM"]})).collect());
            }
            let mut signed = Vec::new();
            for p in photos.as_array().into_iter().flatten() {
                let url = files::avatar(
                    write.0.as_ref(),
                    &user.id,
                    p["url"].as_str().unwrap_or_default(),
                )
                .await;
                signed
                    .push(json!({"id":p["id"],"width":p["width"],"height":p["height"],"url":url}));
            }
            body["photos"] = Value::Array(signed);
        } else {
            body["activity"]["routeMapPolyline"] = s["route"].clone();
            body["activity"]["elevationProfile"] = elevation(&s["altitude"], &s["distance"]);
            body["strava"] = json!({"providerActivityId":id,"photos":photos,"comments":s["comments"],"kudos":s["kudos"]});
        }
    }
    if app {
        if !body["whoop"].is_null() {
            body["whoop"] = json!({"recoveryPercent":body["whoop"]["recoveryScore"],"strain":body["whoop"]["strain"]});
        }
        let h = body
            .as_object_mut()
            .unwrap()
            .remove("hevy")
            .unwrap_or_default();
        if let Some(headline) = h["headline"].as_str() {
            let message = h["reason"]
                .as_str()
                .filter(|r| !r.is_empty())
                .map_or_else(|| headline.to_string(), |r| format!("{headline}. {r}"));
            body["hevyExport"] = json!({"state":h["state"],"message":message});
        }
    }
    Ok(Json(body).into_response())
}

fn photo(urls: &Value) -> Option<&str> {
    let urls = urls.as_object()?;
    ["2048", "1536", "1024", "600", "100"]
        .into_iter()
        .filter_map(|k| urls.get(k))
        .chain(urls.values())
        .filter_map(Value::as_str)
        .map(js_trim)
        .find(|u| u.starts_with("https://"))
}

fn elevation(altitude: &Value, distance: &Value) -> Value {
    let samples = altitude
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x.is_number())
        .collect::<Vec<_>>();
    let len = samples.len();
    if len < 2 {
        return Value::Null;
    }
    let measured = distance
        .as_array()
        .filter(|ds| ds.len() == len && ds.iter().all(Value::is_number));
    let size = len.min(240);
    let step = (len - 1) as f64 / (size - 1) as f64;
    let points=(0..size).map(|i|{
 let j=(i as f64*step).round()as usize;
 json!({"distanceM":measured.map_or_else(||json!(j),|ds|ds[j].clone()),"elevationM":samples[j]})
 }).collect::<Vec<_>>();
    json!({"samples":points,"hasDistance":measured.is_some()})
}

fn hevy(h: &Value) -> Value {
    let Some(status) = h["status"].as_str().filter(|s| *s != "cancelled") else {
        return Value::Null;
    };
    let copy = h["copy"] == true;
    let on = h["delivery"] == true;
    let view = |state: &str, headline: &str, reason: Value, has_copy: bool, retry: bool| json!({"state":state,"headline":headline,"reason":reason,"hevyCopy":has_copy,"retry":retry});
    if h["missing"] == true {
        return if on {
            view(
                "removed",
                "Deleted in Hevy. Kamille no longer updates it.",
                Value::Null,
                false,
                false,
            )
        } else {
            Value::Null
        };
    }
    if !on && !copy {
        return Value::Null;
    }
    if !on || status == "sent" && h["sent"] == true {
        return view("sent", "Also in Hevy", Value::Null, true, false);
    }
    if status == "failed" && h["permanent"] == true {
        return view(
            if copy { "not_updated" } else { "failed" },
            if copy {
                "Hevy copy not updated"
            } else {
                "Not sent to Hevy"
            },
            h["reason"].clone(),
            copy,
            true,
        );
    }
    if h["attempts"].as_u64().unwrap_or(0) >= 3 {
        return view(
            if copy { "not_updated" } else { "retrying" },
            if copy {
                "Hevy copy not updated yet"
            } else {
                "Not sent to Hevy yet"
            },
            json!("Kamille keeps trying."),
            copy,
            true,
        );
    }
    view("sending", "Sending to Hevy", Value::Null, copy, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_presentation() {
        let stream = json!((0..500).collect::<Vec<_>>());
        let profile = elevation(&stream, &json!([100]));
        assert_eq!(profile["hasDistance"], false);
        assert_eq!(profile["samples"][239]["distanceM"], 499);
        assert_eq!(
            hevy(&json!({"status":"pending","delivery":false})),
            Value::Null
        );
        assert_eq!(
            hevy(&json!({"status":"pending","delivery":true,"attempts":3}))["retry"],
            true
        );
        assert_eq!(
            photo(&json!({"600":"javascript:unknown","100":"https://image.example/"})),
            Some("https://image.example/")
        );
    }
}
