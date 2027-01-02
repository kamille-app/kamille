//! The plan, its check-ins and the calories burned.
use super::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/nutrition/check-ins",
            get(crate::nutrition_check_ins::check_ins),
        )
        .route(
            "/api/v1/nutrition/check-ins/{id}/decision",
            post(write::<true, true>),
        )
        .route("/api/v1/nutrition/expenditure", get(expenditure))
        .route(
            "/api/v1/nutrition/plan",
            get(read).patch(write::<true, true>),
        )
}

async fn write<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Response {
    answer(save(change).await)
}

async fn save<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Reply {
    let pool = change.pool()?;
    crate::public::nutrition_routes::plan::app::change(
        &change.reader,
        &pool,
        &change.user.id,
        change.id(),
        &change.input,
    )
    .await
}

async fn read(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
    _: AppInput<false, false>,
) -> Response {
    let zone = param(&query, "timeZone");
    let today = match crate::mobile_day(&reader, &user.id, zone).await {
        Ok((today, _)) => today,
        Err(r) => return r,
    };
    let writer = writer.as_ref();
    let plan = crate::expenditure::plan_reads::read(&reader, &user.id, today, None, writer)
        .await
        .into_response();
    // Only a check-in that is due has to be saved first.
    if writer.is_none() && plan.status() == StatusCode::NO_CONTENT {
        return paused();
    }
    checked(plan)
}

async fn expenditure(
    reader: State<PgPool>,
    user: Extension<User>,
    query: Query<Vec<(String, String)>>,
    _: AppInput<false, false>,
) -> Response {
    checked(
        crate::expenditure::expenditure(reader, user, query)
            .await
            .into_response(),
    )
}

fn checked(reply: Response) -> Response {
    if reply.status() == StatusCode::NO_CONTENT {
        failed()
    } else {
        reply
    }
}
