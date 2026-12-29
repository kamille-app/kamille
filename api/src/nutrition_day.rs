//! Food and water belong to a local calendar day. Progress measurements use
//! UTC dates, with the same import cutoff and correction ranking as profile.
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, types::Json as DbJson};

use crate::{ApiError, User, pagination::invalid, water::calendar_date};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/day", get(web))
        .route("/api/v1/nutrition/days/{date}", get(mobile))
}

async fn web(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let date = calendar_date(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "date must be YYYY-MM-DD",
    ))?;
    load(&pool, &user.id, date, false).await
}

async fn mobile(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(date) = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| ("1900-01-01"..="2100-12-31").contains(&raw.as_str()) && d.to_string() == raw)
    else {
        return Ok(invalid(vec![
            json!({"path":"date","message":"date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"}),
        ]));
    };
    load(&pool, &user.id, date, true).await
}

#[derive(FromRow)]
struct Day {
    profile: Option<Value>,
    goal: Option<Value>,
    program: Option<Value>,
    status: String,
    notes: Option<String>,
    weight_kg: Option<f64>,
    imperial: bool,
    goal_ml: f64,
    water_ml: f64,
    drinks_ml: f64,
    total_ml: f64,
    water: DbJson<Vec<Value>>,
    entries: DbJson<Vec<Value>>,
    totals: Value,
    needs_bun: bool,
}

const JS_SPACE: &str = "\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

async fn read_day(pool: &PgPool, user: &str, date: NaiveDate) -> Result<Day, sqlx::Error> {
    // Stored nutrients have two decimal places and volumes one. Exact sums
    // therefore already include the rounding after each addition in Bun.
    sqlx::query_as::<_, Day>(
        r#"WITH cutoff AS (
            SELECT date_trunc('milliseconds', e.recorded_at) AS first_at
              FROM fitness_progress_entries e
              JOIN fitness_progress_measurements m ON m.entry_id = e.id
             WHERE e.user_id = $1 AND e.origin = 'kamille' AND m.kind = 'weight'
             ORDER BY e.recorded_at LIMIT 1
        ), ranked AS (
            SELECT m.value, coalesce(e.origin = 'kamille', e.provider_slug IS NULL) AS manual,
                   date_trunc('milliseconds', e.created_at) AS created,
                   date_trunc('milliseconds', e.recorded_at) AS recorded
              FROM fitness_progress_entries e
              JOIN fitness_progress_measurements m ON m.entry_id = e.id
              LEFT JOIN cutoff c ON true
             WHERE e.user_id = $1 AND e.deleted_at IS NULL
               AND e.recorded_at >= $2::date AND e.recorded_at < $2::date + 1
               AND m.kind = 'weight' AND lower(btrim(m.name, $3) COLLATE "C") = 'weight'
               AND m.value > 0 AND m.value <> 'NaN'::numeric
               AND (c.first_at IS NULL OR e.origin IS NULL OR e.origin NOT IN ('whoop','hevy')
                    OR date_trunc('milliseconds', e.recorded_at) <= c.first_at)
        ), selected AS (
            SELECT value FROM ranked
             ORDER BY manual DESC, CASE WHEN manual THEN created ELSE recorded END DESC
             FETCH FIRST 1 ROW WITH TIES
        ), weight AS (
            SELECT min(value)::float8 AS kg, min(value) IS DISTINCT FROM max(value) AS conflict
              FROM selected
        ), water AS (
            SELECT coalesce(sum(volume_ml),0) AS ml,
                   count(*) <> count(DISTINCT (logged_hour, logged_minute, created_at)) AS tied,
                   coalesce(jsonb_agg(jsonb_build_object(
                       'id', id, 'loggedHour', logged_hour, 'loggedMinute', logged_minute,
                       'volumeMl', volume_ml
                   ) ORDER BY logged_hour, logged_minute, created_at, id), '[]') AS logs
              FROM nutrition_water_logs
             WHERE user_id = $1 AND local_date = $2 AND deleted_at IS NULL
        ), food AS (
            SELECT coalesce(sum(e.volume_ml),0) AS ml,
                   count(*) <> count(DISTINCT (e.logged_hour,e.logged_minute,e.sort_order)) AS tied,
                   coalesce(bool_or(
                       EXISTS (SELECT 1 FROM nutrition_meal_photo_entries WHERE entry_id = e.id)
                       OR (e.food_id IS NOT NULL AND f.id IS NULL)
                       OR 'NaN'::numeric IN (e.serving_quantity, e.gram_weight, e.volume_ml,
                           e.calories_kcal, e.protein_g, e.carbs_g, e.fat_g, e.fiber_g)
                   ),false) AS needs_bun,
                   jsonb_build_object(
                       'caloriesKcal', coalesce(sum(e.calories_kcal),0),
                       'proteinG', coalesce(sum(e.protein_g),0), 'carbsG', coalesce(sum(e.carbs_g),0),
                       'fatG', coalesce(sum(e.fat_g),0), 'fiberG', coalesce(sum(e.fiber_g),0)
                   ) AS totals,
                   coalesce(jsonb_agg(jsonb_build_object(
                       'id', e.id, 'localDate', e.local_date, 'loggedHour', e.logged_hour,
                       'loggedMinute', e.logged_minute, 'entryKind', e.entry_kind,
                       'foodId', f.id, 'foodName', e.food_name, 'brand', e.brand,
                       'servingLabel', e.serving_label, 'servingQuantity', e.serving_quantity,
                       'gramWeight', e.gram_weight, 'caloriesKcal', e.calories_kcal,
                       'proteinG', e.protein_g, 'carbsG', e.carbs_g, 'fatG', e.fat_g,
                       'fiberG', e.fiber_g, 'volumeMl', e.volume_ml
                   ) ORDER BY e.logged_hour,e.logged_minute,e.sort_order,e.created_at,e.id), '[]') AS logs
              FROM nutrition_log_entries e
              LEFT JOIN nutrition_foods f ON f.id = e.food_id AND (f.user_id IS NULL OR f.user_id = $1)
             WHERE e.user_id = $1 AND e.local_date = $2 AND e.deleted_at IS NULL
        ), prefs AS (
            SELECT fitness_weight_unit, preferences #> '{nutrition,fluidGoalMl}' AS goal
              FROM user_preferences WHERE user_id = $1
        )
        SELECT coalesce(d.status,'normal') AS status, d.notes, w.kg AS weight_kg,
               coalesce(u.fitness_weight_unit = 'lbs',false) AS imperial,
               CASE WHEN jsonb_typeof(u.goal) = 'number' AND u.goal BETWEEN '500'::jsonb AND '8000'::jsonb
                    THEN u.goal::float8 ELSE 2500 END AS goal_ml,
               water.ml::float8 AS water_ml, food.ml::float8 AS drinks_ml,
               (water.ml + food.ml)::float8 AS total_ml, water.logs AS water,
               food.logs AS entries, food.totals,
               (w.conflict OR food.tied OR water.tied OR water.ml = 'NaN'::numeric OR food.needs_bun) AS needs_bun,
               CASE WHEN p.user_id IS NOT NULL THEN jsonb_build_object(
                      'sex', p.sex, 'birthYear', p.birth_year,
                      'heightCm', coalesce(nullif(p.height_cm, 'NaN'::numeric), 0),
                      'activityLevel', p.activity_level,
                      'initialExpenditureKcal', p.initial_expenditure_kcal,
                      'checkinDayOfWeek', p.checkin_day_of_week,
                      'minValidDayKcal', p.min_valid_day_kcal,
                      'timelineStartHour', p.timeline_start_hour,
                      'timelineEndHour', p.timeline_end_hour
                  ) END AS profile,
                  CASE WHEN g.id IS NOT NULL THEN jsonb_build_object(
                      'id', g.id, 'goalType', g.goal_type,
                      'ratePctPerWeek', coalesce(nullif(g.target_rate_pct_per_week, 'NaN'::numeric), 0),
                      'targetWeightKg', nullif(g.target_weight_kg, 'NaN'::numeric),
                      'startedOn', g.started_on
                  ) END AS goal,
                  CASE WHEN r.id IS NOT NULL THEN jsonb_build_object(
                      'id', r.id, 'goalId', r.goal_id, 'mode', r.mode,
                      'proteinLevel', r.protein_level, 'macroSplit', r.macro_split,
                      'effectiveFrom', r.effective_from,
                      'targets', jsonb_build_object(
                         'caloriesKcal', r.target_calories_kcal,
                         'proteinG', coalesce(nullif(r.target_protein_g, 'NaN'::numeric), 0),
                         'carbsG', coalesce(nullif(r.target_carbs_g, 'NaN'::numeric), 0),
                         'fatG', coalesce(nullif(r.target_fat_g, 'NaN'::numeric), 0),
                         'fiberG', coalesce(nullif(r.target_fiber_g, 'NaN'::numeric), 0)
                      )
                  ) END AS program
          FROM weight w CROSS JOIN water CROSS JOIN food
          LEFT JOIN prefs u ON true
          LEFT JOIN nutrition_days d ON d.user_id = $1 AND d.local_date = $2
          LEFT JOIN nutrition_profiles p ON p.user_id = $1
          LEFT JOIN nutrition_goals g ON g.user_id = $1 AND g.is_active
          LEFT JOIN nutrition_programs r ON r.user_id = $1 AND r.is_active
               AND EXISTS (SELECT 1 FROM nutrition_goals own
                            WHERE own.id = r.goal_id AND own.user_id = $1)"#,
    )
    .bind(user)
    .bind(date)
    .bind(JS_SPACE)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
}

// Only take names for which food-picture-match.ts has no portions, notes,
// punctuation cleanup or Unicode normalization to perform. Never guess a key:
// a different key can hide a picture or another selection by the owner.
fn picture_name(entry: &Value) -> Option<String> {
    fn clean(raw: &str) -> Option<String> {
        if !raw.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ') {
            return None;
        }
        let text = raw.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        (text.len() <= 120).then_some(text)
    }
    let name = clean(entry["foodName"].as_str()?)?;
    let brand = clean(entry["brand"].as_str().unwrap_or(""))?;
    if brand.is_empty()
        || format!(" {} ", name.to_ascii_lowercase())
            .contains(&format!(" {} ", brand.to_ascii_lowercase()))
    {
        Some(name)
    } else {
        clean(&format!("{brand} {name}"))
    }
}

pub(crate) fn singular(word: &str) -> String {
    if word.len() <= 3
        || ["ss", "us", "is", "ous"]
            .iter()
            .any(|end| word.ends_with(end))
    {
        return word.into();
    }
    if word.len() > 4
        && let Some(stem) = word.strip_suffix("ies")
    {
        return format!("{stem}y");
    }
    if ["ches", "shes", "xes", "oes"]
        .iter()
        .any(|end| word.ends_with(end))
    {
        return word[..word.len() - 2].into();
    }
    word.strip_suffix('s').unwrap_or(word).into()
}

// For a new entry without a worker row the clients ask whether a lookup
// is expected. Keep these words in sync with looksLikeProduct.
pub(crate) fn looking(key: &str) -> bool {
    static PLAIN: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let mut words: HashSet<_> = "a an and by de del des di du et for from in la le of on the to with w beverage bottle can
            carbonated drink edition energy fitness flavor flavored flavour flavoured fl
            juice multipack natural naturally oz pack pop protein shake soda sparkling
            style water".split_ascii_whitespace().map(str::to_string).collect();
        words.extend(
            "almond americano apple avocado bacon bagel baked banana bar bean beef berry black
            blueberry boiled bowl bread breast broccoli brown burger burrito butter cake
            cappuccino carrot cashew celery cereal cheddar cheese chia chicken chip
            chocolate coffee cold cooked cottage cream croissant cucumber cup dark decaf
            diet dressing dried egg espresso extra fat feta fillet fish flat free french
            fresh fried fries frozen fruit garlic grape greek green grilled ground half
            ham hard honey hot hummus ice iced jam kale ketchup kiwi large latte lean
            lemon lentil lettuce light lime low macchiato mango mashed mayo meat medium
            milk mixed mocha mozzarella muffin mushroom mustard noodle nonfat nut oat
            oatmeal oil olive omelet omelette onion orange pancake parmesan pasta peach
            peanut pear pea pepper piece pineapple pizza plain plate poached pork potato
            quinoa raspberry raw red reduced regular rice roast roasted salad salmon
            salt sandwich sauce sausage scrambled seed shrimp skim skinny slice small
            smoothie soup soy spinach steak steamed stick strawberry string sugar sushi
            sweet syrup taco tea thigh toast tofu tomato tuna turkey vanilla vegetable
            waffle walnut watermelon white whole wrap yogurt yoghurt zucchini quick add
            snack meal breakfast lunch dinner leftover homemade apricot arugula
            asparagus basil beet biscuit blackberry boneless brie brownie bun cabbage
            casserole cauliflower cherry chili cilantro clementine cod cookie corn
            couscous crab cracker cranberry crispy croissant crouton cupcake curry
            cutlet diced donut doughnut drumstick duck dumpling edamame eggplant enchilada
            fig frittata fry gouda granola gravy grapefruit guacamole herb jerky kefir
            lamb lasagna lemonade lobster mandarin meatball melon mini mint mix nacho
            naan nectarine organic parsley patty pesto pie pita plum popcorn pretzel
            provolone pudding pulp pumpkin quesadilla radish ricotta risotto roll salsa
            scallop scramble seltzer skinless sliced sour spicy squash stew stir swiss
            tangerine tart thick thin tilapia tortilla unsalted unsweetened veal veggie
            wing"
                .split_ascii_whitespace()
                .map(singular),
        );
        words
    });
    key.split_ascii_whitespace()
        .any(|word| word.len() > 1 && !PLAIN.contains(&singular(word)))
}

#[derive(FromRow)]
struct Picture {
    food_key: String,
    search_name: String,
    choice: String,
    looking: bool,
    needs_bun: bool,
}

async fn pictures(
    pool: &PgPool,
    user: &str,
    entries: &[Value],
) -> Result<Option<HashMap<String, Value>>, sqlx::Error> {
    if entries.is_empty() {
        return Ok(Some(HashMap::new()));
    }
    let Some(names) = entries.iter().map(picture_name).collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    let keys: Vec<_> = names.iter().map(|name| name.to_ascii_lowercase()).collect();
    let rows = sqlx::query_as::<_, Picture>(
        "SELECT food_key, search_name, choice,
                choice = 'auto' AND lookup_status = 'pending'
                    AND updated_at > (now() AT TIME ZONE 'UTC') - interval '10 minutes' AS looking,
                choice = 'own' OR picture_id IS NOT NULL AS needs_bun
           FROM nutrition_user_food_pictures
          WHERE user_id = $1 AND food_key = ANY($2) AND food_key <> ''",
    )
    .bind(user)
    .bind(&keys)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await?;
    if rows.iter().any(|p| p.needs_bun) {
        return Ok(None);
    }
    let by_key: HashMap<_, _> = rows
        .iter()
        .map(|row| (row.food_key.as_str(), row))
        .collect();
    let mut pictures = HashMap::new();
    for ((entry, key), name) in entries.iter().zip(keys).zip(names) {
        let (name, choice, looking) = match by_key.get(key.as_str()) {
            Some(row) => (row.search_name.as_str(), row.choice.as_str(), row.looking),
            None => (name.as_str(), "auto", looking(&key)),
        };
        let Some(id) = entry["id"].as_str() else {
            return Ok(None);
        };
        pictures.insert(
            id.to_string(),
            json!({"key":key,"name":name,"choice":choice,
            "picture":null,"saving":false,"looking":looking}),
        );
    }
    Ok(Some(pictures))
}

pub(crate) fn nutrients(value: &Value) -> Value {
    json!({"caloriesKcal":value["caloriesKcal"],"proteinGrams":value["proteinG"],
           "carbsGrams":value["carbsG"],"fatGrams":value["fatG"],"fiberGrams":value["fiberG"]})
}

pub(crate) fn time(row: &Value) -> String {
    format!(
        "{:02}:{:02}",
        row["loggedHour"].as_i64().unwrap_or_default(),
        row["loggedMinute"].as_i64().unwrap_or_default()
    )
}

async fn load(
    pool: &PgPool,
    user: &str,
    date: NaiveDate,
    mobile: bool,
) -> Result<Response, ApiError> {
    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to load nutrition day")
        }
    };
    let day = read_day(pool, user, date).await.map_err(error)?;
    // Ties in Bun's ordering, images and complex picture keys stay with the original presenter.
    if day.needs_bun {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let Some(pictures) = pictures(pool, user, &day.entries).await.map_err(error)? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(present(day, date, pictures, mobile))
}

#[cfg(feature = "native-auth")]
pub(crate) async fn web_day(pool: &PgPool, user: &str, date: NaiveDate) -> Result<Value, ApiError> {
    let day = read_day(pool, user, date)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load nutrition day"))?;
    Ok(web_body(&day, date))
}

fn web_body(day: &Day, date: NaiveDate) -> Value {
    json!({"date":date,"status":day.status,"notes":day.notes,
       "entries":day.entries.0,"weightUnit":if day.imperial {"lbs"}else{"kg"},
       "weighInKg":day.weight_kg.map(|kg|(kg*100.).round()/100.),
       "profile":day.profile,"goal":day.goal,"program":day.program,"totals":day.totals,
       "fluid":{"goalMl":day.goal_ml,"totalMl":day.total_ml,"waterMl":day.water_ml,
           "drinksMl":day.drinks_ml,"unit":if day.imperial {"fl_oz"}else{"ml"},"water":day.water.0}
    })
}

fn present(day: Day, date: NaiveDate, pictures: HashMap<String, Value>, mobile: bool) -> Response {
    if !mobile {
        let mut body = web_body(&day, date);
        body["photos"] = json!([]);
        body["foodPictures"] = json!(pictures);
        return Json(body).into_response();
    }
    let kg = day.weight_kg.map(|kg| (kg * 100.0).round() / 100.0);
    let mut fluid = json!({"goalMl":day.goal_ml,"totalMl":day.total_ml,"waterMl":day.water_ml,"drinksMl":day.drinks_ml});
    let mut body = json!({"date":date,"status":day.status,"notes":day.notes,"photos":[]});
    {
        let entries = day.entries.iter().map(|e| {
            let picture = e["id"].as_str().and_then(|id| pictures.get(id));
            json!({
                "id": e["id"], "date": date, "time": time(e), "kind": e["entryKind"],
                "foodId": e["foodId"], "name": e["foodName"], "brand": e["brand"],
                "servingLabel": e["servingLabel"], "quantity": e["servingQuantity"],
                "grams": e["gramWeight"], "nutrients": nutrients(e), "volumeMl": e["volumeMl"],
                "picture": null, "pictureExpected": picture.is_some_and(|p| p["looking"] == true)
            })
        }).collect();
        let water: Vec<_> = day
            .water
            .iter()
            .map(|w| json!({"id":w["id"],"date":date,"time":time(w),"volumeMl":w["volumeMl"]}))
            .collect();
        fluid["water"] = Value::Array(water);
        body["entries"] = Value::Array(entries);
        body["weightKg"] = json!(kg);
        body["totals"] = nutrients(&day.totals);
        body["targets"] = day
            .program
            .map_or(Value::Null, |program| nutrients(&program["targets"]));
    }
    body["fluid"] = fluid;
    Json(body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_names_keep_brands_once_and_defer_complex_text() {
        let name = |food: &str, brand: &str| picture_name(&json!({"foodName":food,"brand":brand}));
        assert_eq!(
            name("  Egg   whites ", "Farm").as_deref(),
            Some("Farm Egg whites")
        );
        assert_eq!(name("Farm Milk", "farm").as_deref(), Some("Farm Milk"));
        assert_eq!(
            name("Farmhouse Milk", "Farm").as_deref(),
            Some("Farm Farmhouse Milk")
        );
        for food in [
            "Coffee (large)",
            "Crème",
            "Oats + milk",
            "3 eggs",
            &"x".repeat(121),
        ] {
            assert_eq!(name(food, ""), None);
        }
    }

    #[test]
    fn generic_names_and_plurals_skip_the_initial_product_lookup() {
        for key in [
            "boiled eggs",
            "berries and peaches",
            "coffee with milk",
            "quick add",
            "water",
        ] {
            assert!(!looking(key), "{key}");
        }
        assert!(looking("example tea"));
        assert!(looking("celsius lemon lime"));
    }
}
