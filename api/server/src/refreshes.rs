//! What a read leaves for the worker to renew from TMDB. A route has it only if it may ask for that.
use crate::{ApiError, title_summary::database};
use kamille_platform::media_jobs;
use serde_json::Value;
use sqlx::PgPool;

#[derive(Clone)]
pub(crate) struct Direct(pub PgPool);

impl Direct {
    pub(crate) async fn schedule(
        &self,
        user: &str,
        action: &str,
        data: Value,
    ) -> Result<(), ApiError> {
        media_jobs::queue(&self.0, user, action, data)
            .await
            .map_err(|e| database(e.0))
    }
}
