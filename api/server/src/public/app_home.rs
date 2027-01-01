//! App-only dashboard and provider endpoints. Configuration comes
//! from this service, never from a header that the client supplied.
use super::{Contract, Writer, effects::AppInput, integrations};
use crate::{ApiError, User, github_reads, home_media, mobile_home};
use axum::{
    Extension, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sqlx::PgPool;

type Params = Vec<(String, String)>;
type Read = AppInput<false, false>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/home", get(home))
        .route("/api/v1/home/media", get(media))
        .route_layer(middleware::from_fn(super::reads::<true>))
        .route("/api/v1/about", get(crate::about::about))
        .route("/api/v1/github/activity", get(github))
        .route("/api/v1/music/sync", post(sync))
}

async fn home(
    state: State<PgPool>,
    user: Extension<User>,
    query: Query<Params>,
    _: Read,
) -> Result<Response, ApiError> {
    mobile_home::home(state, user, query).await
}

async fn media(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(writer): Extension<Writer>,
    _input: Read,
) -> Response {
    home_media::home(Extension(writer), state, user)
        .await
        .into_response()
}

async fn github(state: State<PgPool>, user: Extension<User>, uri: Uri, _: Read) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-kamille-github",
        integrations::github_slug()
            .as_deref()
            .unwrap_or("-")
            .parse()
            .unwrap(),
    );
    github_reads::read(state, user, uri, headers)
        .await
        .into_response()
}

async fn sync(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _: AppInput<false, false>,
) -> Response {
    use super::app_connections::sync;
    let Some(writer) = writer else {
        return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    sync::run(reader, writer, user, "spotify", sync::Surface::Music).await
}
