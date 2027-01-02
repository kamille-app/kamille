//! What the weekly check-in leaves in the database and in the queues, whole, one job after
//! another: who is told, by what, and that a second try tells nobody twice. The stored file
//! has a line for each row and each queued job, so a move of the code shows any difference.
//! `scripts/queue-maintenance.sh` prepares the database and a Redis of its own. The plan
//! itself is calculated by the server, and `src/nutrition_jobs.rs` looks at that.
use super::{check_ins, schedules};
use bullmq::{Job, Queue, options::RedisConnectionOptions};
use chrono::NaiveDate;
use regex::{Captures, Regex};
use serde_json::{Value, json};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{collections::HashMap, env, sync::LazyLock};
use uuid::Uuid;

/// Stands for the calculation: it hands out the check-in that waits, as the real one does
/// after it has brought its numbers up to date.
struct Waiting(PgPool);
impl check_ins::Plans for Waiting {
    async fn refresh(&self, user: &str, _: NaiveDate) -> Result<Option<(Uuid, NaiveDate)>, ()> {
        if user == "fails" {
            return Err(());
        }
        let waiting = "SELECT id,scheduled_for FROM nutrition_check_ins WHERE user_id=$1 AND status='pending'";
        let waiting = sqlx::query_as(waiting).bind(user).persistent(false);
        Ok(waiting.fetch_optional(&self.0).await.unwrap())
    }
}

/// Days count from the day of the accounts, and a time is one of the clock.
struct Names(NaiveDate);
impl Names {
    fn text(&self, text: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(\d{4}-\d\d-\d\d)(T\d\d:\d\d:\d\d(\.\d+)?)?|\b\d{13}\b").unwrap()
        });
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
        });
        let named = TIME.replace_all(text, |found: &Captures| {
            let (Some(day), None) = (found.get(1), found.get(2)) else {
                return "<now>".into();
            };
            let day: NaiveDate = day.as_str().parse().unwrap();
            format!("<today {:+}>", (day - self.0).num_days())
        });
        // The fixture has ids of its own. The others are of notifications.
        let named = ID.replace_all(&named, |found: &Captures| {
            if found[0].contains("-4000-8000-0000000") {
                found[0].into()
            } else {
                "<id>".to_owned()
            }
        });
        named.into_owned()
    }
}

const TABLES: [&str; 3] = ["nutrition_check_ins", "notifications", "app_problems"];
/// What is in a table or a queue as after the last job takes one line.
struct Seen<'a> {
    owner: &'a PgPool,
    queues: [&'a Queue; 2],
    names: Names,
    last: HashMap<&'static str, Vec<String>>,
    lines: Vec<String>,
}
impl Seen<'_> {
    async fn after(&mut self, job: &str, result: Value) {
        self.lines.push(format!("{job} returns {result}"));
        for table in TABLES {
            let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
            let rows = sqlx::query_scalar::<_, Value>(&sql).persistent(false);
            let mut rows = rows.fetch_all(self.owner).await.unwrap();
            for row in &mut rows {
                let fields = row.as_object_mut().unwrap();
                // About the hour of the run, or the same in every row.
                for name in ["hour", "program_id", "previous_targets", "proposed_targets"] {
                    fields.remove(name);
                }
                fields.retain(|_, value| !value.is_null());
            }
            self.list(table, rows);
        }
        for (name, queue) in ["the queue", "the push queue"].into_iter().zip(self.queues) {
            let jobs = queue.get_jobs(&[], 0, -1, true).await.unwrap();
            let jobs = jobs.iter().map(|job| {
                json!({"name":job.name(),"id":job.id(),"data":job.data(),"options":job.opts()})
            });
            self.list(name, jobs.collect());
        }
    }
    fn list(&mut self, name: &'static str, rows: Vec<Value>) {
        let mut rows: Vec<_> = rows
            .iter()
            .map(|row| format!("  {name} {}", self.names.text(&row.to_string())))
            .collect();
        rows.sort();
        let last = self.last.remove(name).unwrap_or_default();
        let new = rows.iter().filter(|row| !last.contains(row)).cloned();
        self.lines.extend(new);
        let same = rows.iter().filter(|row| last.contains(row)).count();
        if same > 0 {
            self.lines.push(format!("  {name}: {same} as before"));
        }
        self.last.insert(name, rows);
    }
}

fn check(number: u8) -> Uuid {
    let id = format!("71700000-0000-4000-8000-{number:012}");
    id.parse().unwrap()
}

#[tokio::test]
#[ignore = "needs the database and the Redis of scripts/queue-maintenance.sh"]
async fn nutrition_jobs() {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let redis = env::var("JOBS_REDIS_URL").unwrap();
    assert!(redis.contains("@127.0.0.1:"));
    sqlx::raw_sql(include_str!("nutrition_jobs/check-ins.sql"))
        .execute(&owner)
        .await
        .unwrap();
    let today = "SELECT today FROM nutrition_jobs_clock";
    let today: NaiveDate = sqlx::query_scalar(today)
        .persistent(false)
        .fetch_one(&owner)
        .await
        .unwrap();
    let conn = RedisConnectionOptions::new().url(redis.as_str());
    let queue = schedules::connect("nutrition-jobs", &conn).await.unwrap();
    let push = schedules::connect("nutrition-push", &conn).await.unwrap();
    let plans = Waiting(owner.clone());
    let mut seen = Seen {
        owner: &owner,
        queues: [&queue, &push],
        names: Names(today),
        last: HashMap::new(),
        lines: vec![],
    };

    // Redis takes no commands for longer than the job waits. Whoever could not be told is
    // told by the next run.
    let client = redis::Client::open(redis.as_str()).unwrap();
    let mut other = client.get_multiplexed_async_connection().await.unwrap();
    let mut pause = redis::cmd("CLIENT");
    pause.arg("PAUSE").arg(600_000).arg("WRITE");
    pause.exec_async(&mut other).await.unwrap();
    let result = check_ins::run(&worker, &queue, &plans).await.unwrap();
    let mut resume = redis::cmd("CLIENT");
    resume.arg("UNPAUSE").exec_async(&mut other).await.unwrap();
    for queue in [&queue, &push] {
        // What the queue took after the job had given up.
        queue.drain(true).await.unwrap();
    }
    seen.after("check-in-notify without a queue", result).await;
    for job in ["check-in-notify", "check-in-notify again"] {
        let result = check_ins::run(&worker, &queue, &plans).await.unwrap();
        seen.after(job, result).await;
    }

    // Each alert is taken from the queue as it was put there. A job that is tried again
    // comes with the same id and, for mail, with the mark of the first try.
    let id = |number, channel| format!("check-in-alert-{}-{today}-{channel}", check(number));
    for (what, number, channel, enabled) in [
        ("push", 1, "push", true),
        ("push, tried again", 1, "push", true),
        ("push to nobody", 2, "push", true),
        ("push for who turned it off", 3, "push", true),
        ("push while the server sends none", 4, "push", false),
        ("mail", 1, "email", true),
        ("mail, tried again", 1, "email", true),
        ("mail for who turned it off", 3, "email", true),
        ("mail to an address that is not confirmed", 4, "email", true),
    ] {
        let id = id(number, channel);
        let mut job = queue.get_job(&id).await.unwrap().unwrap();
        let result = check_ins::alert(&worker, &push, &mut job, enabled).await;
        seen.after(what, result.unwrap()).await;
    }

    // What changed between the two jobs.
    for (what, sql, channel) in [
        (
            "push for a check-in that was decided",
            "UPDATE nutrition_check_ins SET status='kept' WHERE user_id='more'",
            "push",
        ),
        (
            "mail for one of another week",
            "UPDATE nutrition_check_ins SET status='pending',scheduled_for=scheduled_for-7 WHERE user_id='more'",
            "email",
        ),
        (
            "push for one that nobody was told of",
            "UPDATE nutrition_check_ins SET scheduled_for=scheduled_for+7,notified_for=NULL WHERE user_id='more'",
            "push",
        ),
    ] {
        sqlx::raw_sql(sql).execute(&owner).await.unwrap();
        let mut job = queue.get_job(&id(5, channel)).await.unwrap().unwrap();
        let result = check_ins::alert(&worker, &push, &mut job, true).await;
        seen.after(what, result.unwrap()).await;
    }

    // Jobs that this code did not make.
    let data = json!({"userId":"due","checkInId":check(1),"week":today,"channel":"push"});
    let mut extra = data.clone();
    extra["now"] = json!(true);
    let mut letter = data.clone();
    letter["channel"] = json!("letter");
    let mut theirs = data.clone();
    theirs["userId"] = json!("more");
    for (what, name, data) in [
        ("an alert with another id", "another".to_owned(), data),
        ("an alert with a field too many", id(1, "push"), extra),
        ("an alert by letter", id(1, "letter"), letter),
        ("an alert for somebody else", id(1, "push"), theirs),
    ] {
        let fields = HashMap::from([
            ("name".to_owned(), "check-in-alert".to_owned()),
            ("data".to_owned(), data.to_string()),
        ]);
        let mut job = Job::from_redis_hash(&name, &fields).unwrap();
        let result = check_ins::alert(&worker, &push, &mut job, true).await;
        seen.after(what, result.unwrap()).await;
    }

    // Behind a transaction pooler the next statement may come to another connection. These
    // jobs do not follow the setting yet. Turn this around as soon as they do.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = "SELECT count(*) FROM pg_prepared_statements";
        let kept = sqlx::raw_sql(kept).fetch_one(&worker).await.unwrap();
        assert_ne!(kept.get::<i64, _>(0), 0, "nothing stays prepared any more");
    }
    let found = seen.lines.join("\n") + "\n";
    let stored = include_str!("nutrition_jobs/check-ins.txt");
    if found != stored {
        let file = format!(
            "{}/check-ins.txt",
            env!("CARGO_MANIFEST_DIR").replace("/server", "/target")
        );
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The check-ins leave something else. Compare {file} with jobs/nutrition_jobs/check-ins.txt.\n{}",
            kamille_platform::stored::difference(stored, &found)
        );
    }
}
