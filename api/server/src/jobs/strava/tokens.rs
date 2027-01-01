//! What is left of renewed tokens when the database fails while they are saved, for each
//! way to renew them. Strava ends the old tokens as soon as it gives new ones.
//! `tokens.txt` holds what the jobs ask and what they leave.
use super::{rehearsal::Fixture, *};
use Step::{Check, Later, Refresh, Short, Sync};
use axum::{Form, Json, Router, extract::State, http::StatusCode, response::IntoResponse};
use kamille_platform::database::line::{Cut, Line};
use sqlx::postgres::PgPoolOptions;
use std::{
    collections::HashMap,
    env,
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;

/// What goes wrong in the first job of a situation, while it saves the new tokens.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The connection to the database ends on this side of the save.
    Lost(Cut),
    /// It ends before the save, and another process has newer tokens then.
    Renewed,
    /// It ends before the save, and another process keeps the account for five seconds then.
    LostAndBusy,
    /// Another process keeps the account for four seconds, longer than one step waits.
    Busy,
}
#[derive(Clone, Copy, Debug)]
enum Step {
    Sync,
    /// A sync that first looks whether the person has ended the access at Strava.
    Check,
    /// A sync that gets only the time of `SHORT`.
    Short,
    /// The person reads one workout anew, which gets the same time.
    Refresh,
    /// So many days pass.
    Later(i32),
}
/// Too little for a save while another process has the account.
const SHORT: Duration = Duration::from_secs(2);
struct Situation {
    name: &'static str,
    fault: Fault,
    steps: &'static [Step],
}
const SITUATIONS: &[Situation] = &[
    Situation {
        name: "sync: nothing fails",
        fault: Fault::None,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the connection ends before the save",
        fault: Fault::Lost(Cut::Before),
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the time of the run ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Short, Later(1), Sync],
    },
    Situation {
        name: "one workout: the time of the job ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Refresh, Sync],
    },
    Situation {
        name: "report: another process has the account",
        fault: Fault::Busy,
        steps: &[Check, Later(2), Check, Later(7), Check],
    },
    Situation {
        name: "report: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Check, Sync],
    },
    Situation {
        name: "report: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Check, Sync],
    },
];

/// Strava, with one person. Only the newest tokens work.
struct Strava {
    newest: String,
    renewed: usize,
    asked: Vec<String>,
    /// Keeps the account in the database for so long, from the next new tokens on.
    busy: Option<Duration>,
}
#[derive(Clone)]
struct World {
    strava: Arc<Mutex<Strava>>,
    /// The other process, for as long as it has the account.
    other: Arc<Mutex<Option<JoinHandle<()>>>>,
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
    async fn left(&self) -> String {
        let mut left: Value = sqlx::query_scalar(
            "SELECT jsonb_strip_nulls(jsonb_build_object('status',a.status,'problem',a.last_error,
               'reported',CASE WHEN a.settings?'stravaRevocationReported' THEN true END,
               'workouts',(SELECT count(*) FROM activities),
               'refreshed',(SELECT j.status FROM kamille_api_fitness_effects j),
               'runs',(SELECT jsonb_agg(concat_ws(': ',r.status,r.error) ORDER BY r.started_at) FROM integration_sync_runs r),
               'access',jsonb_build_array(c.access_token_enc,c.access_token_iv),
               'refresh',jsonb_build_array(c.refresh_token_enc,c.refresh_token_iv)))
             FROM integration_accounts a LEFT JOIN integration_credentials c ON c.account_id=a.id",
        )
        .fetch_one(&self.owner)
        .await
        .unwrap();
        for kind in ["access", "refresh"] {
            let sealed = left[kind].take();
            let token = text(&sealed[0]).zip(text(&sealed[1]));
            left[kind] = json!(token.map(|(cipher, iv)| key().open(cipher, iv).unwrap()));
        }
        left.to_string()
    }
}
async fn token(
    State(world): State<World>,
    Form(form): Form<HashMap<String, String>>,
) -> impl IntoResponse {
    let (answer, busy) = {
        let mut strava = world.strava.lock().unwrap();
        let refresh = &form["refresh_token"];
        let known = *refresh == format!("refresh {}", strava.newest);
        strava.asked.push(format!("new tokens with {refresh}"));
        if !known {
            let fault = json!({"resource":"RefreshToken","field":"refresh_token","code":"invalid"});
            let body = Json(json!({"message":"Bad Request","errors":[fault]}));
            return (StatusCode::BAD_REQUEST, body);
        }
        strava.renewed += 1;
        let name = strava.renewed.to_string();
        let answer = json!({"access_token":format!("access {name}"),
            "refresh_token":format!("refresh {name}"),"expires_in":21600});
        strava.newest = name;
        (answer, strava.busy.take())
    };
    if let Some(time) = busy {
        world.keep(time).await;
    }
    (StatusCode::OK, Json(answer))
}
async fn data(
    State(world): State<World>,
    request: axum::extract::Request,
) -> std::result::Result<Json<Value>, StatusCode> {
    let token = request.headers()["authorization"].to_str().unwrap();
    let path = request.uri().path().trim_start_matches("/api/v3/");
    let mut strava = world.strava.lock().unwrap();
    strava.asked.push(format!("{path} with {token}"));
    if token != format!("Bearer access {}", strava.newest) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(match path {
        "athlete" => json!({"id":7}),
        "athlete/activities" => json!([]),
        "activities/19" => {
            json!({"id":19,"name":"Run","start_date":"2026-11-01T11:45:00Z","elapsed_time":3600,
                "type":"Run","sport_type":"Run","visibility":"everyone"})
        }
        _ => return Err(StatusCode::NOT_FOUND),
    }))
}
fn key() -> Key {
    Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap()
}

/// One person with one workout, whose tokens are of yesterday.
async fn prepare(world: &World, situation: &Situation) {
    sqlx::raw_sql(
        "DELETE FROM \"user\" WHERE id='me';
         INSERT INTO \"user\"(id,name,email,created_at,updated_at) VALUES('me','Me','me@example.test',now(),now());
         WITH a AS (INSERT INTO integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
           VALUES('me','strava','7','connected',now(),now()) RETURNING id)
         INSERT INTO integration_credentials(account_id,kind,created_at,updated_at) SELECT id,'oauth',now(),now() FROM a;
         WITH w AS (INSERT INTO activities(user_id,provider_slug,external_id,source,sport,start_time,created_at,updated_at)
           VALUES('me','strava','19','strava','run','2026-11-01 11:45',now(),now()) RETURNING id)
         INSERT INTO strava_activities(user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
           SELECT 'me',id,'19','everyone','Run',now(),now() FROM w",
    )
    .execute(&world.owner)
    .await
    .unwrap();
    world.store("0", -24).await;
    *world.strava.lock().unwrap() = Strava {
        newest: "0".into(),
        renewed: 0,
        asked: vec![],
        busy: (situation.fault == Fault::Busy).then_some(Duration::from_secs(4)),
    };
    if situation.steps.iter().any(|step| matches!(step, Check)) {
        sqlx::query("SELECT kamille_api_strava_report('7')")
            .execute(&world.owner)
            .await
            .unwrap();
    }
}

async fn step(db: &PgPool, owner: &PgPool, api: &Provider, step: Step) -> Value {
    match step {
        Sync | Check | Short => {
            let time = if matches!(step, Short) { SHORT } else { RUN };
            let result = run(db, &Fixture, api, time).await;
            result.unwrap_or_else(|error| json!(format!("{error:?}")))
        }
        Refresh => {
            sqlx::query(
                "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at)
                 SELECT gen_random_uuid(),'me',id,'strava',now()+interval '1 minute' FROM activities",
            )
            .execute(owner)
            .await
            .unwrap();
            let claim = claim_refresh(db).await.unwrap().unwrap();
            let end = refresh_claimed(db, &Fixture, Some(api), claim, SHORT).await;
            end.unwrap();
            Value::Null
        }
        Later(days) => {
            sqlx::query(
                "WITH r AS (UPDATE integration_sync_runs SET started_at=started_at-make_interval(days=>$1))
                 UPDATE integration_accounts SET settings=settings||(SELECT coalesce(jsonb_object_agg(key,value::timestamptz-make_interval(days=>$1)),'{}')
                   FROM jsonb_each_text(settings) WHERE key LIKE 'stravaRevocation%')",
            )
            .bind(days)
            .execute(owner)
            .await
            .unwrap();
            Value::Null
        }
    }
}

async fn play(db: &PgPool, line: &Line, world: &World, api: &Provider, all: &Situation) -> String {
    prepare(world, all).await;
    let cut = match all.fault {
        Fault::None | Fault::Busy => None,
        Fault::Lost(cut) => Some(cut),
        Fault::Renewed | Fault::LostAndBusy => Some(Cut::Before),
    };
    // A report has its save in one statement, and the other jobs have a transaction.
    let words: &'static [&'static str] = if matches!(all.steps[0], Check) {
        &["works"]
    } else {
        &["renew", "COMMIT"]
    };
    let cut = cut.map(|cut| line.cut(cut, words));
    let meanwhile = async {
        let Some(cut) = cut else { return };
        cut.await.unwrap();
        match all.fault {
            Fault::Renewed => {
                world.store("of another process", 6).await;
                world.strava.lock().unwrap().newest = "of another process".into();
            }
            Fault::LostAndBusy => {
                // The next try comes after a second, and everything else at once.
                tokio::time::sleep(Duration::from_millis(500)).await;
                world.keep(Duration::from_secs(5)).await
            }
            _ => {}
        }
    };
    let mut meanwhile = Some(meanwhile);
    let mut told = format!("# {}\n", all.name);
    for &now in all.steps {
        let result = step(db, &world.owner, api, now);
        let result = match meanwhile.take() {
            Some(meanwhile) => {
                let both = async { tokio::join!(result, meanwhile).0 };
                let both = tokio::time::timeout(Duration::from_secs(60), both).await;
                both.expect("the line was not cut")
            }
            None => result.await,
        };
        told += &format!("{now:?}: {result}\n");
        for ask in std::mem::take(&mut world.strava.lock().unwrap().asked) {
            told += &format!("  asks {ask}\n");
        }
        told += &format!("  leaves {}\n", world.left().await);
        let other = world.other.lock().unwrap().take();
        if let Some(other) = other {
            other.await.unwrap();
        }
    }
    told
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn strava_keeps_renewed_tokens() {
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
    let strava = Strava {
        newest: String::new(),
        renewed: 0,
        asked: vec![],
        busy: None,
    };
    let world = World {
        strava: Arc::new(Mutex::new(strava)),
        other: Arc::default(),
        owner,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Provider {
        client: Client::builder().no_proxy().build().unwrap(),
        base: format!("http://{}", listener.local_addr().unwrap()),
        id: "test".into(),
        secret: "test".into(),
        key: key(),
    };
    let app = Router::new()
        .route("/oauth/token", axum::routing::post(token))
        .fallback(data)
        .with_state(world.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut found = String::new();
    for situation in SITUATIONS {
        found += &play(&db, &line, &world, &api, situation).await;
    }
    server.abort();
    if found != include_str!("tokens.txt") {
        let file = env::temp_dir().join("strava_tokens.txt");
        std::fs::write(&file, found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {} with tokens.txt in src/jobs/strava.",
            file.display()
        );
    }
}
