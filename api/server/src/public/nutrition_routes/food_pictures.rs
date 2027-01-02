//! Which picture an account has for a food: its own photo, the one of a product that it
//! picked, or the one that the worker found.
use super::*;
use crate::database::PREPARE;
use sqlx::Postgres;
use std::collections::HashMap;

pub(super) type Tx = sqlx::Transaction<'static, Postgres>;

pub(in crate::public) async fn pictures(
    pool: &PgPool,
    user: &str,
    entries: &[Value],
) -> Result<HashMap<String, Value>, sqlx::Error> {
    if entries.is_empty() {
        return Ok(HashMap::new());
    }
    let names: Vec<_> = entries.iter().map(food_names::view).collect();
    let keys: Vec<_> = names
        .iter()
        .map(|n| n.key.as_str())
        .filter(|k| !k.is_empty())
        .collect();
    let by_key = views(pool, user, &keys).await?;
    let enabled = !kamille_platform::settings::pictures_disabled();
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
        !kamille_platform::settings::pictures_disabled(),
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

pub(super) fn db(e: sqlx::Error) -> Response {
    if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("K0004") {
        return missing("Food not found");
    }
    safe(ApiError::database(e, "Failed to save photo"))
}

pub(super) async fn ensure(
    reader: &PgPool,
    tx: &mut Tx,
    user: &str,
    key: &str,
    code: Option<&str>,
) -> Result<Option<Uuid>, Response> {
    let existing = views(reader, user, &[key]).await.map_err(db)?;
    let mut entry = None;
    let mut name = None;
    let mut looking = false;
    if !existing.contains_key(key) {
        let rows=sqlx::query_as::<_,(Uuid,String,Option<String>,Option<String>)>(
            "SELECT id,food_name,brand,food_key FROM nutrition_log_entries WHERE user_id=$1 AND deleted_at IS NULL
            AND (food_key=$2 OR food_key IS NULL) ORDER BY created_at DESC,id DESC LIMIT 500")
            .bind(user).bind(key).persistent(*PREPARE).fetch_all(reader).await.map_err(db)?;
        for (id, title, brand, stored) in rows {
            let n = food_names::view(&json!({"foodName":title,"brand":brand}));
            if stored.as_deref().unwrap_or(&n.key) == key {
                entry = Some(id);
                name = Some(n.name);
                looking = n.looking && !kamille_platform::settings::pictures_disabled();
                break;
            }
        }
        if entry.is_none() {
            return Err(missing("Food not found"));
        }
    } else if code.is_none() {
        return Ok(None);
    }
    sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT public.kamille_api_picture_choice($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(key)
    .bind(entry)
    .bind(name)
    .bind(looking)
    .bind(code)
    .persistent(*PREPARE)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)
}

pub(super) fn require_product_pictures() -> Result<(), Response> {
    if kamille_platform::settings::pictures_disabled() {
        return Err(issue(
            StatusCode::SERVICE_UNAVAILABLE,
            "pictures_disabled",
            "Product pictures are turned off. You can still upload your own photo.",
        ));
    }
    Ok(())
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
