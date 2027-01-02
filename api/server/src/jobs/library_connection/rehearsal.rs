//! What the worker asks Hardcover and Todoist when somebody connects or disconnects
//! them, and what it leaves in the database, whole. `rehearsal.txt` holds it, a line for
//! each request and row, so a move of the code shows any difference.
//! `scripts/queue-maintenance.sh` prepares the database.
use super::{super::effects, *};
use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use kamille_platform::outside;
use regex::{Captures, Regex};
use sqlx::{ConnectOptions, Connection, PgConnection, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    env,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

const SERVICES: [&str; 2] = ["hardcover", "todoist"];
/// Everything that these jobs change.
const TABLES: [&str; 10] = [
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "kamille_api_sync_jobs",
    "kamille_api_provider_jobs",
    "reading_links",
    "todoist_links",
    "task_sync_log",
    "notifications",
];
/// Two people with both services, who have synced, and have a sync that runs and one that
/// waits. One of them has to connect again. `$1` is the start, `$2` to `$5` are the keys.
const PEOPLE: &str = "WITH a AS (INSERT INTO integration_accounts(user_id,provider_slug,external_account_id,status,scopes,last_error,settings,last_synced_at,created_at,updated_at)
     SELECT u,s,CASE u WHEN 'me' THEN '7' ELSE '8' END,CASE u WHEN 'me' THEN 'error' ELSE 'connected' END,'{old}',
       CASE u WHEN 'me' THEN 'Connect again' END,'{\"kept\":true}',t,t,t
     FROM unnest(ARRAY['me','them']) u,unnest(ARRAY['hardcover','todoist']) s,(SELECT $1::timestamp-interval '10 minutes' t) RETURNING id,user_id,provider_slug,created_at t),
   c AS (INSERT INTO integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at)
     SELECT id,'oauth',$2,$3,$4,$5,t,t,t FROM a),
   s AS (INSERT INTO integration_sync_state(account_id,mode,cursor,last_full_sync_at,last_incremental_sync_at,last_status,last_error,created_at,updated_at)
     SELECT id,'polling','{\"since\":\"old\",\"pendingPush\":{\"x\":12}}',t,t,'error','Connect again',t,t FROM a),
   r AS (INSERT INTO integration_sync_runs(account_id,status,started_at,finished_at,created_at,updated_at)
     SELECT id,status,t,CASE status WHEN 'ok' THEN t END,t,t FROM a,unnest(ARRAY['ok','running']) status),
   j AS (INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at,attempts)
     SELECT id,gen_random_uuid(),'setup',t AT TIME ZONE 'UTC',t AT TIME ZONE 'UTC'+interval '30 minutes',3 FROM a),
   n AS (INSERT INTO notifications(user_id,kind,dedupe_key,created_at) SELECT user_id,'reconnectNeeded','reconnect:'||provider_slug,t FROM a),
   b AS (INSERT INTO reading_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
     SELECT user_id,'entry',gen_random_uuid(),'4',1,t,t FROM a WHERE provider_slug='hardcover')
   INSERT INTO todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
     SELECT user_id,'task',gen_random_uuid(),'5',1,t,t FROM a WHERE provider_slug='todoist'";

enum Reply {
    Data(Value),
    Status(u16),
    Text(String),
    /// An answer that comes after the worker has stopped waiting for it.
    Late(Value),
    /// An answer that sends the worker somewhere else.
    Moved(&'static str),
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Value),
    /// Somebody else locks this until the job has ended.
    Locked(&'static str, Value),
}
use Reply::{Data, Late, Locked, Meanwhile, Moved, Status, Text};

/// What the stand-in for both services knows while a job runs.
#[derive(Default)]
struct Running {
    asked: Vec<Value>,
    replies: VecDeque<Reply>,
    others: Vec<PgConnection>,
}
type Service = (Arc<Mutex<Running>>, PgPool);

/// The keys that a service gives.
fn keys(change: Value) -> Value {
    let mut keys = json!({"access_token":"new access","refresh_token":"new refresh",
        "expires_in":7200,"token_type":"bearer","scope":"one,two  three"});
    for (name, value) in change.as_object().unwrap() {
        keys[name] = value.clone();
    }
    keys
}
/// Who the person is there.
fn person(service: &str, id: impl Into<Value>) -> Value {
    let id: Value = id.into();
    match service {
        "hardcover" => json!({"data":{"me":[{"id":id}]}}),
        _ => json!({"user":{"id":id}}),
    }
}

async fn answer(State((running, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body: Vec<u8> = to_bytes(body, 1 << 16).await.unwrap().into();
    let mut asked = json!({"request":format!("{} {}", parts.method, parts.uri)});
    for name in ["authorization", "user-agent"] {
        if let Some(value) = parts.headers.get(name) {
            asked[name] = json!(value.to_str().unwrap());
        }
    }
    asked["body"] = serde_json::from_slice(&body).unwrap_or_else(|_| {
        let form: BTreeMap<_, _> = url::form_urlencoded::parse(&body).into_owned().collect();
        json!(form)
    });
    let reply = {
        let mut running = running.lock().unwrap();
        running.asked.push(asked);
        running.replies.pop_front()
    };
    let data = match reply.unwrap_or(Status(500)) {
        Data(data) => data,
        // A body that would do, so that only the status says no.
        Status(code) => {
            let code = StatusCode::from_u16(code).unwrap();
            return (code, axum::Json(keys(json!({})))).into_response();
        }
        Text(text) => return text.into_response(),
        Moved(place) => return (StatusCode::FOUND, [("location", place)]).into_response(),
        Late(data) => {
            tokio::time::sleep(Duration::from_secs(20)).await;
            data
        }
        Meanwhile(sql, data) => {
            sqlx::raw_sql(sql).execute(&owner).await.unwrap();
            data
        }
        Locked(sql, data) => {
            let other = hold(&owner, sql).await;
            running.lock().unwrap().others.push(other);
            data
        }
    };
    axum::Json(data).into_response()
}

/// Another process that keeps what this SQL locks, until `release`.
async fn hold(owner: &PgPool, sql: &str) -> PgConnection {
    let mut other = owner.connect_options().connect().await.unwrap();
    for sql in ["BEGIN", sql] {
        sqlx::query(sql).execute(&mut other).await.unwrap();
    }
    other
}
/// The locks are gone when this returns. To end the connection only asks the database for it,
/// and a worker that comes before that finds them still there.
async fn release(mut other: PgConnection) {
    sqlx::query("ROLLBACK").execute(&mut other).await.unwrap();
    other.close().await.unwrap();
}

struct Test {
    owner: PgPool,
    worker: PgPool,
    service: Service,
    key: Key,
    start: DateTime<Utc>,
    lines: Vec<String>,
    last: HashMap<&'static str, Vec<String>>,
}
impl Test {
    async fn sql(&self, sql: &str) {
        sqlx::raw_sql(sql).execute(&self.owner).await.unwrap();
    }
    /// Something that is so before the next job, and no change by it.
    async fn before(&mut self, sql: &str) {
        self.sql(sql).await;
        let lines = self.lines.len();
        self.rows().await;
        self.lines.truncate(lines);
    }
    /// Begin again with the two people.
    async fn start(&mut self, name: &str) {
        self.sql(
            "DELETE FROM kamille_api_provider_jobs; DELETE FROM \"user\" WHERE id IN ('me','them','new');
             DELETE FROM task_sync_log; INSERT INTO \"user\"(id,name,email,created_at,updated_at)
             SELECT id,'Fixture',id||'@example.invalid',now(),now() FROM unnest(ARRAY['me','them','new']) id",
        )
        .await;
        self.start = Utc::now();
        let (access, iv) = self.key.seal("old access").unwrap();
        let (refresh, nonce) = self.key.seal("old refresh").unwrap();
        let mut people = sqlx::query(PEOPLE).bind(self.start.naive_utc());
        for text in [access, iv, refresh, nonce] {
            people = people.bind(text);
        }
        people.execute(&self.owner).await.unwrap();
        self.sql("DELETE FROM task_sync_log").await;
        let lines = self.lines.len();
        self.last.clear();
        self.rows().await;
        // Every scenario begins with the same rows.
        if lines > 0 {
            self.lines.truncate(lines);
        }
        self.lines.push(format!("# {name}"));
    }
    /// A ticket of the API, for the worker. `change` gets what is encrypted and what is not.
    async fn ticket(&mut self, who: &str, service: &str, change: impl Fn(&mut Value, &mut Value)) {
        let mut ticket =
            json!({"id":Uuid::new_v4(),"user":who,"provider":service,"operation":"link"});
        let mut packet = ticket.clone();
        packet["data"] = json!({"code":"the code"});
        if service == "hardcover" {
            packet["data"]["verifier"] = json!("Verifier-_".repeat(5)[..43]);
        }
        change(&mut packet, &mut ticket);
        if ticket["operation"] == "link" && ticket["cipher"].is_null() {
            let (cipher, nonce) = self.key.seal(&packet.to_string()).unwrap();
            ticket["cipher"] = json!(cipher);
            ticket["nonce"] = json!(nonce);
        }
        // A person has one ticket for each service.
        self.before(&format!(
            "DELETE FROM kamille_api_provider_jobs WHERE user_id='{who}' AND provider='{service}'"
        ))
        .await;
        sqlx::query(
            "INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
             SELECT id,\"user\",provider,operation,cipher,nonce
             FROM jsonb_to_record($1) t(id uuid,\"user\" text,provider text,operation text,cipher text,nonce text)",
        )
        .bind(ticket)
        .execute(&self.owner)
        .await
        .unwrap();
    }
    async fn link(&mut self, who: &str, service: &str, replies: impl IntoIterator<Item = Reply>) {
        self.ticket(who, service, |_, _| ()).await;
        self.run(replies).await;
    }
    async fn unlink(&mut self, who: &str, service: &str, reply: Reply) {
        self.ticket(who, service, |_, ticket| {
            ticket["operation"] = json!("unlink")
        })
        .await;
        self.run([reply]).await;
    }
    /// The worker looks for a ticket once.
    async fn run(&mut self, replies: impl IntoIterator<Item = Reply>) {
        self.service.0.lock().unwrap().replies = replies.into_iter().collect();
        let result = drain(&self.worker, effects::exchange, effects::revoke).await;
        let Running { asked, others, .. } = std::mem::take(&mut *self.service.0.lock().unwrap());
        for other in others {
            release(other).await;
        }
        self.lines.push(format!("The worker returns {result:?}"));
        self.lines
            .extend(asked.iter().map(|ask| format!("  {ask}")));
        self.rows().await;
    }
    /// The rows that are gone since the last job, and the new ones.
    async fn rows(&mut self) {
        let accounts: HashMap<String, String> = sqlx::query_as(
            "SELECT id::text,user_id||' at '||provider_slug FROM integration_accounts",
        )
        .fetch_all(&self.owner)
        .await
        .unwrap()
        .into_iter()
        .collect();
        for table in TABLES {
            let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
            let found: Vec<Value> = sqlx::query_scalar(&sql)
                .fetch_all(&self.owner)
                .await
                .unwrap();
            let mut rows: Vec<String> = found
                .into_iter()
                .map(|mut row| {
                    let fields = row.as_object_mut().unwrap();
                    for name in ["access_token", "refresh_token"] {
                        let take = |fields: &mut serde_json::Map<_, Value>, end| {
                            let value = fields.remove(&format!("{name}_{end}"))?;
                            value.as_str().map(str::to_owned)
                        };
                        let (cipher, iv) = (take(fields, "enc"), take(fields, "iv"));
                        if let (Some(cipher), Some(iv)) = (cipher, iv) {
                            let text = self.key.open(&cipher, &iv);
                            fields.insert(
                                name.into(),
                                text.map_or(json!("<nobody can read it>"), Value::from),
                            );
                        }
                    }
                    for name in ["xid", "local_id"] {
                        fields.remove(name);
                    }
                    for name in ["cipher", "nonce"] {
                        if fields.get(name).is_some_and(|text| !text.is_null()) {
                            fields.insert(name.into(), json!("<encrypted>"));
                        }
                    }
                    fields.retain(|_, value| !value.is_null());
                    self.name(&mut row, &accounts);
                    row.to_string()
                })
                .collect();
            rows.sort();
            let last = self.last.insert(table, rows.clone()).unwrap_or_default();
            for (mark, some, others) in [('-', &last, &rows), ('+', &rows, &last)] {
                let mut others = others.clone();
                for row in some {
                    match others.iter().position(|other| other == row) {
                        Some(same) => drop(others.swap_remove(same)),
                        None => self.lines.push(format!("  {mark} {table} {row}")),
                    }
                }
            }
        }
    }
    /// The owner instead of the id of an account, and every time as its distance to the start.
    /// What a job writes is some whole minutes from when it ran, which is a little after the
    /// start. So up to five minutes more do not count.
    fn name(&self, value: &mut Value, accounts: &HashMap<String, String>) {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)(?:\+00:00)?$").unwrap()
        });
        match value {
            Value::String(text) => {
                if let Some(owner) = accounts.get(text.as_str()) {
                    *text = owner.clone();
                } else if Uuid::parse_str(text).is_ok() {
                    *text = "<id>".into();
                }
                let named = TIME.replace(text, |found: &Captures| {
                    let time: DateTime<Utc> = format!("{}Z", &found[1]).parse().unwrap();
                    // The database keeps less of a second than the clock has.
                    let seconds = (time - self.start).num_seconds() + 1;
                    let step = if seconds < 0 { 1 } else { 5 };
                    format!("<start {:+} min>", seconds.div_euclid(step * 60) * step)
                });
                *text = named.into_owned();
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.name(item, accounts)),
            Value::Object(fields) => fields
                .values_mut()
                .for_each(|item| self.name(item, accounts)),
            _ => {}
        }
    }

    async fn connects(&mut self) {
        for service in SERVICES {
            let good = || [Data(keys(json!({}))), Data(person(service, 7))];
            self.start(&format!("{service}: a first connection")).await;
            self.link("new", service, good()).await;
            self.start(&format!("{service}: the same person connects again"))
                .await;
            self.link("me", service, good()).await;
            self.start(&format!("{service}: nothing is sent that waits"))
                .await;
            self.before("UPDATE integration_sync_state SET cursor='{\"since\":\"old\"}'")
                .await;
            self.link("me", service, good()).await;
            self.start(&format!("{service}: somebody else there, as text"))
                .await;
            let other = [Data(keys(json!({}))), Data(person(service, "9"))];
            self.link("me", service, other).await;
            self.start(&format!("{service}: connected again after the end"))
                .await;
            self.before("UPDATE integration_accounts SET status='revoked',deleted_at=created_at WHERE user_id='me'").await;
            self.link("me", service, good()).await;
            self.start(&format!("{service}: an answer with little in it"))
                .await;
            let little = keys(json!({"token_type":null,"scope":""}));
            self.link("new", service, [Data(little), Data(person(service, 7))])
                .await;
        }
        self.start("todoist: a key that does not end, and none to renew it")
            .await;
        for end in [json!(null), json!(0), json!(-5), json!("3600")] {
            let keys = keys(json!({"refresh_token":null,"expires_in":end}));
            self.link("new", "todoist", [Data(keys), Data(person("todoist", 7))])
                .await;
        }
        self.start("hardcover: no errors").await;
        let mut person = person("hardcover", 7);
        person["errors"] = json!([]);
        self.link("new", "hardcover", [Data(keys(json!({}))), Data(person)])
            .await;
    }

    /// Each of these ends the visit and changes nothing else.
    async fn services_that_fail(&mut self) {
        for service in SERVICES {
            self.start(&format!("{service}: no keys")).await;
            let here = "/api.todoist.com/api/v1/sync";
            let mut replies = vec![
                Status(400),
                Status(429),
                Status(500),
                Moved(here),
                Text("<html>".into()),
                Text(String::new()),
                Data(keys(json!({"more":"x".repeat(1 << 16)}))),
                Data(keys(json!({"access_token":null}))),
                Data(keys(json!({"access_token":""}))),
                Data(keys(json!({"expires_in":1_i64 << 31}))),
            ];
            if service == "hardcover" {
                replies.extend([
                    Data(keys(json!({"refresh_token":null}))),
                    Data(keys(json!({"expires_in":null}))),
                    Data(keys(json!({"expires_in":0}))),
                ]);
            }
            for reply in replies {
                self.link("me", service, [reply, Data(person(service, 7))])
                    .await;
            }
            self.start(&format!("{service}: nobody")).await;
            let mut replies = vec![
                Status(401),
                Status(429),
                Moved(here),
                Text("<html>".into()),
                Data(json!({})),
                Data(person(service, 0)),
                Data(person(service, "0")),
                Data(person(service, "")),
                Data(person(service, -1)),
                Data(person(service, "1".repeat(129))),
                Data(person(service, "7\u{7}")),
            ];
            if service == "hardcover" {
                let mut refused = person(service, 7);
                refused["errors"] = json!([{"message":"no"}]);
                replies.extend([
                    Data(refused),
                    Data(person(service, "name")),
                    Data(person(service, 1_i64 << 31)),
                ]);
            }
            for reply in replies {
                self.link("me", service, [Data(keys(json!({}))), reply])
                    .await;
            }
        }
        self.start("todoist: a service that takes too long").await;
        let late = [Late(keys(json!({}))), Data(person("todoist", 7))];
        self.link("me", "todoist", late).await;
        self.start("todoist: a name instead of a number, as long as it may be")
            .await;
        let name = person("todoist", "n".repeat(128));
        self.link("new", "todoist", [Data(keys(json!({}))), Data(name)])
            .await;
    }

    /// Nobody asks a service about these.
    async fn tickets_that_are_not_right(&mut self) {
        type Change = fn(&mut Value, &mut Value);
        let wrong: [(&str, &str, Change); 15] = [
            ("for somebody else", "todoist", |p, _| {
                p["user"] = json!("them")
            }),
            ("of another ticket", "todoist", |p, _| {
                p["id"] = json!(Uuid::new_v4())
            }),
            ("for the other service", "todoist", |p, _| {
                p["provider"] = json!("hardcover")
            }),
            ("for the other service", "hardcover", |p, _| {
                p["provider"] = json!("todoist")
            }),
            ("to disconnect", "todoist", |p, _| {
                p["operation"] = json!("unlink")
            }),
            ("without a person", "todoist", |p, _| {
                p["user"] = json!(null)
            }),
            ("without a code", "todoist", |p, _| p["data"] = json!({})),
            ("with a line in the code", "todoist", |p, _| {
                p["data"]["code"] = json!("a\nb")
            }),
            // Two units of UTF-16 each.
            ("with a long code", "todoist", |p, _| {
                p["data"]["code"] = json!("🎵".repeat(1024) + "a")
            }),
            ("without the secret of the browser", "hardcover", |p, _| {
                p["data"]["verifier"] = json!(null)
            }),
            ("with a short secret", "hardcover", |p, _| {
                p["data"]["verifier"] = json!("v".repeat(42))
            }),
            ("with a long secret", "hardcover", |p, _| {
                p["data"]["verifier"] = json!("v".repeat(44))
            }),
            ("with a strange secret", "hardcover", |p, _| {
                p["data"]["verifier"] = json!("v".repeat(42) + "+")
            }),
            ("that nobody can read", "todoist", |_, t| {
                t["cipher"] = json!("AAAA");
                t["nonce"] = json!("AAAA");
            }),
            ("with no text", "todoist", |_, t| t["cipher"] = json!("")),
        ];
        self.start("tickets that are not right").await;
        for (name, service, change) in wrong {
            self.lines.push(format!("{service}, {name}:"));
            self.ticket("me", service, change).await;
            self.run([Data(keys(json!({}))), Data(person(service, 7))])
                .await;
        }
        self.start("todoist: a code as long as it may be").await;
        self.ticket("new", "todoist", |packet, _| {
            packet["data"]["code"] = json!("🎵".repeat(1024));
        })
        .await;
        self.run([Data(keys(json!({}))), Data(person("todoist", 7))])
            .await;
    }

    async fn the_next_ticket(&mut self) {
        self.start("no ticket").await;
        self.run([]).await;
        self.start("the oldest ticket first, and none of these: another service, another step, taken, answered, or too old").await;
        let unlink = |_: &mut Value, ticket: &mut Value| ticket["operation"] = json!("unlink");
        let others = [
            ("them", "strava", "operation='unlink'"),
            ("them", "todoist", "operation='sync'"),
            ("them", "hardcover", "claimed=true"),
            ("new", "hardcover", "outcome='{\"result\":\"failed\"}'"),
            ("new", "todoist", "created_at=now()-interval '21 seconds'"),
        ];
        for (who, service, change) in others {
            self.ticket(who, service, unlink).await;
            self.sql(&format!("UPDATE kamille_api_provider_jobs SET {change} WHERE user_id='{who}' AND provider='{service}'")).await;
        }
        self.before("").await;
        self.ticket("me", "todoist", unlink).await;
        self.ticket("me", "hardcover", unlink).await;
        self.sql("UPDATE kamille_api_provider_jobs SET created_at=(SELECT min(created_at) FROM kamille_api_provider_jobs WHERE user_id='me')-interval '1 millisecond' WHERE user_id='me' AND provider='hardcover'").await;
        for _ in 0..3 {
            self.run([Data(json!({}))]).await;
        }

        self.start("another process has the first ticket").await;
        self.ticket("me", "todoist", unlink).await;
        self.ticket("me", "hardcover", unlink).await;
        let first = "SELECT FROM kamille_api_provider_jobs WHERE provider='todoist' FOR UPDATE";
        let other = hold(&self.owner, first).await;
        for _ in 0..2 {
            self.run([Data(json!({}))]).await;
        }
        release(other).await;
        self.run([Data(json!({}))]).await;
    }

    async fn disconnects(&mut self) {
        for service in SERVICES {
            self.start(&format!("{service}: the end, and once more"))
                .await;
            for _ in 0..2 {
                self.unlink("me", service, Data(json!({}))).await;
            }
            self.start(&format!(
                "{service}: the end when it does not answer as it should"
            ))
            .await;
            self.unlink("me", service, Status(500)).await;
            self.unlink("them", service, Moved("/elsewhere")).await;
            self.start(&format!("{service}: nobody is connected")).await;
            self.unlink("new", service, Data(json!({}))).await;
            self.start(&format!("{service}: no key, and a deleted one"))
                .await;
            self.before("DELETE FROM integration_credentials WHERE account_id IN (SELECT id FROM integration_accounts WHERE user_id='me')").await;
            self.unlink("me", service, Data(json!({}))).await;
            self.before("UPDATE integration_credentials SET deleted_at=created_at")
                .await;
            self.unlink("them", service, Data(json!({}))).await;
            self.start(&format!("{service}: a key that nobody can read"))
                .await;
            self.before("UPDATE integration_credentials SET access_token_iv=refresh_token_iv WHERE account_id IN (SELECT id FROM integration_accounts WHERE user_id='me')").await;
            self.unlink("me", service, Data(json!({}))).await;
            self.start(&format!("{service}: a connection that was deleted"))
                .await;
            self.before("UPDATE integration_accounts SET deleted_at=created_at WHERE user_id='me'")
                .await;
            self.unlink("me", service, Data(json!({}))).await;
        }
    }

    /// What changes while a service thinks, and a database that is busy.
    async fn meanwhile(&mut self) {
        let cases = [
            (
                "the page stopped waiting",
                "UPDATE kamille_api_provider_jobs SET created_at=now()-interval '56 seconds'",
            ),
            (
                "another worker answered",
                "UPDATE kamille_api_provider_jobs SET outcome='{\"result\":\"failed\"}'",
            ),
            (
                "the account was deleted",
                "DELETE FROM \"user\" WHERE id='me'",
            ),
        ];
        for (name, sql) in cases {
            self.start(&format!("todoist: meanwhile {name}")).await;
            let late = Meanwhile(sql, person("todoist", 7));
            self.link("me", "todoist", [Data(keys(json!({}))), late])
                .await;
        }
        self.start("hardcover: a slow visit that is still in time")
            .await;
        let slow = "UPDATE kamille_api_provider_jobs SET created_at=now()-interval '25 seconds'";
        let slow = Meanwhile(slow, person("hardcover", 7));
        self.link("me", "hardcover", [Data(keys(json!({}))), slow])
            .await;

        // The keys are lost then. The page says that it failed when it stops waiting.
        for service in SERVICES {
            self.start(&format!(
                "{service}: the database is busy when the keys are there, and then not"
            ))
            .await;
            let busy = Locked(
                "SELECT FROM integration_accounts FOR UPDATE",
                person(service, 7),
            );
            self.link("me", service, [Data(keys(json!({}))), busy])
                .await;
            self.run([]).await;
        }
        self.start("todoist: the database is busy at the end of a connection, and then not")
            .await;
        let other = hold(&self.owner, "SELECT FROM integration_accounts FOR UPDATE").await;
        self.unlink("me", "todoist", Data(json!({}))).await;
        release(other).await;
        self.run([Data(json!({}))]).await;
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn connections_jobs() {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        let options = options.after_connect(|db, _| {
            Box::pin(async move {
                let utc = sqlx::query("SET timezone='UTC'").persistent(false);
                utc.execute(db).await.map(|_| ())
            })
        });
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let service: Service = (Arc::default(), owner.clone());
    let app = Router::new().fallback(answer).with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    sqlx::raw_sql(
        "INSERT INTO integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
         SELECT slug,slug,'test','oauth',now(),now() FROM unnest(ARRAY['hardcover','todoist']) slug ON CONFLICT DO NOTHING",
    )
    .execute(&owner)
    .await
    .unwrap();
    let mut test = Test {
        owner,
        worker,
        service,
        key: Key::load().unwrap(),
        start: Utc::now(),
        lines: vec![],
        last: HashMap::new(),
    };
    test.connects().await;
    test.services_that_fail().await;
    test.tickets_that_are_not_right().await;
    test.the_next_ticket().await;
    test.disconnects().await;
    test.meanwhile().await;
    server.abort();
    // Behind a transaction pooler the next statement may come to another connection. These
    // two do not follow the setting today.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = sqlx::query_scalar("SELECT statement FROM pg_prepared_statements ORDER BY 1");
        let kept: Vec<String> = kept
            .persistent(false)
            .fetch_all(&test.worker)
            .await
            .unwrap();
        let known = [
            "SELECT public.kamille_worker_library_connect($1,$2)",
            "SELECT public.kamille_worker_library_ticket()",
        ];
        assert_eq!(kept, known);
    }

    let found = test.lines.join("\n") + "\n";
    let stored = include_str!("rehearsal.txt");
    if found != stored {
        let file = env::temp_dir().join("connections_jobs.txt");
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {} with rehearsal.txt.\n{}",
            file.display(),
            kamille_platform::stored::difference(stored, &found)
        );
    }
}
