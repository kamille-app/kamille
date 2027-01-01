use super::*;

fn bad(field: &str) -> Response {
    invalid(true, field, "Invalid setting.")
}

fn privacy(fields: &Map<String, Value>) -> Result<Value, Response> {
    let mut out = json!({});
    if let Some(v) = fields.get("profileVisibility") {
        out["profileVisibility"] = json!(match v.as_str() {
            Some("friends") => "private",
            Some("public") => "public",
            _ => return Err(bad("profileVisibility")),
        });
    }
    for (key, target) in [("moviesAndTv", "watching"), ("recipes", "recipes")] {
        let Some(sent) = fields.get(key) else {
            continue;
        };
        let map = sent.as_object().ok_or_else(|| bad(key))?;
        let apply = match map.get("applyToExisting") {
            None => false,
            Some(v) => v
                .as_bool()
                .ok_or_else(|| bad(&format!("{key}.applyToExisting")))?,
        };
        let path = format!("{key}.defaultVisibility");
        match map.get("defaultVisibility") {
            Some(v) => {
                let visibility = match v.as_str() {
                    Some("public") if target == "watching" => "public",
                    Some("private") => "private",
                    Some("friends") => "followers",
                    _ => return Err(bad(&path)),
                };
                out[target] = json!({"visibility":visibility,"apply":apply});
            }
            None if apply => {
                return Err(invalid(
                    true,
                    &path,
                    "applyToExisting needs a defaultVisibility",
                ));
            }
            None => {}
        }
    }
    for (service, field, key) in [
        ("music", "sharePlaylistSongs", "playlist"),
        ("music", "shareLikedSongs", "liked"),
        ("github", "shareTotals", "github"),
    ] {
        if let Some(v) = fields.get(service).filter(|v| !v.is_null()) {
            let m = v.as_object().ok_or_else(|| bad(service))?;
            if let Some(b) = m.get(field) {
                out[key] = json!(
                    b.as_bool()
                        .ok_or_else(|| bad(&format!("{service}.{field}")))?
                );
            }
        }
    }
    Ok(out)
}

async fn profile(
    reader: &PgPool,
    user: &str,
    fields: &Map<String, Value>,
) -> Result<Value, Response> {
    let mut out = json!({});
    for (key, limit) in [
        ("firstName", 100),
        ("lastName", 100),
        ("location", 100),
        ("bio", 500),
        ("website", 2048),
    ] {
        let Some(value) = fields.get(key) else {
            continue;
        };
        let s = if value.is_null() {
            ""
        } else {
            js_trim(value.as_str().ok_or_else(|| bad(key))?)
        };
        if s.encode_utf16().count() > limit || s.contains('\0') {
            return Err(bad(key));
        }
        if key == "website"
            && !s.is_empty()
            && (!(s.starts_with("https://") || s.starts_with("http://"))
                || url::Url::parse(s).is_err())
        {
            return Err(invalid(
                true,
                key,
                "Website must start with http:// or https://",
            ));
        }
        out[key] = json!((!s.is_empty()).then_some(s));
    }
    if let Some(v) = fields.get("username") {
        let name = js_trim(v.as_str().ok_or_else(|| bad("username"))?)
            .trim_start_matches('@')
            .to_lowercase();
        if name.is_empty() {
            return Err(invalid(true, "username", "Username is required"));
        }
        if !(3..=30).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        {
            return Err(bad("username"));
        }
        out["username"] = json!(name);
    }
    if let Some(v) = fields.get("units") {
        let map = v.as_object().ok_or_else(|| bad("units"))?;
        let mut units = json!({});
        for (k, a, b) in [
            ("weight", "kg", "lbs"),
            ("distance", "km", "mi"),
            ("elevation", "m", "ft"),
            ("temperature", "celsius", "fahrenheit"),
        ] {
            let Some(v) = map.get(k) else { continue };
            if v != a && v != b {
                return Err(bad(&format!("units.{k}")));
            }
            units[k] = if k == "temperature" {
                json!(if v == a { "c" } else { "f" })
            } else {
                v.clone()
            };
        }
        out["units"] = units;
    }
    if let Some(v) = fields.get("timeZone") {
        let z = js_trim(v.as_str().ok_or_else(|| bad("timeZone"))?);
        out["timeZone"] =
            json!(crate::app_zone(reader, user, &vec![("timeZone".into(), z.into())]).await?);
    }
    Ok(out)
}

/// The change has an `Idempotency-Key`, also when it is saved and only the
/// answer cannot be read.
pub(super) async fn save<const PROFILE: bool>(
    reader: State<PgPool>,
    user: Extension<User>,
    writer: Extension<Writer>,
    input: AppInput<true, true>,
) -> Response {
    let reply = change::<PROFILE>(reader, user, writer, input).await;
    Contract::App.repeat(reply, Repeat::Safe)
}

async fn change<const PROFILE: bool>(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(pool), Some((key, hash))) = (&writer.0, input.receipt) else {
        return unavailable();
    };
    let patch = if PROFILE {
        profile(&reader, &user.id, &input.fields).await
    } else {
        privacy(&input.fields)
    };
    let patch = match patch {
        Ok(p) => p,
        Err(r) => return r,
    };
    let query = sqlx::query_scalar("SELECT public.kamille_api_mobile_settings($1,$2,$3,$4,$5,$6)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(if PROFILE { "profile" } else { "privacy" })
        .bind(patch)
        .bind(key)
        .bind(hash);
    let replayed = match writes::commit(pool, query, 200).await {
        Ok(r) => r,
        Err(e) => return e,
    };
    let result = if PROFILE {
        crate::mobile_settings::direct_me(&reader, &user, &writer).await
    } else {
        crate::mobile_settings::direct_privacy(reader, user)
            .await
            .map(|v| Json(v).into_response())
    };
    writes::replay(result.into_response(), replayed)
}
