//! What is left of renewed tokens when the database fails while they are saved. Most services
//! end the old tokens as soon as they give new ones. Each service has its own situations, and a
//! `tokens.txt` with what its jobs ask and what they leave.
use crate::integration_key::Key;
use axum::{
    Form, Json, Router,
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
    response::IntoResponse,
};
use kamille_platform::database::line::{Cut, Line};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    collections::HashMap,
    env,
    fmt::Debug,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::Notify, task::JoinHandle};

/// What goes wrong in the first job of a situation, while it saves the new tokens.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fault {
    None,
    /// The connection to the database ends on this side of the save.
    Lost(Cut),
    /// It ends before the save, and another process has newer tokens then.
    Renewed,
    /// The person connects again while the service answers.
    Reconnected,
    /// It ends before the save, and another process keeps the account for six seconds then.
    LostAndBusy,
    /// Another process keeps the account for four seconds, longer than one step waits.
    Busy,
    /// Another process waits for the account while the service answers. It may get it only when
    /// the new tokens are there.
    Waiting,
    /// It ends before the save, and `BESIDE` runs before the next try.
    Overtaken,
    /// The database refuses every save for three seconds, and the connection stays.
    Refusing,
    /// The same for seven seconds, which is longer than a request waits.
    RefusingLonger,
    /// The same for as long as the situation lasts.
    Never,
    /// As `Refusing`, and the database records no end of a run for six seconds.
    RefusingTheEnd,
    /// The database refuses the first three tries of the save, and the service does not take the
    /// first new token.
    Rejected,
    /// As `RefusingLonger`, and the person connects again after the first job.
    ReconnectedAfter,
    /// The one who waits for the job is gone during the save, which ends only after that.
    Closed,
    /// The stored access token has no `iv`, so no save could find what to replace.
    Nameless,
}
/// Too little for a save while another process has the account.
pub(super) const SHORT: Duration = Duration::from_secs(2);
pub(super) struct Situation<S: 'static> {
    pub name: &'static str,
    pub fault: Fault,
    pub steps: &'static [S],
}

/// What differs from service to service.
pub(super) trait Service: Sized + 'static {
    type Step: Copy + Debug + 'static;
    const SLUG: &'static str;
    const SITUATIONS: &'static [Situation<Self::Step>];
    /// The file `tokens.txt` next to the jobs.
    const STORED: &'static str;
    /// Where the service gives new tokens, and what its other addresses begin with.
    const TOKENS: &'static str;
    const DATA: &'static str;
    /// Where it ends a token that it is given.
    const ENDS: Option<&'static str> = None;
    /// Tokens that it has ended.
    const REFUSED: (u16, &'static str);
    /// More of what the person has: names and SQL, for `jsonb_build_object`. `a` is the account.
    const LEFT: &'static str;
    /// A job that can renew the tokens of an account while another one saves them.
    const BESIDE: Option<Self::Step> = None;

    /// Its jobs ask the service at this address.
    fn at(base: String) -> Self;
    /// SQL for what the person has besides the account, if these jobs follow.
    fn setup(steps: &[Self::Step]) -> String;
    /// What the jobs say to the database as they save new tokens.
    fn words(_first: Self::Step) -> &'static [&'static str] {
        &["renew", "COMMIT"]
    }
    /// What the service answers, if the token is right.
    fn data(path: &str, body: &str) -> Option<Value>;
    /// Runs a job, or lets something else happen.
    async fn step(&self, db: &PgPool, owner: &PgPool, step: Self::Step) -> Value;
}

/// A service with one person. Only the newest tokens work.
#[derive(Default)]
struct Provider {
    newest: String,
    renewed: usize,
    asked: Vec<String>,
    /// The tokens that it was asked to end. A save that is tried again asks for that whenever it
    /// gets to it, so these belong to no step.
    ended: Vec<String>,
    /// Keeps the account in the database for so long, from the next new tokens on.
    busy: Option<Duration>,
    /// Another process waits for the account, from the next new tokens on.
    waiting: bool,
    /// The database refuses to save, from the next new tokens on.
    refusing: Option<&'static str>,
    /// It refuses so many tries instead, however fast they come.
    refuses_tries: Option<u32>,
    /// It records no end either.
    refuses_ends: bool,
    /// The save waits until nobody waits for the job any more, from the next new tokens on.
    closes: bool,
    /// The person connects again, at the next new tokens.
    reconnects: bool,
    /// An access token that it does not take, although it is new.
    rejects: Option<&'static str>,
    /// Which token that process finds.
    found: Option<String>,
}
#[derive(Clone)]
struct World {
    provider: Arc<Mutex<Provider>>,
    /// The other process, for as long as it has the account.
    other: Arc<Mutex<Option<JoinHandle<()>>>>,
    /// The one who waits for the job is gone.
    closed: Arc<Notify>,
    /// What is left then is known, so the save may go on.
    seen: Arc<Notify>,
    owner: PgPool,
}
impl World {
    /// Another process works on the account.
    async fn keep(&self, time: Duration) {
        let mut tx = self.owner.begin().await.unwrap();
        sqlx::query("SELECT FROM integration_accounts FOR UPDATE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let other = tokio::spawn(async move {
            tokio::time::sleep(time).await;
            tx.rollback().await.unwrap();
        });
        *self.other.lock().unwrap() = Some(other);
    }
    /// Another process waits for the account and reads its token.
    async fn wait(&self) {
        let world = self.clone();
        let other = tokio::spawn(async move {
            let mut tx = world.owner.begin().await.unwrap();
            sqlx::query("SELECT FROM integration_accounts FOR UPDATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let sql = "SELECT access_token_enc,access_token_iv FROM integration_credentials";
            let token: (String, String) = sqlx::query_as(sql).fetch_one(&mut *tx).await.unwrap();
            world.provider.lock().unwrap().found = key().open(&token.0, &token.1);
        });
        *self.other.lock().unwrap() = Some(other);
        // It has to be there before the job goes on.
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    /// The database gives errors for a while, as a function that fails does.
    async fn refuse(&self, time: &str) {
        self.before_save(&format!(
            "CREATE TABLE refusing AS SELECT clock_timestamp()+interval '{time}' AS until"
        ), "IF clock_timestamp()<(SELECT until FROM public.refusing) THEN RAISE EXCEPTION 'not now'; END IF;")
        .await;
    }
    /// The database gives errors for so many tries. A sequence also counts those that fail.
    async fn refuse_tries(&self, tries: u32) {
        self.before_save(
            "CREATE SEQUENCE refused",
            &format!(
                "IF nextval('public.refused')<={tries} THEN RAISE EXCEPTION 'not now'; END IF;"
            ),
        )
        .await;
    }
    /// The database does not record for a while how a run has ended.
    async fn refuse_ends(&self) {
        sqlx::raw_sql(
            "CREATE FUNCTION refuse_end() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
               IF clock_timestamp()<(SELECT until+interval '3 seconds' FROM public.refusing) THEN RAISE EXCEPTION 'no end now'; END IF;
               RETURN NEW;
             END $$;
             CREATE TRIGGER refuse_end BEFORE UPDATE ON integration_sync_runs FOR EACH ROW
               WHEN (NEW.status<>OLD.status) EXECUTE FUNCTION refuse_end()",
        )
        .execute(&self.owner)
        .await
        .unwrap();
    }
    /// The job is dropped as soon as its save waits in the database.
    async fn close(&self) {
        const LOCK: &str = "pg_advisory_xact_lock(4)";
        self.before_save("SELECT", &format!("PERFORM {LOCK};"))
            .await;
        let world = self.clone();
        let mut tx = world.owner.begin().await.unwrap();
        sqlx::query(&format!("SELECT {LOCK}"))
            .execute(&mut *tx)
            .await
            .unwrap();
        let other = tokio::spawn(async move {
            let waits = "SELECT EXISTS(SELECT FROM pg_locks WHERE locktype='advisory' AND objid=4 AND NOT granted)";
            while !sqlx::query_scalar::<_, bool>(waits)
                .fetch_one(&mut *tx)
                .await
                .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            world.closed.notify_one();
            world.seen.notified().await;
            tx.rollback().await.unwrap();
        });
        *self.other.lock().unwrap() = Some(other);
    }
    /// What the database does before it changes the tokens.
    async fn before_save(&self, prepare: &str, act: &str) {
        sqlx::raw_sql(&format!(
            "{prepare};
             CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
               {act} RETURN NEW;
             END $$;
             CREATE TRIGGER refuse BEFORE UPDATE ON integration_credentials FOR EACH ROW EXECUTE FUNCTION refuse()"
        ))
        .execute(&self.owner)
        .await
        .unwrap();
    }
    /// The person connects again, which makes another connection.
    async fn reconnect(&self) {
        let name = "of the new connection";
        sqlx::query("DROP FUNCTION refuse CASCADE")
            .execute(&self.owner)
            .await
            .unwrap();
        self.store(name, 6).await;
        sqlx::query("UPDATE integration_credentials SET id=gen_random_uuid()")
            .execute(&self.owner)
            .await
            .unwrap();
        self.provider.lock().unwrap().newest = name.into();
    }
    async fn store(&self, name: &str, hours: i32) {
        let seal = |kind: &str| key().seal(&format!("{kind} {name}")).unwrap();
        let ((access, iv), (refresh, nonce)) = (seal("access"), seal("refresh"));
        sqlx::query(
            "UPDATE integration_credentials SET access_token_enc=$1,access_token_iv=$2,refresh_token_enc=$3,
               refresh_token_iv=$4,expires_at=(now() AT TIME ZONE 'UTC')+make_interval(hours=>$5)",
        )
        .bind(access)
        .bind(iv)
        .bind(refresh)
        .bind(nonce)
        .bind(hours)
        .execute(&self.owner)
        .await
        .unwrap();
    }
    /// What the person has after a job.
    async fn left<S: Service>(&self) -> String {
        let sql = format!(
            "SELECT jsonb_strip_nulls(jsonb_build_object('status',a.status,'problem',a.last_error,{},
               'runs',(SELECT jsonb_agg(concat_ws(': ',r.status,r.error) ORDER BY r.started_at) FROM integration_sync_runs r),
               'access',jsonb_build_array(c.access_token_enc,c.access_token_iv),
               'refresh',jsonb_build_array(c.refresh_token_enc,c.refresh_token_iv)))
             FROM integration_accounts a LEFT JOIN integration_credentials c ON c.account_id=a.id",
            S::LEFT
        );
        let left = sqlx::query_scalar(&sql).fetch_one(&self.owner).await;
        let mut left: Value = left.unwrap();
        for kind in ["access", "refresh"] {
            let sealed = left[kind].take();
            let token = sealed[0].as_str().zip(sealed[1].as_str());
            left[kind] = json!(token.map(|(cipher, iv)| key().open(cipher, iv).unwrap()));
        }
        left.to_string()
    }
}
async fn token<S: Service>(
    State(world): State<World>,
    Form(form): Form<HashMap<String, String>>,
) -> impl IntoResponse {
    let (answer, busy, waiting, refusing, tries, closes, reconnects, refuses_ends) = {
        let mut provider = world.provider.lock().unwrap();
        let refresh = &form["refresh_token"];
        let known = *refresh == format!("refresh {}", provider.newest);
        provider.asked.push(format!("new tokens with {refresh}"));
        if !known {
            let (status, body) = S::REFUSED;
            let status = StatusCode::from_u16(status).unwrap();
            return (status, Json(serde_json::from_str(body).unwrap()));
        }
        provider.renewed += 1;
        let name = provider.renewed.to_string();
        let answer = json!({"access_token":format!("access {name}"),
            "refresh_token":format!("refresh {name}"),"expires_in":21600});
        let reconnects = std::mem::take(&mut provider.reconnects);
        provider.newest = if reconnects {
            "of the new connection".into()
        } else {
            name
        };
        let waiting = std::mem::take(&mut provider.waiting);
        let refusing = provider.refusing.take();
        let tries = provider.refuses_tries.take();
        let closes = std::mem::take(&mut provider.closes);
        let refuses_ends = std::mem::take(&mut provider.refuses_ends);
        let busy = provider.busy.take();
        (
            answer,
            busy,
            waiting,
            refusing,
            tries,
            closes,
            reconnects,
            refuses_ends,
        )
    };
    if reconnects {
        world.store("of the new connection", 6).await;
        sqlx::query("UPDATE integration_credentials SET id=gen_random_uuid()")
            .execute(&world.owner)
            .await
            .unwrap();
    }
    if let Some(time) = refusing {
        world.refuse(time).await;
    }
    if let Some(tries) = tries {
        world.refuse_tries(tries).await;
    }
    if refuses_ends {
        world.refuse_ends().await;
    }
    if closes {
        world.close().await;
    }
    if waiting {
        world.wait().await;
    }
    if let Some(time) = busy {
        world.keep(time).await;
    }
    (StatusCode::OK, Json(answer))
}
/// Ends a token, whoever has it.
async fn end(State(world): State<World>, Form(form): Form<HashMap<String, String>>) {
    let mut provider = world.provider.lock().unwrap();
    let token = &form["token"];
    provider.ended.push(token.clone());
    if *token == format!("access {}", provider.newest) {
        provider.newest.clear();
    }
}
async fn data<S: Service>(
    State(world): State<World>,
    request: Request,
) -> Result<Json<Value>, StatusCode> {
    let (parts, body) = request.into_parts();
    let body = to_bytes(body, 65536).await.unwrap();
    let body = std::str::from_utf8(&body).unwrap();
    let token = parts.headers["authorization"].to_str().unwrap();
    let path = parts.uri.path().trim_start_matches(S::DATA);
    let mut provider = world.provider.lock().unwrap();
    provider.asked.push(format!("{path} with {token}"));
    if token != format!("Bearer access {}", provider.newest)
        || provider.rejects.is_some_and(|old| token.ends_with(old))
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    S::data(path, body).map(Json).ok_or(StatusCode::NOT_FOUND)
}
pub(super) fn key() -> Key {
    Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap()
}

/// One person, whose tokens are of yesterday.
async fn prepare<S: Service>(world: &World, situation: &Situation<S::Step>) {
    let sql = format!(
        "DROP TABLE IF EXISTS refusing; DROP SEQUENCE IF EXISTS refused; DROP FUNCTION IF EXISTS refuse CASCADE;
         DROP FUNCTION IF EXISTS refuse_end CASCADE;
         DELETE FROM \"user\" WHERE id='me';
         INSERT INTO \"user\"(id,name,email,created_at,updated_at) VALUES('me','Me','me@example.test',now(),now());
         WITH a AS (INSERT INTO integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
           VALUES('me','{}','7','connected',now(),now()) RETURNING id)
         INSERT INTO integration_credentials(account_id,kind,created_at,updated_at) SELECT id,'oauth',now(),now() FROM a;
         {}",
        S::SLUG,
        S::setup(situation.steps)
    );
    sqlx::raw_sql(&sql).execute(&world.owner).await.unwrap();
    world.store("0", -24).await;
    if situation.fault == Fault::Nameless {
        sqlx::query("UPDATE integration_credentials SET access_token_iv=NULL")
            .execute(&world.owner)
            .await
            .unwrap();
    }
    *world.provider.lock().unwrap() = Provider {
        newest: "0".into(),
        busy: (situation.fault == Fault::Busy).then_some(Duration::from_secs(4)),
        waiting: situation.fault == Fault::Waiting,
        reconnects: situation.fault == Fault::Reconnected,
        rejects: (situation.fault == Fault::Rejected).then_some("access 1"),
        refuses_tries: (situation.fault == Fault::Rejected).then_some(3),
        refuses_ends: situation.fault == Fault::RefusingTheEnd,
        refusing: match situation.fault {
            Fault::Refusing | Fault::RefusingTheEnd => Some("3 seconds"),
            Fault::RefusingLonger | Fault::ReconnectedAfter => Some("7 seconds"),
            Fault::Never => Some("1 day"),
            _ => None,
        },
        closes: situation.fault == Fault::Closed,
        ..Provider::default()
    };
}

async fn play<S: Service>(
    db: &PgPool,
    line: &Line,
    world: &World,
    service: &S,
    all: &Situation<S::Step>,
) -> String {
    prepare::<S>(world, all).await;
    let cut = match all.fault {
        Fault::Lost(cut) => Some(cut),
        Fault::Renewed | Fault::LostAndBusy | Fault::Overtaken => Some(Cut::Before),
        _ => None,
    };
    let cut = cut.map(|cut| line.cut(cut, S::words(all.steps[0])));
    let meanwhile = async {
        let Some(cut) = cut else { return };
        // The job notices the cut when all of this is done.
        let _held = cut.await.unwrap();
        match all.fault {
            Fault::Renewed => {
                world.store("of another process", 6).await;
                world.provider.lock().unwrap().newest = "of another process".into();
            }
            Fault::LostAndBusy => world.keep(Duration::from_secs(6)).await,
            Fault::Overtaken => {
                service.step(db, &world.owner, S::BESIDE.unwrap()).await;
            }
            _ => {}
        }
    };
    let mut meanwhile = Some(meanwhile);
    let mut reconnects = true;
    let mut told = format!("# {}\n", all.name);
    for &now in all.steps {
        let result = async {
            tokio::select! {
                result = service.step(db, &world.owner, now) => result,
                () = world.closed.notified() => json!("nobody waits any more"),
            }
        };
        let result = match meanwhile.take() {
            Some(meanwhile) => {
                let both = async { tokio::join!(result, meanwhile).0 };
                let both = tokio::time::timeout(Duration::from_secs(60), both).await;
                both.expect("the line was not cut")
            }
            None => result.await,
        };
        told += &format!("{now:?}: {result}\n");
        for ask in std::mem::take(&mut world.provider.lock().unwrap().asked) {
            told += &format!("  asks {ask}\n");
        }
        told += &format!("  leaves {}\n", world.left::<S>().await);
        if all.fault == Fault::ReconnectedAfter && reconnects {
            world.reconnect().await;
            reconnects = false;
        }
        let other = world.other.lock().unwrap().take();
        if let Some(other) = other {
            if all.fault == Fault::Closed {
                world.seen.notify_one();
            }
            other.await.unwrap();
        }
        if let Some(found) = world.provider.lock().unwrap().found.take() {
            told += &format!("  another process finds {found}\n");
        }
    }
    for token in std::mem::take(&mut world.provider.lock().unwrap().ended) {
        told += &format!("  asks at some time for the end of {token}\n");
    }
    told
}

/// Play the situations of a service, and compare with what is stored.
pub(super) async fn compare<S: Service>() {
    let owner = PgPoolOptions::new()
        .connect(&env::var("JOBS_OWNER_URL").unwrap())
        .await
        .unwrap();
    let line = Line::to(&env::var("JOBS_WORKER_URL").unwrap()).await;
    // As many as the jobs of a server have.
    let db = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(3))
        .connect(line.url())
        .await
        .unwrap();
    let world = World {
        provider: Arc::default(),
        other: Arc::default(),
        closed: Arc::default(),
        seen: Arc::default(),
        owner,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = S::at(format!("http://{}", listener.local_addr().unwrap()));
    let mut app = Router::new().route(S::TOKENS, axum::routing::post(token::<S>));
    if let Some(ends) = S::ENDS {
        app = app.route(ends, axum::routing::post(end));
    }
    let app = app.fallback(data::<S>).with_state(world.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut found = String::new();
    for situation in S::SITUATIONS {
        found += &play(&db, &line, &world, &service, situation).await;
    }
    server.abort();
    if found != S::STORED {
        let file = env::temp_dir().join(format!("{}_tokens.txt", S::SLUG));
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {} with the tokens.txt of {}.\n{}",
            file.display(),
            S::SLUG,
            kamille_platform::stored::difference(S::STORED, &found)
        );
    }
}
