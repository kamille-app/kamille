use super::{
    database,
    direct_busy::{call_again, hold, reads, tool},
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// A project of this account with a task, in `sharing.sql`.
const PROJECT: &str = "tasks/projects/d3000000-0000-4000-8000-000000000002";

/// Reads that `src/public/busy_reads.rs` cannot ask, and reads that fail only at a later
/// step. Then the tools for measurements, the band and tasks.
pub async fn run(person: &Person<'_>) {
    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let any = Uuid::new_v4();
    let [file, post, entry, food] = [
        format!("files/{any}/view"),
        format!("posts/workout:{any}"),
        format!("nutrition/entries/{any}/picture-candidates?q=rice"),
        format!("nutrition/foods/{any}"),
    ];
    let tables = [
        "account",
        "activities",
        "nutrition_foods",
        "nutrition_log_entries",
        "nutrition_meal_photo_uploads",
        "nutrition_profiles",
        "screen_titles",
        "storage_files",
    ];
    let paths = [
        (Way::Web, "account/delete"),
        (Way::Web, file.as_str()),
        (Way::App, "feed?timeZone=UTC"),
        (Way::App, entry.as_str()),
        (Way::App, "nutrition/expenditure"),
        (Way::App, food.as_str()),
        (Way::App, "nutrition/foods/barcode/4006381333931"),
        (Way::App, "nutrition/photo-uploads"),
        (Way::App, "nutrition/plan"),
        (Way::App, post.as_str()),
        (Way::App, "profiles/sharing-owner/posts"),
        (Way::App, "settings/account-deletion"),
        (Way::App, "watching/search?q=test"),
        (Way::Web, "watching/search?q=test"),
    ];
    reads(person, &auth, &tables, &paths).await;

    let bearer = grant(person, "read write").await;
    let recipe = json!({"name":"Read","servings":2,"ingredients":["x"],"onlyMe":true,
        "clientRequestId":"read recipe"});
    let recipe = tool(person, &bearer, "save_recipe", recipe).await;
    assert!(recipe["isError"] != true, "{recipe}");
    // The first step of each of these works.
    let first = async |path: &str| {
        let list = body(person.get(Way::App, path), 200).await;
        list["items"][0]["id"].as_str().unwrap().to_owned()
    };
    let workout = format!("fitness/workouts/{}", first("fitness/workouts").await);
    let recipe = format!("recipes/{}", first("nutrition/recipes").await);
    let tables = [
        "nutrition_water_logs",
        "profile_pictures",
        "recipe_ingredients",
        "todoist_comments",
        "whoop_cycles",
    ];
    let paths = [
        (Way::Web, workout.as_str()),
        (Way::Web, "nutrition/day?date=2026-03-04"),
        (Way::Web, recipe.as_str()),
        (
            Way::Web,
            "analytics/areas?area=recovery&from=2026-05-01&to=2026-05-10&tz=UTC",
        ),
        (Way::Web, "fitness/summary"),
        (Way::Web, "health/whoop"),
        (Way::App, "health/days"),
        (Way::App, "health/days/2026-03-04"),
        (Way::App, "health/statistics"),
        (Way::App, PROJECT),
        (Way::App, workout.as_str()),
        (Way::App, "nutrition/days/2026-03-04"),
        (Way::App, "nutrition/recipes"),
    ];
    reads(person, &auth, &tables, &paths).await;
    // The page of WHOOP reads the account first, and then the service.
    let service = [(Way::Web, "health/whoop")];
    reads(person, &auth, &["integration_providers"], &service).await;
    tools(person, &auth, &bearer).await;
    auth.close().await;
}

async fn tools(person: &Person<'_>, auth: &PgPool, bearer: &str) {
    let call = async |name: &str, sent: Value| tool(person, bearer, name, sent).await;
    let log = || {
        let sent = json!({"recordedOn":"2026-03-07","clientRequestId":"busy check-in",
            "measurements":[{"name":"Weight","kind":"weight","unit":"kg","value":70}]});
        call("log_measurements", sent)
    };
    let saved = async || {
        let list = body(person.get(Way::App, "fitness/body-check-ins"), 200).await;
        list["items"].as_array().unwrap().len()
    };
    let before = saved().await;
    // The access check reads none of these, so each tool really starts.
    let tables = ["fitness_progress_entries", "tasks", "whoop_cycles"];
    let held = hold(auth, &tables).await;
    let (logged, listed, days, day, tasks) = tokio::join!(
        log(),
        call("list_measurements", json!({})),
        call("list_whoop_days", json!({})),
        call("get_whoop_day", json!({"date":"2026-03-07"})),
        call("list_tasks", json!({"view":"today"})),
    );
    held.rollback().await.unwrap();
    for reply in [logged, listed, days, day, tasks] {
        call_again(&reply);
    }
    assert_eq!(saved().await, before);
    for _ in 0..2 {
        let reply = log().await;
        assert!(reply["isError"] != true, "{reply}");
        assert_eq!(saved().await, before + 1);
    }
}
