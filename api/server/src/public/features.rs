//! The routes of the features that have a crate. Every crate is here already, so a
//! move does not change this file, unless the routes need a layer of their own or ask
//! another feature for something.
//! The names keep two such changes apart.
use super::{Access, reads};
use axum::{Extension, Router, middleware};
use sqlx::PgPool;

/// What connections asks of fitness and of music.
pub(super) const CONNECTIONS: kamille_connections::Asked = kamille_connections::Asked {
    erased_with_strava: |reader, user| {
        Box::pin(async move {
            let erased = crate::stored_reads::erased_with_strava(&reader, &user).await?;
            let (workouts, deleted, photos) = erased;
            Ok(kamille_connections::Erased {
                workouts,
                deleted,
                photos,
            })
        })
    },
    next_sync_of_spotify: |writer, user| {
        Box::pin(async move { kamille_music::next_sync(&writer, &user).await })
    },
};

/// Behind the sign-in of the website.
pub(super) fn web() -> Router<PgPool> {
    Router::new()
        // music
        .merge(kamille_music::web_routes())
        // connections
        .merge(kamille_connections::web_routes())
        // books
        .merge(kamille_books::web_routes().route_layer(middleware::from_fn(reads::<false>)))
        // watching
        .merge(kamille_watching::web_routes())
        // imports
        .merge(kamille_imports::web_routes())
        // social
        .merge(kamille_social::web_routes())
        // health
        .merge(kamille_health::web_routes())
        // fitness
        .merge(kamille_fitness::web_routes())
        // nutrition
        .merge(kamille_nutrition::web_routes())
        // productivity
        .merge(kamille_productivity::web_routes())
        // identity
        .merge(kamille_identity::web_routes())
}

/// Behind the sign-in of the app.
pub(super) fn app(access: &Access) -> Router<PgPool> {
    Router::new()
        // music
        .merge(kamille_music::app_routes())
        // connections
        .merge(kamille_connections::app_routes(CONNECTIONS))
        // books
        .merge(kamille_books::app_routes().route_layer(middleware::from_fn(reads::<true>)))
        // watching
        .merge(kamille_watching::app_routes())
        // imports
        .merge(kamille_imports::app_routes())
        // social
        .merge(kamille_social::app_routes())
        // health
        .merge(kamille_health::app_routes().layer(Extension(access.limits.clone())))
        // fitness
        .merge(kamille_fitness::app_routes())
        // nutrition
        .merge(kamille_nutrition::app_routes())
        // productivity
        .merge(kamille_productivity::app_routes())
        // identity
        .merge(kamille_identity::app_routes())
}
