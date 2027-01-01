//! Resolve only IDs already selected by the viewer-scoped reader.
use super::*;
use axum::body::to_bytes;
use kamille_platform::files;

fn person(item: &Value) -> Option<&str> {
    item["user"]["id"]
        .as_str()
        .or_else(|| item["author"]["id"].as_str())
}
pub(super) async fn resolve(
    writer: &Writer,
    viewer: &str,
    response: Response,
) -> Result<Response, ApiError> {
    let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
        .await
        .map_err(|_| ApiError::Mobile)?;
    let mut v: Value = serde_json::from_slice(&bytes).map_err(|_| ApiError::Mobile)?;
    let items = match &mut v {
        Value::Object(m) if m.contains_key("items") => m
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .ok_or(ApiError::Mobile)?
            .as_mut_slice(),
        _ => std::slice::from_mut(&mut v),
    };
    let mut ids: Vec<_> = items.iter().filter_map(person).map(str::to_owned).collect();
    ids.sort_unstable();
    ids.dedup();
    if !ids.is_empty() {
        let sources = social::avatars(
            writer.0.as_ref().ok_or(ApiError::Mobile)?,
            viewer,
            &ids,
            false,
        )
        .await?;
        let mut avatars = HashMap::new();
        for (id, url) in &sources {
            if let Some(signed) = files::avatar(writer.0.as_ref(), viewer, url).await {
                avatars.insert(id.clone(), signed);
            }
        }
        for row in items {
            let Some(id) = person(row) else { continue };
            let Some(url) = avatars.get(id) else { continue };
            let file = sources
                .get(id)
                .and_then(|s| s.strip_prefix("/api/files/"))
                .and_then(|s| s.split_once("/view"))
                .and_then(|(id, _)| parse_uuid(id));
            let user = if row["author"].is_object() {
                &mut row["author"]
            } else {
                &mut row["user"]
            };
            user["avatarUrl"] = json!(url);
            if user.get("largeAvatarUrl").is_some() {
                let medium = files::loadable(writer.0.as_ref(), viewer, file, Some("medium")).await;
                user["largeAvatarUrl"] = json!(medium.as_ref().unwrap_or(url));
            }
        }
    }
    Ok(Json(v).into_response())
}
