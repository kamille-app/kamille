//! `kamille demo-seed` fills one account with invented data for development,
//! screenshots and people who evaluate an installation.
//!
//! The data goes through the database functions that the API and its workers
//! call, with the same checks. Each place that writes a row directly says why
//! no function can do it. No provider is contacted, and no file is stored.
mod command;
mod data;
mod fill;

pub use command::Command;

use crate::identity::demo_people;
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// The first eight digits of every ID that the seed chooses. They make a demo
/// row recognizable later, without a table that remembers what was added.
const MARK: &str = "5eedda7a";
const FIRST_ID: &str = "5eedda7a-0000-0000-0000-000000000000";
const LAST_ID: &str = "5eedda7a-ffff-ffff-ffff-ffffffffffff";
/// How far back the data goes.
const DAYS: i64 = 120;
/// When the catalogue may refresh a demo book or film: never. See `keep_catalogue`.
const NEVER: NaiveDate = NaiveDate::from_ymd_opt(2999, 1, 1).unwrap();

type Result<T> = std::result::Result<T, String>;

/// Tables that refer to an account and can have rows before it was used: how
/// somebody signs in, settings, and bookkeeping. A row anywhere else is data,
/// also in a table that is added later. An Inbox alone is no data either.
const NOT_DATA: &[&str] = &[
    "account",
    "account_feature_flags",
    "api_idempotency_keys",
    "kamille_api_mail_jobs",
    "push_budgets",
    "push_devices",
    "session",
    "streak_days",
    "task_changes",
    "task_view_options",
    "user_preferences",
    "user_social_settings",
];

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
    /// The account's time zone, by its name in PostgreSQL.
    zone: String,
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

/// An ID that depends only on the account, the seed and what it names.
fn marked(user: &str, seed: u64, name: &str) -> Uuid {
    let rest = hex::encode(&digest(&[user, &seed.to_string(), name])[..12]);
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

impl Seeder {
    async fn new(
        mut tx: Transaction<'static, Postgres>,
        user: String,
        seed: u64,
        time_zone: Option<&str>,
    ) -> Result<Self> {
        if let Some(zone) = time_zone {
            let saved: Value = sqlx::query_scalar(
                "SELECT CASE WHEN EXISTS (SELECT FROM public.user_preferences WHERE user_id=$1 AND preferences?'timezone')
                   THEN '{}'::jsonb ELSE public.kamille_api_write_settings($1,$3,'timezone',$2,NULL,NULL) END",
            )
            .bind(&user)
            .bind(serde_json::json!({"timeZone":zone}))
            .bind(marked(&user, seed, "time zone"))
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
            zone,
            offsets: offsets.into_iter().collect(),
            notes: Vec::new(),
        })
    }

    fn id(&self, name: &str) -> Uuid {
        marked(&self.user, self.seed, name)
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

    /// Some functions choose the ID of a new row themselves. Nothing refers to
    /// the row yet, so give it an ID of ours, by which removal can find it.
    /// Written directly, because the app never changes an ID.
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

    /// Demo books and films have numbers that no provider uses. A refresh would
    /// ask TMDB for them, get no answer and clear their year, genre and episodes.
    /// It skips whatever is newer than itself, so the seed dates them in a far
    /// future when it is done, and back to now before it stores them again.
    /// Written directly, because the functions only take the current time.
    async fn keep_catalogue(&mut self, until: NaiveDateTime) -> Result<()> {
        for sql in [
            "UPDATE public.books SET details_fetched_at=$2 WHERE hardcover_book_id>=$1",
            "UPDATE public.screen_titles SET fetched_at=$2,detail_fetched_at=$2,refresh_attempted_at=$2,
                movie_credits_at=CASE WHEN kind='movie' THEN $2 END WHERE tmdb_id>=$1",
            "UPDATE public.screen_seasons s SET fetched_at=$2,episodes_fetched_at=$2
               FROM public.screen_titles t WHERE t.id=s.title_id AND t.tmdb_id>=$1",
            "UPDATE public.screen_episodes e SET fetched_at=$2
               FROM public.screen_titles t WHERE t.id=e.title_id AND t.tmdb_id>=$1",
        ] {
            sqlx::query(sql)
                .bind(data::CATALOGUE)
                .bind(until)
                .execute(&mut *self.tx)
                .await
                .map_err(database)?;
        }
        Ok(())
    }

    /// Goals, settings and days of a streak have no ID of ours. Note on our own
    /// Whoop connection what was added, for `remove`. The note stays there if
    /// somebody connects or disconnects Whoop.
    async fn note(&mut self, key: &str, value: Value) -> Result<()> {
        sqlx::query("UPDATE public.integration_accounts SET settings=settings||jsonb_build_object($2::text,$3::jsonb) WHERE id=$1")
            .bind(self.id(fill::WHOOP))
            .bind(key)
            .bind(value)
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        Ok(())
    }

    fn friend_emails(&self) -> Vec<String> {
        data::FRIENDS
            .iter()
            .map(|f| friend_email(&self.user, f.handle))
            .collect()
    }

    /// The number that the demo data of this account was made from.
    async fn noted_seed(&mut self) -> Result<Option<u64>> {
        let noted = sqlx::query_scalar::<_, String>(&format!(
            "SELECT settings->>'demoSeed' FROM public.integration_accounts
              WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}' AND settings?'demoSeed'"
        ))
        .bind(&self.user)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(database)?;
        Ok(noted.and_then(|seed| seed.parse().ok()))
    }

    /// The friends count too: somebody may have deleted the rest in the app.
    async fn has_demo(&mut self) -> Result<bool> {
        // Only letters, digits and signs that an address of ours can have.
        let friends = self.friend_emails().join("','");
        self.exists(&format!(
            "SELECT EXISTS (SELECT FROM public.\"user\" WHERE email IN ('{friends}') AND $1::text IS NOT NULL)
                 OR EXISTS (SELECT FROM public.activities WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}')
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

    /// Written directly: the app's functions delete one row at a time, keep a
    /// deleted task or food for undo, and could not tell our rows from others.
    /// Every statement names this account and our IDs.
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
        // Put a switch back as it was, if it is still off.
        let notice = |path: &str, was: &str| {
            format!(
                "UPDATE public.user_preferences p SET preferences=CASE jsonb_typeof(a.settings#>'{{demoNotice,{was}}}')
                    WHEN 'null' THEN preferences #- '{path}'
                    ELSE jsonb_set(preferences,'{path}',a.settings#>'{{demoNotice,{was}}}') END
                   FROM public.integration_accounts a WHERE p.user_id=$1 AND a.user_id=$1 AND a.id {demo}
                    AND a.settings?'demoNotice' AND p.preferences#>'{path}'='false'"
            )
        };
        let empty = |path: &str| {
            format!(
                "UPDATE public.user_preferences p SET preferences=preferences #- '{path}'
                   FROM public.integration_accounts a WHERE p.user_id=$1 AND a.user_id=$1 AND a.id {demo}
                    AND a.settings?'demoNotice' AND p.preferences#>'{path}'='{{}}'"
            )
        };
        // Only what still searches by itself. A picture that the person chose
        // stays, and so does one for a food that they logged themselves.
        let pictures = |keys: &str| {
            format!(
                "DELETE FROM public.nutrition_user_food_pictures p WHERE user_id=$1 AND choice='auto' AND food_key IN ({keys})
                   AND NOT EXISTS (SELECT FROM public.nutrition_log_entries WHERE user_id=$1 AND food_key=p.food_key
                     AND deleted_at IS NULL AND id NOT {demo})"
            )
        };
        let our_plan = format!(
            "EXISTS (SELECT FROM public.nutrition_profiles WHERE user_id=$1 AND id {demo})"
        );
        let recipes = data::RECIPES
            .iter()
            .map(|r| format!("'{}'", r.name.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(",");
        for sql in [
            format!("DELETE FROM public.activities WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.fitness_routines WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.fitness_progress_entries WHERE user_id=$1 AND id {demo}"),
            "DELETE FROM public.whoop_cycles WHERE user_id=$1 AND external_id LIKE 'demo-%'".into(),
            // With product pictures on, a job looks up a picture for each food name,
            // and asks again later if there was none. First take the names that are
            // in the log now, and after the log those that the job adds meanwhile
            // or that somebody has since changed there.
            pictures(&format!(
                "SELECT food_key FROM public.nutrition_log_entries WHERE user_id=$1 AND id {demo} AND food_key IS NOT NULL"
            )),
            format!("DELETE FROM public.nutrition_log_entries WHERE user_id=$1 AND id {demo}"),
            pictures(&format!("VALUES ('{}')", picture_keys().join("'),('"))),
            format!("DELETE FROM public.nutrition_water_logs WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.nutrition_days WHERE user_id=$1 AND id {demo}"),
            // The app chooses a recipe's ID, and its food refers to that. It is
            // ours if it has one of our names and is made only of our foods.
            format!(
                "WITH ours AS (SELECT r.id FROM public.recipes r JOIN public.recipe_ingredients i ON i.recipe_id=r.id
                   WHERE r.user_id=$1 AND r.name IN ({recipes}) GROUP BY r.id HAVING bool_and(i.food_id {demo})),
                 gone AS (DELETE FROM public.nutrition_foods WHERE user_id=$1 AND source='recipe'
                   AND external_id IN (SELECT id::text FROM ours))
                 DELETE FROM public.recipes WHERE user_id=$1 AND id IN (SELECT id FROM ours)"
            ),
            format!("DELETE FROM public.nutrition_foods WHERE user_id=$1 AND id {demo}"),
            // A new goal or programme belongs to the plan it changed, and is of no
            // use without it. The app moves the programme to a new goal, so its row
            // does not go with the old one.
            format!("DELETE FROM public.nutrition_programs WHERE user_id=$1 AND (id {demo} OR {our_plan})"),
            format!("DELETE FROM public.nutrition_goals WHERE user_id=$1 AND (id {demo} OR {our_plan})"),
            format!("DELETE FROM public.nutrition_profiles WHERE user_id=$1 AND id {demo}"),
            format!("DELETE FROM public.tasks WHERE user_id=$1 AND id {demo}"),
            // Keep a project or section that has since been put to real use. `kept`
            // finds it again. A project takes the projects inside it along, so keep
            // those around one that is in use, too.
            format!(
                "DELETE FROM public.task_sections s WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.tasks WHERE section_id=s.id)"
            ),
            format!(
                "WITH RECURSIVE used(id,parent) AS (
                   SELECT id,parent_project_id FROM public.task_projects p WHERE user_id=$1 AND (id NOT {demo}
                       OR EXISTS (SELECT FROM public.tasks WHERE project_id=p.id)
                       OR EXISTS (SELECT FROM public.task_sections WHERE project_id=p.id))
                   UNION SELECT p.id,p.parent_project_id FROM public.task_projects p JOIN used ON p.id=used.parent)
                 DELETE FROM public.task_projects WHERE user_id=$1 AND id {demo} AND id NOT IN (SELECT id FROM used)"
            ),
            format!(
                "DELETE FROM public.task_labels l WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.tasks WHERE user_id=$1 AND l.name=ANY(labels))"
            ),
            format!("DELETE FROM public.reading_entries WHERE user_id=$1 AND book_id IN {books}"),
            format!("DELETE FROM public.watch_entries WHERE user_id=$1 AND title_id IN {titles}"),
            // Days have no ID. `streak` noted on our connection which it added.
            format!(
                "DELETE FROM public.streak_days s USING public.integration_accounts a WHERE s.user_id=$1
                   AND a.user_id=$1 AND a.id {demo} AND s.day BETWEEN (a.settings#>>'{{demoStreak,0}}')::date
                   AND (a.settings#>>'{{demoStreak,1}}')::date"
            ),
            // Goals and settings have no ID either. `tasks` and `quiet_check_in`
            // noted theirs in the same place. A goal that was changed since stays,
            // and so does a notice that somebody switched on again.
            format!(
                "UPDATE public.user_preferences p SET preferences=preferences-'weeklyGoals'
                   FROM public.integration_accounts a WHERE p.user_id=$1 AND a.user_id=$1 AND a.id {demo}
                    AND (p.preferences->'weeklyGoals')-'pausedWeeks'=a.settings->'demoGoals'"
            ),
            notice("{notifications,checkInReady}", "email"),
            notice("{notifications,inApp,checkInReady}", "inApp"),
            empty("{notifications,inApp}"),
            empty("{notifications}"),
            // The caller has made sure that no connection has keys. Should one
            // have them after all, it is real, and the notes above stay with it.
            format!(
                "DELETE FROM public.integration_accounts a WHERE user_id=$1 AND id {demo}
                   AND NOT EXISTS (SELECT FROM public.integration_credentials WHERE account_id=a.id)"
            ),
            // Todoist and Hardcover may have been connected for a while. What
            // they keep about a row has no foreign key, and a later sync fails
            // on a link to a task that is gone.
            "WITH gone AS (DELETE FROM public.todoist_links l WHERE user_id=$1
                AND NOT EXISTS (SELECT FROM public.tasks WHERE l.kind='task' AND id=l.local_id)
                AND NOT EXISTS (SELECT FROM public.task_projects WHERE l.kind='project' AND id=l.local_id)
                AND NOT EXISTS (SELECT FROM public.task_sections WHERE l.kind='section' AND id=l.local_id)
                AND NOT EXISTS (SELECT FROM public.task_labels WHERE l.kind='label' AND id=l.local_id)
                AND NOT EXISTS (SELECT FROM public.task_filters WHERE l.kind='filter' AND id=l.local_id)
              RETURNING kind,remote_id)
             DELETE FROM public.todoist_comments WHERE user_id=$1
                AND remote_task_id IN (SELECT remote_id FROM gone WHERE kind='task')"
                .into(),
            "DELETE FROM public.reading_links l WHERE user_id=$1
                AND NOT EXISTS (SELECT FROM public.reading_entries WHERE l.kind='entry' AND id=l.local_id)
                AND NOT EXISTS (SELECT FROM public.reading_sessions WHERE l.kind='session' AND id=l.local_id)"
                .into(),
        ] {
            self.run(&sql).await?;
        }
        remove_catalogue(&mut self.tx).await?;
        // Tell the apps that their copy of the tasks is out of date.
        self.run("UPDATE public.task_changes SET revision=revision+1 WHERE user_id=$1")
            .await?;
        self.forget_receipts().await
    }
}

/// The names under which the app keeps pictures of the demo foods. The program
/// has the rule for any name, and its tests compare the two.
#[doc(hidden)]
pub fn picture_keys() -> Vec<String> {
    let foods = data::FOODS.iter().map(|f| f.name);
    foods
        .chain(data::RECIPES.iter().map(|r| r.name))
        .map(|name| name.to_lowercase().replace(',', ""))
        .collect()
}

/// Names of the demo foods and recipes, as they are in the food log.
#[doc(hidden)]
pub fn food_names() -> Vec<&'static str> {
    let foods = data::FOODS.iter().map(|f| f.name);
    foods.chain(data::RECIPES.iter().map(|r| r.name)).collect()
}

/// Whether a number of the book or film catalogue belongs to a demo title.
pub(crate) fn is_demo_title(number: i64) -> bool {
    number >= i64::from(data::CATALOGUE)
}

const FRIEND_DOMAIN: &str = "@demo.invalid";

/// An address that can never receive mail (RFC 2606), different for each account.
fn friend_email(user: &str, handle: &str) -> String {
    let tag = hex::encode(&digest(&["friends", user])[..8]);
    format!("{handle}-{tag}{FRIEND_DOMAIN}")
}
fn is_friend_email(email: &str) -> bool {
    let Some((handle, tag)) = email
        .strip_suffix(FRIEND_DOMAIN)
        .and_then(|name| name.split_once('-'))
    else {
        return false;
    };
    data::FRIENDS.iter().any(|f| f.handle == handle)
        && tag.len() == 16
        && tag.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Demo books and films that no shelf uses any more. Another account may have
/// demo data, too, or may have added one of them.
async fn remove_catalogue(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    for sql in [
        "DELETE FROM public.books b WHERE hardcover_book_id>=$1
           AND NOT EXISTS (SELECT FROM public.reading_entries WHERE book_id=b.id)",
        "DELETE FROM public.screen_titles t WHERE tmdb_id>=$1
           AND NOT EXISTS (SELECT FROM public.watch_entries WHERE title_id=t.id)",
    ] {
        sqlx::query(sql)
            .bind(data::CATALOGUE)
            .execute(&mut **tx)
            .await
            .map_err(database)?;
    }
    Ok(())
}

/// Deleting an account in the app also deletes its demo data, but not the two
/// friends, who are accounts of their own, nor the shared books and films. Find
/// friends whose account is gone: their address no longer fits any account.
async fn remove_orphans(tx: &mut Transaction<'_, Postgres>) -> Result<u64> {
    let users = sqlx::query_as::<_, (String, String)>("SELECT id,email FROM public.\"user\"")
        .fetch_all(&mut **tx)
        .await
        .map_err(database)?;
    let expected = users
        .iter()
        .flat_map(|(id, _)| data::FRIENDS.iter().map(|f| friend_email(id, f.handle)))
        .collect::<HashSet<_>>();
    let orphans = users
        .into_iter()
        .filter(|(_, email)| is_friend_email(email) && !expected.contains(email))
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    let gone = sqlx::query("DELETE FROM public.\"user\" WHERE id=ANY($1)")
        .bind(orphans)
        .execute(&mut **tx)
        .await
        .map_err(database)?;
    remove_catalogue(tx).await?;
    Ok(gone.rows_affected())
}

impl Seeder {
    /// Whether any connection has keys to a service. The demo connections have
    /// none. Somebody who connects Whoop later gets the row of the demo one, with
    /// its ID, so only the keys tell which of the two it is.
    async fn has_credentials(&mut self) -> Result<bool> {
        self.exists(
            "SELECT EXISTS (SELECT FROM public.integration_credentials c
               JOIN public.integration_accounts a ON a.id=c.account_id WHERE a.user_id=$1)",
        )
        .await
    }

    /// Whether a change could be sent to a service. An ended connection to
    /// Whoop or Spotify is also in the way, as an account has only one of each.
    async fn is_connected(&mut self) -> Result<bool> {
        if self.has_credentials().await? {
            return Ok(true);
        }
        self.exists(&format!(
            "SELECT EXISTS (SELECT FROM public.integration_accounts WHERE user_id=$1
               AND id NOT BETWEEN '{FIRST_ID}' AND '{LAST_ID}'
               AND ((deleted_at IS NULL AND status<>'revoked') OR provider_slug IN ('whoop','spotify')))
             OR EXISTS (SELECT FROM public.apple_health_connections WHERE user_id=$1)"
        ))
        .await
    }

    /// Whether the account has a nutrition plan that the seed must not touch.
    async fn has_plan(&mut self) -> Result<bool> {
        self.exists(
            "SELECT EXISTS (SELECT FROM public.nutrition_profiles WHERE user_id=$1)
                 OR EXISTS (SELECT FROM public.nutrition_goals WHERE user_id=$1)",
        )
        .await
    }

    /// Whether any table has a row of this account that the seed did not add.
    async fn has_data(&mut self) -> Result<bool> {
        let columns = sqlx::query_as::<_, (String, String)>(
            "SELECT c.relname::text,a.attname::text FROM pg_constraint k
               JOIN pg_class c ON c.oid=k.conrelid
               JOIN pg_attribute a ON a.attrelid=k.conrelid AND a.attnum=k.conkey[1]
              WHERE k.contype='f' AND k.confrelid='public.\"user\"'::regclass
                AND c.relnamespace='public'::regnamespace AND c.relname<>ALL($1) ORDER BY 1,2",
        )
        .bind(NOT_DATA)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(database)?;
        for (table, column) in columns {
            let but = if table == "task_projects" {
                " AND NOT is_inbox"
            } else {
                ""
            };
            if self
                .exists(&format!(
                    "SELECT EXISTS (SELECT FROM public.\"{table}\" WHERE \"{column}\"=$1{but})"
                ))
                .await?
            {
                return Ok(true);
            }
        }
        Ok(false)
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
        assert!(is_friend_email(&a));
        for other in [
            "maya@demo.invalid",
            "demo@demo.invalid",
            "maya-0123456789abcdef@example.test",
            "alex-0123456789abcdef@demo.invalid",
            "maya-0123456789abcdeg@demo.invalid",
        ] {
            assert!(!is_friend_email(other), "{other}");
        }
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
