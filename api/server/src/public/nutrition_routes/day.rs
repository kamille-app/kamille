//! Diary images are references to the authenticated file endpoint. No S3
//! keys, original supplier image URLs or private upload tickets leave here.
use super::*;
use crate::{database::PREPARE, nutrition_day::web_day};
use axum::extract::Query;
use chrono::NaiveDate;
use std::collections::HashMap;

pub(in crate::public) mod names;
pub(super) async fn get(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let date = crate::water::calendar_date(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "date must be YYYY-MM-DD",
    ))?;
    let mut body = web_day(&pool, &user.id, date).await?;
    let entries = body["entries"].as_array().ok_or(ApiError::Web(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load diary",
    ))?;
    let (photos, pictures) = tokio::try_join!(
        photos(&pool, &user.id, date),
        pictures(&pool, &user.id, entries)
    )
    .map_err(|e| ApiError::database(e, "Failed to load diary pictures"))?;
    body["photos"] = json!(photos);
    body["foodPictures"] = json!(pictures);
    Ok(Json(body))
}

pub(super) async fn update(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let date = fields
        .get("localDate")
        .and_then(Value::as_str)
        .and_then(crate::nutri_mutations::day)
        .ok_or_else(bad)?;
    let notes = optional_text(&fields, "notes", 2000).ok_or_else(bad)?;
    let data = json!({"date":date,"status":fields.get("status"),"notes":(!notes.is_empty()).then_some(notes)});
    let _ = crate::day_mutations::write(
        writer(pool)?,
        operation(&user),
        uri,
        Default::default(),
        command(data),
    )
    .await
    .map_err(|e| error(e, "Day not found"))?;
    let body = web_day(&reader, &user.id, date)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(body).into_response())
}

pub(in crate::public) async fn photos(
    pool: &PgPool,
    user: &str,
    date: NaiveDate,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"
    SELECT jsonb_build_object('id',p.id,'width',p.width,'height',p.height,
        'createdAt',to_char(p.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'entryIds',jsonb_agg(e.id ORDER BY e.id),
        'url','/api/files/'||p.file_id||'/view',
        'thumbUrl','/api/files/'||p.file_id||'/view?variant=medium')
    FROM nutrition_meal_photos p
    JOIN nutrition_meal_photo_entries m ON m.photo_id=p.id
    JOIN nutrition_log_entries e ON e.id=m.entry_id AND e.user_id=p.user_id
    WHERE p.user_id=$1 AND e.local_date=$2 AND e.deleted_at IS NULL
    GROUP BY p.id,p.width,p.height,p.created_at,p.file_id
    ORDER BY p.created_at,min(e.id::text)
    "#,
    )
    .bind(user)
    .bind(date)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
}

pub(in crate::public) async fn pictures(
    pool: &PgPool,
    user: &str,
    entries: &[Value],
) -> Result<HashMap<String, Value>, sqlx::Error> {
    if entries.is_empty() {
        return Ok(HashMap::new());
    }
    let names: Vec<_> = entries.iter().map(names::view).collect();
    let keys: Vec<_> = names
        .iter()
        .map(|n| n.key.as_str())
        .filter(|k| !k.is_empty())
        .collect();
    let by_key = views(pool, user, &keys).await?;
    let enabled = !kamille_api::jobs::schedules::pictures_disabled();
    let mut pictures = HashMap::new();
    for (entry, n) in entries.iter().zip(names) {
        let view = by_key.get(&n.key).cloned().unwrap_or_else(|| {
            json!({
                "key":n.key,"name":n.name,"choice":"auto","picture":null,
                "saving":false,"looking":enabled && n.looking
            })
        });
        if let Some(id) = entry["id"].as_str() {
            pictures.insert(id.to_owned(), view);
        }
    }
    Ok(pictures)
}

pub(super) async fn views(
    pool: &PgPool,
    user: &str,
    keys: &[&str],
) -> Result<HashMap<String, Value>, sqlx::Error> {
    let rows=sqlx::query_as::<_,(String,Value)>(r#"
    SELECT u.food_key,jsonb_build_object(
        'key',u.food_key,'name',u.search_name,'choice',u.choice,
        'picture',CASE WHEN pic.file_id IS NOT NULL THEN jsonb_build_object(
            'kind',CASE WHEN u.choice='own' THEN 'own' ELSE 'product' END,
            'url','/api/files/'||pic.file_id||'/view',
            'thumbUrl','/api/files/'||pic.file_id||'/view?variant=medium',
            'width',CASE WHEN u.choice='own' THEN u.own_width ELSE p.width END,
            'height',CASE WHEN u.choice='own' THEN u.own_height ELSE p.height END,
            'credit',CASE WHEN u.choice <> 'own' THEN jsonb_build_object(
                'productName',coalesce(nullif(p.product_name,''),'Product'),'brand',p.brand,
                'productUrl','https://world.openfoodfacts.org/product/'||p.code,
                'license','CC BY-SA 3.0','licenseUrl','https://creativecommons.org/licenses/by-sa/3.0/'
            ) END) END,
        'saving',u.choice='picked' AND u.picture_id IS NOT NULL AND pic.file_id IS NULL AND p.status IS DISTINCT FROM 'failed',
        'looking',u.choice='auto' AND pic.file_id IS NULL
           AND u.updated_at > (now() AT TIME ZONE 'UTC') - interval '10 minutes'
           AND (u.lookup_status='pending' OR (u.lookup_status='found' AND p.status IS NOT DISTINCT FROM 'pending'))
    )
    FROM nutrition_user_food_pictures u LEFT JOIN nutrition_food_pictures p ON p.id=u.picture_id
    CROSS JOIN LATERAL (SELECT CASE WHEN u.choice='own' THEN u.own_file_id
        WHEN u.choice IN ('picked','auto') AND p.status='stored' AND p.code<>'' THEN p.file_id END AS file_id) pic
    WHERE u.user_id=$1 AND u.food_key=ANY($2)
    "#).bind(user).bind(keys).persistent(*PREPARE).fetch_all(pool).await?;
    Ok(picture_states(
        rows,
        !kamille_api::jobs::schedules::pictures_disabled(),
    ))
}

// The diary polls while either flag is true. Keep stored images and pending
// database choices intact so re-enabling can resume outstanding work.
fn picture_states(mut rows: Vec<(String, Value)>, enabled: bool) -> HashMap<String, Value> {
    if !enabled {
        for (_, picture) in &mut rows {
            picture["looking"] = Value::Bool(false);
            picture["saving"] = Value::Bool(false);
        }
    }
    rows.into_iter().collect()
}

#[test]
fn paused_pictures_do_not_poll_or_hide_stored_files() {
    let rows = vec![
        (
            "one".into(),
            json!({"looking":true,"saving":false,"picture":null}),
        ),
        (
            "two".into(),
            json!({"looking":false,"saving":true,"picture":null}),
        ),
        (
            "three".into(),
            json!({"looking":false,"saving":false,"picture":{"kind":"own"}}),
        ),
    ];
    let paused = picture_states(rows.clone(), false);
    assert!(
        paused
            .values()
            .all(|v| v["looking"] == false && v["saving"] == false)
    );
    assert_eq!(paused["three"]["picture"]["kind"], "own");
    let enabled = picture_states(rows, true);
    assert_eq!(enabled["one"]["looking"], true);
    assert_eq!(enabled["two"]["saving"], true);
}
