//! Fills one account with believable data for contributors, screenshots and
//! people who evaluate an installation. Used only by the operator command.
//!
//! Everything goes through the database functions that the API and its workers
//! call, with the same checks. What those functions cannot do is listed at
//! `backdate` and [`Seeder::keep_id`]. No provider is contacted.
mod data;
mod fill;

use crate::identity::operator;
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

/// The first eight digits of every ID that the seed chooses. They make a demo
/// row recognizable later, without a table that remembers what was added.
const MARK: &str = "5eedda7a";
const FIRST_ID: &str = "5eedda7a-0000-0000-0000-000000000000";
const LAST_ID: &str = "5eedda7a-ffff-ffff-ffff-ffffffffffff";
/// How far back the data goes.
const DAYS: i64 = 120;

pub type Result<T> = std::result::Result<T, String>;

pub struct Options<'a> {
    pub email: &'a str,
    pub seed: u64,
    pub force: bool,
    /// The account's time zone, if it has none yet. The website sets it when
    /// somebody first signs in.
    pub time_zone: Option<&'a str>,
}

pub enum Outcome {
    /// What was added, by area.
    Added(Vec<(&'static str, i64)>),
    /// The account has demo data already. Nothing was changed.
    Unchanged,
    Removed,
    NothingToRemove,
}

fn database(error: sqlx::Error) -> String {
    match error {
        // The statement and its values are ours, so the message is safe to show.
        sqlx::Error::Database(e) => format!("The database refused a change: {}", e.message()),
        _ => "Database operation failed. Check the migration login and schema.".into(),
    }
}

/// The same numbers on every machine and with every version of a library.
struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn between(&mut self, low: i64, high: i64) -> i64 {
        low + (self.next() % (high - low + 1) as u64) as i64
    }
    fn chance(&mut self, percent: i64) -> bool {
        self.between(1, 100) <= percent
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.between(0, items.len() as i64 - 1) as usize]
    }
}

fn digest(parts: &[&str]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize().into()
}

struct Seeder {
    tx: Transaction<'static, Postgres>,
    user: String,
    seed: u64,
    operations: u64,
    now: NaiveDateTime,
    today: NaiveDate,
    /// Seconds between UTC and the account's clock at the start of each day.
    offsets: HashMap<NaiveDate, i64>,
    notes: Vec<(Uuid, NaiveDateTime)>,
}

/// Call a database function of the API as `$who`, with an operation ID of ours.
macro_rules! call {
    ($s:expr, $who:expr, $name:literal $(, $arg:expr)* $(,)?) => {{
        let operation = $s.operation();
        let mut sql = format!("SELECT to_jsonb(public.{}($1,$2", $name);
        #[allow(unused_mut)]
        let mut n = 2;
        $(
            let _ = stringify!($arg);
            n += 1;
            sql.push_str(&format!(",${n}"));
        )*
        sql.push_str("))");
        let _ = n;
        let reply = sqlx::query_scalar::<_, Option<Value>>(&sql)
            .bind($who)
            .bind(operation)
            $(.bind($arg))*
            .fetch_one(&mut *$s.tx)
            .await
            .map_err(|e| format!("{}: {}", $name, database(e)))?
            .unwrap_or(Value::Null);
        accepted($name, reply)?
    }};
}
use call;

/// The functions answer with a code when they refuse something.
fn accepted(name: &str, reply: Value) -> Result<Value> {
    match reply["code"].as_str() {
        Some(code) => Err(format!("{name} refused the demo data: {code}")),
        None => Ok(reply),
    }
}

fn iso(at: NaiveDateTime) -> String {
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

impl Seeder {
    async fn new(pool: &PgPool, email: &str, seed: u64, time_zone: Option<&str>) -> Result<Self> {
        let mut tx = pool.begin().await.map_err(database)?;
        // The same lock as sign-in. It also makes a second run wait for the first.
        let user = operator::lock(&mut tx, email).await?;
        if let Some(zone) = time_zone {
            let saved: Value = sqlx::query_scalar(
                "SELECT CASE WHEN EXISTS (SELECT FROM public.user_preferences WHERE user_id=$1 AND preferences?'timezone')
                   THEN '{}'::jsonb ELSE public.kamille_api_write_settings($1,gen_random_uuid(),'timezone',$2,NULL,NULL) END",
            )
            .bind(&user)
            .bind(serde_json::json!({"timeZone":zone}))
            .fetch_one(&mut *tx)
            .await
            .map_err(database)?;
            accepted("kamille_api_write_settings", saved)?;
        }
        let (now, today, zone) = sqlx::query_as::<_, (NaiveDateTime, NaiveDate, String)>(
            "SELECT timezone('utc',now()), (now() AT TIME ZONE z.name)::date, z.name
               FROM (SELECT coalesce((SELECT n.name FROM public.user_preferences p
                 JOIN pg_catalog.pg_timezone_names n ON lower(n.name)=lower(p.preferences->>'timezone')
                 WHERE p.user_id=$1 LIMIT 1),'UTC') AS name) z",
        )
        .bind(&user)
        .fetch_one(&mut *tx)
        .await
        .map_err(database)?;
        let offsets = sqlx::query_as::<_, (NaiveDate, i64)>(
            "SELECT d::date, extract(epoch FROM d-((d AT TIME ZONE $2) AT TIME ZONE 'UTC'))::bigint
               FROM generate_series($1::date-$3::int,$1::date+30,interval '1 day') s(at),
                    LATERAL (SELECT at::timestamp AS d) x",
        )
        .bind(today)
        .bind(&zone)
        .bind(DAYS as i32 + 30)
        .fetch_all(&mut *tx)
        .await
        .map_err(database)?;
        Ok(Self {
            tx,
            user,
            seed,
            operations: 0,
            now,
            today,
            offsets: offsets.into_iter().collect(),
            notes: Vec::new(),
        })
    }

    /// An ID that depends only on the account, the seed and what it names.
    fn id(&self, name: &str) -> Uuid {
        let bytes = digest(&[&self.user, &self.seed.to_string(), name]);
        let rest = hex::encode(&bytes[..12]);
        // Version 4, as the app requires from its own clients.
        format!(
            "{MARK}-{}-4{}-a{}-{}",
            &rest[..4],
            &rest[4..7],
            &rest[7..10],
            &rest[10..22]
        )
        .parse()
        .expect("a formatted UUID")
    }
    fn operation(&mut self) -> Uuid {
        self.operations += 1;
        self.id(&format!("operation {}", self.operations))
    }
    /// Each area has its own numbers, so a change to one leaves the others alone.
    fn random(&self, area: &str) -> Random {
        let bytes = digest(&["random", &self.seed.to_string(), area]);
        Random(u64::from_be_bytes(bytes[..8].try_into().unwrap()))
    }
    fn day(&self, ago: i64) -> NaiveDate {
        self.today - TimeDelta::days(ago)
    }
    /// A time of day for the account, in UTC.
    fn at(&self, day: NaiveDate, minute: i64) -> NaiveDateTime {
        day.and_hms_opt(0, 0, 0).unwrap() + TimeDelta::minutes(minute)
            - TimeDelta::seconds(self.offsets.get(&day).copied().unwrap_or(0))
    }
    fn past(&self, day: NaiveDate, minute: i64) -> bool {
        self.at(day, minute) <= self.now
    }
    fn zone_offset(&self, day: NaiveDate) -> String {
        let minutes = self.offsets.get(&day).copied().unwrap_or(0) / 60;
        let sign = if minutes < 0 { '-' } else { '+' };
        format!("{sign}{:02}:{:02}", minutes.abs() / 60, minutes.abs() % 60)
    }
    async fn run(&mut self, sql: &str) -> Result<u64> {
        let done = sqlx::query(sql)
            .bind(&self.user)
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        Ok(done.rows_affected())
    }
    async fn exists(&mut self, sql: &str) -> Result<bool> {
        sqlx::query_scalar(sql)
            .bind(&self.user)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)
    }

    /// Some functions choose the ID of a new row themselves. Give those that
    /// nothing refers to yet an ID of ours, so that removal can find them.
    async fn keep_id(&mut self, table: &str, old: Uuid, name: &str) -> Result<Uuid> {
        let id = self.id(name);
        sqlx::query(&format!(
            "UPDATE public.{table} SET id=$2 WHERE id=$3 AND user_id=$1"
        ))
        .bind(&self.user)
        .bind(id)
        .bind(old)
        .execute(&mut *self.tx)
        .await
        .map_err(database)?;
        Ok(id)
    }

    fn friend_emails(&self) -> Vec<String> {
        data::FRIENDS
            .iter()
            .map(|f| friend_email(&self.user, f.handle))
            .collect()
    }

    async fn has_demo(&mut self) -> Result<bool> {
        self.exists(&format!(
            "SELECT EXISTS (SELECT FROM public.activities WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}')
                 OR EXISTS (SELECT FROM public.tasks WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}')
                 OR EXISTS (SELECT FROM public.nutrition_log_entries WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}')"
        ))
        .await
    }

    /// The functions leave a receipt for each call, so that a client can retry.
    async fn forget_receipts(&mut self) -> Result<()> {
        self.run(&format!(
            "DELETE FROM public.api_idempotency_keys WHERE user_id=$1 AND key BETWEEN '{FIRST_ID}' AND '{LAST_ID}'"
        ))
        .await?;
        sqlx::query(&format!(
            "DELETE FROM public.kamille_api_write_claims WHERE operation_id BETWEEN '{FIRST_ID}' AND '{LAST_ID}'"
        ))
        .execute(&mut *self.tx)
        .await
        .map_err(database)?;
        Ok(())
    }

    async fn remove(&mut self) -> Result<()> {
        // Deleting the friends takes their posts, likes and comments along.
        let friends = self.friend_emails();
        sqlx::query("DELETE FROM public.\"user\" WHERE email=ANY($1)")
            .bind(friends)
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        let demo = format!("BETWEEN '{FIRST_ID}' AND '{LAST_ID}'");
        let books = format!(
            "(SELECT id FROM public.books WHERE hardcover_book_id>={})",
            data::CATALOGUE
        );
        let titles = format!(
            "(SELECT id FROM public.screen_titles WHERE tmdb_id>={})",
            data::CATALOGUE
        );
        for sql in [
            format!("DELETE FROM public.activities WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.fitness_routines WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.fitness_progress_entries WHERE user_id=$1 AND id {demo}"),
            "DELETE FROM public.whoop_cycles WHERE user_id=$1 AND external_id LIKE 'demo-%'".into(),
            format!("DELETE FROM public.nutrition_log_entries WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.nutrition_water_logs WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.nutrition_days WHERE user_id=$1 AND id {demo}"),
            // A recipe counts as ours if it is made only of our foods.
            format!(
                "WITH ours AS (SELECT r.id FROM public.recipes r JOIN public.recipe_ingredients i ON i.recipe_id=r.id
                   WHERE r.user_id=$1 GROUP BY r.id HAVING bool_and(i.food_id {demo})),
                 gone AS (DELETE FROM public.nutrition_foods WHERE user_id=$1 AND source='recipe'
                   AND external_id IN (SELECT id::text FROM ours))
                 DELETE FROM public.recipes WHERE user_id=$1 AND id IN (SELECT id FROM ours)"
            ),
            format!("DELETE FROM public.nutrition_foods WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.nutrition_goals WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.nutrition_profiles WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.tasks WHERE user_id=$1 AND id {demo}"),
            // Keep a project or section that has since been put to real use.
            format!(
                "DELETE FROM public.task_sections s WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.tasks WHERE section_id=s.id)"
            ),
            format!(
                "DELETE FROM public.task_projects p WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.tasks WHERE project_id=p.id)
                   AND NOT EXISTS (SELECT FROM public.task_sections WHERE project_id=p.id)"
            ),
            format!(
                "DELETE FROM public.task_labels l WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.tasks WHERE user_id=$1 AND l.name=ANY(labels))"
            ),
            format!("DELETE FROM public.reading_entries WHERE user_id=$1 AND book_id IN {books}"),
            format!("DELETE FROM public.watch_entries WHERE user_id=$1 AND title_id IN {titles}"),
            format!("DELETE FROM public.integration_accounts WHERE user_id=$1 AND id {demo}"),
            // These have no ID. The app itself never writes a day before the
            // account existed.
            "DELETE FROM public.streak_days WHERE user_id=$1
               AND day<(SELECT created_at::date FROM public.\"user\" WHERE id=$1)"
                .into(),
            format!(
                "UPDATE public.user_preferences SET preferences=preferences-'weeklyGoals'
                 WHERE user_id=$1 AND preferences#>'{{weeklyGoals,tasks,targets}}' @> '[{{\"target\":{}}}]'",
                fill::TASK_TARGET
            ),
        ] {
            self.run(&sql).await?;
        }
        // Other accounts may have demo data, too.
        for sql in [
            format!(
                "DELETE FROM public.books b WHERE id IN {books} AND NOT EXISTS (SELECT FROM public.reading_entries WHERE book_id=b.id)"
            ),
            format!(
                "DELETE FROM public.screen_titles t WHERE id IN {titles} AND NOT EXISTS (SELECT FROM public.watch_entries WHERE title_id=t.id)"
            ),
        ] {
            sqlx::query(&sql)
                .execute(&mut *self.tx)
                .await
                .map_err(database)?;
        }
        // Tell the apps that their copy of the tasks is out of date.
        self.run("UPDATE public.task_changes SET revision=revision+1 WHERE user_id=$1")
            .await?;
        self.forget_receipts().await
    }
}

/// An address that can never receive mail (RFC 2606), different for each account.
fn friend_email(user: &str, handle: &str) -> String {
    let tag = hex::encode(&digest(&["friends", user])[..8]);
    format!("{handle}-{tag}@demo.invalid")
}

/// Add the demo data to an account, in one transaction.
pub async fn seed(pool: &PgPool, options: Options<'_>) -> Result<Outcome> {
    let mut s = Seeder::new(pool, options.email, options.seed, options.time_zone).await?;
    if s.has_demo().await? {
        return Ok(Outcome::Unchanged);
    }
    // A change here would be sent to Todoist or Hevy, and an import would mix
    // with the demo days. There is no safe way to force this.
    if s.exists(
        "SELECT EXISTS (SELECT FROM public.integration_accounts WHERE user_id=$1 AND deleted_at IS NULL
           AND status<>'revoked')
         OR EXISTS (SELECT FROM public.apple_health_connections WHERE user_id=$1)",
    )
    .await?
    {
        return Err("This account has a connected service. Use another account.".into());
    }
    if !options.force && s.has_data().await? {
        return Err(
            "This account already has data. Use another account, or add --force to put the demo data next to it."
                .into(),
        );
    }
    s.fill().await?;
    s.forget_receipts().await?;
    let counts = s.counts().await?;
    s.tx.commit().await.map_err(database)?;
    Ok(Outcome::Added(counts))
}

/// Remove what [`seed`] added, and nothing else.
pub async fn remove(pool: &PgPool, email: &str) -> Result<Outcome> {
    let mut s = Seeder::new(pool, email, 0, None).await?;
    if !s.has_demo().await? {
        return Ok(Outcome::NothingToRemove);
    }
    s.remove().await?;
    s.tx.commit().await.map_err(database)?;
    Ok(Outcome::Removed)
}

/// Demo data ages: a week later "today" is empty. Replace it in one step.
pub async fn refresh(pool: &PgPool, options: Options<'_>) -> Result<Outcome> {
    let mut s = Seeder::new(pool, options.email, options.seed, options.time_zone).await?;
    if !s.has_demo().await? {
        return Err("This account has no demo data to refresh.".into());
    }
    s.remove().await?;
    s.fill().await?;
    s.forget_receipts().await?;
    let counts = s.counts().await?;
    s.tx.commit().await.map_err(database)?;
    Ok(Outcome::Added(counts))
}

impl Seeder {
    async fn has_data(&mut self) -> Result<bool> {
        self.exists(
            "SELECT EXISTS (SELECT FROM public.activities WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.fitness_routines WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.fitness_progress_entries WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.whoop_cycles WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.nutrition_log_entries WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.nutrition_water_logs WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.nutrition_foods WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.nutrition_profiles WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.recipes WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.tasks WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.task_projects WHERE user_id=$1 AND NOT is_inbox)
              OR EXISTS (SELECT FROM public.reading_entries WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.watch_entries WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.bowel_movements WHERE user_id=$1)
              OR EXISTS (SELECT FROM public.follows WHERE follower_id=$1 OR followed_id=$1)",
        )
        .await
    }

    async fn counts(&mut self) -> Result<Vec<(&'static str, i64)>> {
        let friends = self.friend_emails();
        let mut counts = Vec::new();
        for (label, sql) in [
            (
                "sleep and recovery days",
                "public.whoop_cycles WHERE user_id=$1",
            ),
            (
                "workouts and activities",
                "public.activities WHERE user_id=$1",
            ),
            (
                "sets",
                "public.activity_sets s JOIN public.activities a ON a.id=s.activity_id WHERE a.user_id=$1",
            ),
            ("routines", "public.fitness_routines WHERE user_id=$1"),
            (
                "body check-ins",
                "public.fitness_progress_entries WHERE user_id=$1",
            ),
            (
                "foods",
                "public.nutrition_foods WHERE user_id=$1 AND source='custom'",
            ),
            ("recipes", "public.recipes WHERE user_id=$1"),
            (
                "food log entries",
                "public.nutrition_log_entries WHERE user_id=$1",
            ),
            (
                "water entries",
                "public.nutrition_water_logs WHERE user_id=$1",
            ),
            ("task projects", "public.task_projects WHERE user_id=$1"),
            ("tasks", "public.tasks WHERE user_id=$1"),
            (
                "task completions",
                "public.task_completions WHERE user_id=$1",
            ),
            ("books", "public.reading_entries WHERE user_id=$1"),
            ("films and shows", "public.watch_entries WHERE user_id=$1"),
            ("film diary entries", "public.watch_logs WHERE user_id=$1"),
            ("episodes", "public.watch_episode_plays WHERE user_id=$1"),
            (
                "plays",
                "public.spotify_plays p JOIN public.integration_accounts a ON a.id=p.account_id WHERE a.user_id=$1",
            ),
            ("friends", "public.follows WHERE follower_id=$1"),
        ] {
            let n = sqlx::query_scalar(&format!("SELECT count(*) FROM {sql}"))
                .bind(&self.user)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(database)?;
            counts.push((label, n));
        }
        for (label, sql) in [
            ("posts by friends", "SELECT (SELECT count(*) FROM public.activities a JOIN friends f ON f.id=a.user_id)
                +(SELECT count(*) FROM public.watch_logs l JOIN friends f ON f.id=l.user_id)
                +(SELECT count(*) FROM public.reading_entries e JOIN friends f ON f.id=e.user_id)
                +(SELECT count(*) FROM public.recipes r JOIN friends f ON f.id=r.user_id)"),
            ("likes and comments", "SELECT (SELECT count(*) FROM public.activity_likes l JOIN public.activities a ON a.id=l.activity_id
                  WHERE a.user_id=$2 OR a.user_id IN (SELECT id FROM friends))
                +(SELECT count(*) FROM public.activity_comments l JOIN public.activities a ON a.id=l.activity_id
                  WHERE a.user_id=$2 OR a.user_id IN (SELECT id FROM friends))
                +(SELECT count(*) FROM public.feed_update_likes WHERE owner_id=$2 OR owner_id IN (SELECT id FROM friends))
                +(SELECT count(*) FROM public.feed_update_comments WHERE owner_id=$2 OR owner_id IN (SELECT id FROM friends))"),
        ] {
            let n = sqlx::query_scalar(&format!(
                "WITH friends AS (SELECT id FROM public.\"user\" WHERE email=ANY($1) AND $2::text IS NOT NULL) {sql}"
            ))
            .bind(&friends)
            .bind(&self.user)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
            counts.push((label, n));
        }
        Ok(counts)
    }
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

fn millis(at: NaiveDateTime) -> i64 {
    DateTime::<Utc>::from_naive_utc_and_offset(at, Utc).timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let mut a = Random(7);
        let mut b = Random(7);
        let first = (0..50).map(|_| a.between(-3, 9)).collect::<Vec<_>>();
        assert_eq!(first, (0..50).map(|_| b.between(-3, 9)).collect::<Vec<_>>());
        assert!(first.iter().all(|n| (-3..=9).contains(n)));
        assert_ne!(
            first,
            (0..50)
                .map(|_| Random(8).between(-3, 9))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn friends_differ_by_account_and_cannot_receive_mail() {
        let a = friend_email("one", "maya");
        assert!(a.ends_with("@demo.invalid"));
        assert_ne!(a, friend_email("two", "maya"));
    }

    #[test]
    fn the_recipes_and_meals_use_foods_that_exist() {
        let known = |key: &str| data::FOODS.iter().any(|f| f.key == key);
        for (key, _) in data::RECIPES.iter().flat_map(|r| r.lines) {
            assert!(known(key), "{key}");
        }
        for meals in [data::BREAKFASTS, data::LUNCHES, data::SNACKS] {
            for (key, _) in meals.iter().copied().flatten() {
                assert!(known(key), "{key}");
            }
        }
    }
}
