use super::*;
use crate::{
    js_trim, not_found, parse_uuid,
    public::{input::invalid, media::screens},
    screen_titles::View,
    web_watching::Direct,
};
use kamille_api::jobs::screen_catalogue;
use kamille_platform::catalogue::{self, Error};
use uuid::Uuid;
pub(super) fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
pub(super) fn api_error(err: Response) -> Response {
    if contract::busy(&err).is_some() {
        return Contract::App.busy(Repeat::Safe);
    }
    match err.status() {
        StatusCode::TOO_MANY_REQUESTS => Contract::App.limited(
            err.headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .unwrap_or(60),
        ),
        StatusCode::NOT_FOUND => not_found("Title not found."),
        _ => unavailable(),
    }
}

pub(super) async fn search(
    reader: PgPool,
    writer: PgPool,
    user: User,
    native: &Catalogue,
    query: &str,
) -> Result<Response, Response> {
    let params = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
    let get = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref())
    };
    let q = js_trim(get("q").unwrap_or(""));
    if !(1..=200).contains(&q.encode_utf16().count()) || q.contains('\0') {
        return Err(invalid(true, "q", "q must be 1 to 200 characters"));
    }
    let kind = get("kind");
    if !matches!(kind, None | Some("tv" | "movie")) {
        return Err(invalid(true, "kind", "Choose movie or tv"));
    }
    let year = get("year")
        .map(|s| {
            s.parse::<i32>()
                .ok()
                .filter(|n| s.len() == 4 && (1900..=2100).contains(n))
                .ok_or_else(|| invalid(true, "year", "year must be from 1900 to 2100"))
        })
        .transpose()?;
    let (_, rows) = screens::results(&reader, native, &user.id, q, kind, year)
        .await
        .map_err(api_error)?;
    let ids = rows
        .iter()
        .filter_map(|r| parse_uuid(r["id"].as_str()?))
        .collect();
    screen_titles::search(&reader, &user, ids, Direct(writer))
        .await
        .map_err(IntoResponse::into_response)
}

pub(super) async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    native: Option<Extension<Catalogue>>,
    direct: Option<Extension<Direct>>,
) -> Result<Response, crate::ApiError> {
    read(&pool, &user.id, &raw, View::Detail, native, direct).await
}
pub(super) async fn season(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path((raw, n)): Path<(String, String)>,
    native: Option<Extension<Catalogue>>,
    direct: Option<Extension<Direct>>,
) -> Result<Response, crate::ApiError> {
    let Some(number) = n
        .parse::<i32>()
        .ok()
        .filter(|i| (0..=1000).contains(i) && i.to_string() == n)
    else {
        return Ok(not_found("Season not found."));
    };
    read(&pool, &user.id, &raw, View::Season(number), native, direct).await
}
async fn read(
    pool: &PgPool,
    user: &str,
    raw: &str,
    view: View,
    native: Option<Extension<Catalogue>>,
    direct: Option<Extension<Direct>>,
) -> Result<Response, crate::ApiError> {
    let res = screen_titles::single(pool, user, raw, view, false).await?;
    if res.status() != StatusCode::NO_CONTENT || !catalogue::enabled(false) {
        return Ok(res);
    }
    let (Some(Extension(c)), Some(Extension(writer)), Some(id)) = (native, direct, parse_uuid(raw))
    else {
        return Ok(unavailable());
    };
    if let Err(err) = ensure(pool, user, &c, id).await {
        return Ok(err);
    }
    if let View::Season(n) = view {
        if let Err(e) = screens::episodes(pool, &c, user, id, &[n as u64]).await {
            return Ok(api_error(e));
        }
    } else if !screen_titles::Images::load(pool).await?.fresh {
        writer.schedule(user, "refresh-images", json!({})).await?;
    }
    let answer = screen_titles::single(pool, user, raw, view, true).await?;
    if answer.status() == StatusCode::NO_CONTENT {
        return Ok(unavailable());
    }
    Ok(answer)
}

pub(in crate::public) async fn ensure(
    reader: &PgPool,
    user: &str,
    native: &Catalogue,
    id: Uuid,
) -> Result<(), Response> {
    let (kind,key,known,stale)=sqlx::query_as::<_,(String,i32,bool,bool)>("SELECT kind,tmdb_id,detail_fetched_at IS NOT NULL,coalesce(detail_fetched_at<timezone('utc',now())-CASE WHEN kind='tv' AND tv_status IN ('Returning Series','In Production') THEN interval '1 day' ELSE interval '30 days' END,true) FROM public.screen_titles WHERE id=$1")
 .bind(id).persistent(*crate::database::PREPARE).fetch_optional(reader).await.map_err(|e|crate::ApiError::mobile(e).repeat(Repeat::Safe).into_response())?.ok_or_else(||not_found("Title not found."))?;
    if !known {
        screens::check(reader, user).await.map_err(api_error)?;
        screen_catalogue::title(native, &kind, key, Some(id))
            .await
            .map_err(|e| match e {
                Error::Missing => not_found("Title not found."),
                Error::Waited => Contract::App.busy(Repeat::Safe),
                _ => unavailable(),
            })?;
    } else if stale && screens::check(reader, user).await.is_ok() {
        let c = native.clone();
        tokio::spawn(async move {
            let _ = screen_catalogue::title(&c, &kind, key, Some(id)).await;
        });
    }
    Ok(())
}
