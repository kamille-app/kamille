//! The address that a page has for a file, which leads to the storage.
use super::{Access, Bucket, Contract, Writer};
use crate::{ApiError, pagination::param};
use axum::{
    Extension,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::Response,
};
use kamille_platform::files;
use std::net::IpAddr;

pub(super) async fn view(
    State(access): State<Access>,
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Path(raw): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let id = crate::parse_uuid(&raw).ok_or(files::Error::Missing)?;
    let session = access
        .identity
        .session_for_request(&headers, false, false)
        .await
        .map_err(|e| crate::public::unchecked(e, files::Error::Unavailable.into()))?;
    let (viewer, cookies) = session
        .map(|(s, h, _)| (Some(s.user_id), h))
        .unwrap_or_default();
    let bucket = viewer
        .as_ref()
        .map(|id| Bucket::Read(id.clone()))
        .unwrap_or(Bucket::SignedOut(ip));
    if let Some(wait) = access.limits.hit(bucket) {
        return Ok(Contract::Web.limited(wait));
    }
    let variant = param(&query, "variant");
    let link = files::link(writer.0.as_ref(), viewer.as_deref(), id, variant, false).await?;
    let mut response = link.redirect()?;
    if !cookies.is_empty() {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
        response.headers_mut().extend(cookies);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[tokio::test]
    async fn a_picture_that_is_left_out_logs_why() {
        let pool = sqlx::PgPool::connect_lazy("postgres://127.0.0.1:1/none").unwrap();
        pool.close().await;
        let (log, writer) = std::io::pipe().unwrap();
        let logs = tracing_subscriber::fmt()
            .with_writer(std::sync::Mutex::new(writer))
            .finish();
        let logs = tracing::subscriber::set_default(logs);
        let id = Uuid::new_v4();
        let cover = files::loadable(Some(&pool), "me", Some(id), None).await;
        assert_eq!(cover, None);
        let writer = Writer(Some(pool));
        let photo = crate::public::app_nutrition::recipe_photo(&writer, "me", "other", id).await;
        assert_eq!(photo, (None, None));
        drop(logs);
        let text = std::io::read_to_string(log).unwrap();
        assert_eq!(text.matches("database read failed").count(), 3, "{text}");
    }
}
