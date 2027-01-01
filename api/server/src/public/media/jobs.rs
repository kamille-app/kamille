use super::*;
use axum::{extract::Query, http::Uri};

fn query(uri: &Uri) -> Result<(&'static str, Value), Response> {
    let Query(params) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    let get = |k| param(&params, k);
    let parts = uri
        .path()
        .trim_start_matches("/api/")
        .split('/')
        .collect::<Vec<_>>();
    let id = |s: &str| parse_uuid(s).ok_or_else(invalid);
    match parts.as_slice() {
        [area, "search"] => {
            let raw = get("q").unwrap_or("").replace('\0', "");
            let q = js_trim(&raw);
            if !(1..=200).contains(&q.encode_utf16().count()) {
                return Err(invalid());
            }
            let mut body = json!({"query":q,"localFirst":get("source")!=Some("provider")});
            if *area == "reading" {
                return Ok(("search-books", body));
            }
            if let Some(kind) = get("kind").filter(|s| !s.is_empty()) {
                if !matches!(kind, "tv" | "movie") {
                    return Err(invalid());
                }
                body["kind"] = json!(kind)
            }
            Ok(("search-screens", body))
        }
        ["watching", "titles", raw] => Ok(("catalog-title", json!({"id":id(raw)?}))),
        ["watching", "movies", raw, "credits"] => Ok(("movie-credits", json!({"id":id(raw)?}))),
        ["watching", "movies", raw, "credits", person] => Ok((
            "movie-person",
            json!({"id":id(raw)?,"person":person.parse::<i32>().ok().filter(|i|*i>0).ok_or_else(invalid)?}),
        )),
        [area, "imports"] => Ok((
            if *area == "reading" {
                "goodreads-list"
            } else {
                "letterboxd-list"
            },
            json!({}),
        )),
        ["watching", "imports", raw] if get("view") == Some("films") => {
            let number = |s: &str| {
                if s.is_empty() {
                    Ok(0)
                } else {
                    s.parse::<u32>().map_err(|_| {
                        ApiError::Web(
                            StatusCode::BAD_REQUEST,
                            "Page offset must be a whole number.",
                        )
                        .into_response()
                    })
                }
            };
            let section = get("section");
            if section.is_some_and(|s| s.len() > 80 || s.contains('\0')) {
                return Err(invalid());
            }
            Ok((
                "letterboxd-films",
                json!({"id":id(raw)?,"section":section,"offset":number(get("offset").unwrap_or(""))?,"after":get("after").map(number).transpose()?}),
            ))
        }
        [area, "imports", raw] => Ok((
            if *area == "reading" {
                "goodreads-open"
            } else {
                "letterboxd-open"
            },
            json!({"id":id(raw)?}),
        )),
        _ => Err(unavailable()),
    }
}

pub(super) async fn handoff(
    Extension(reader): Extension<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    let catalogue = req
        .extensions()
        .get::<kamille_platform::catalogue::Catalogue>()
        .cloned();
    let uri = req.uri().clone();
    req.headers_mut().remove("x-kamille-tmdb");
    if settings::tmdb().is_some() {
        req.headers_mut()
            .insert("x-kamille-tmdb", "1".parse().unwrap());
    }
    req.extensions_mut().insert(context());
    if let Some(pool) = writer.0.as_ref() {
        req.extensions_mut()
            .insert(web_watching::Direct(pool.clone()));
    }
    let response = next.run(req).await;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    let (action, payload) = query(&uri)?;
    if matches!(
        action,
        "search-screens" | "catalog-title" | "movie-credits" | "movie-person"
    ) && catalogue::enabled(false)
        && let Some(ref native) = catalogue
    {
        return super::screens::read(
            &reader,
            writer.0.as_ref().ok_or_else(unavailable)?,
            native,
            &user.id,
            action,
            &payload,
        )
        .await;
    }
    if action == "search-books"
        && catalogue::enabled(true)
        && let Some(catalogue) = catalogue
    {
        return catalog_search::provider_books(
            &reader,
            &catalogue,
            &user.id,
            payload["query"].as_str().ok_or_else(invalid)?,
            payload["localFirst"] == true,
        )
        .await
        .map_err(IntoResponse::into_response);
    }
    if (action.starts_with("goodreads-") || action.starts_with("letterboxd-"))
        && catalogue::enabled(action.starts_with("goodreads-"))
    {
        return preview::page(
            &reader,
            writer.0.as_ref().ok_or_else(unavailable)?,
            &user.id,
            action,
            payload,
        )
        .await
        .map(|v| Json(v).into_response());
    }
    let reply = media_jobs::run(
        writer.0.as_ref().ok_or_else(unavailable)?,
        &user.id,
        action,
        payload,
    )
    .await?;
    Ok(Json(reply).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_catalogue_job() {
        assert!(query(&"/api/watching/search?q=test&kind=bad".parse().unwrap()).is_err());
        assert!(query(&"/api/watching/search?q=%00".parse().unwrap()).is_err());
        let (action, d) = query(
            &"/api/watching/search?q=%00test&kind=tv&source=provider&token=something"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(action, "search-screens");
        assert_eq!(d, json!({"kind":"tv","localFirst":false,"query":"test"}));
    }
}
