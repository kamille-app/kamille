//! What a person gets who connects a service while the database fails as the new tokens are
//! saved. The service gives them for a code that works once, so nobody can ask for them again.
//! The person waits as in the app, and the loops of the worker run as on a server. The services
//! play side by side. `first_saves.txt` has what each one is asked and what it leaves.
use super::{effects::Pump, kept_tokens::key};
use axum::{
    Json, Router,
    extract::{Request, State},
};
use kamille_platform::{
    connections::{ConnectedService, Undone, job},
    database::line::{Cut, Line},
    outside, stored,
};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    env,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The connection to the database ends on this side of the save.
    Lost(Cut),
    /// The database refuses the first three tries.
    Refusing,
    /// It does, and the connection of the person who waits ends as well, at the first look for
    /// the answer.
    Away,
    /// It refuses all of them, and meanwhile somebody else connects the other service that the
    /// same loop takes care of.
    Never(ConnectedService),
}
struct Situation {
    name: &'static str,
    fault: Fault,
    /// The person had another account there, so the service has to end the access to that one.
    another: bool,
}
const fn situation(name: &'static str, fault: Fault) -> Situation {
    Situation {
        name,
        fault,
        another: false,
    }
}
const EACH: [Situation; 4] = [
    situation("nothing fails", Fault::None),
    situation(
        "the connection ends before the save",
        Fault::Lost(Cut::Before),
    ),
    situation(
        "only the answer of the save is lost",
        Fault::Lost(Cut::After),
    ),
    situation("the database refuses the save at first", Fault::Refusing),
];
/// The wait of the person is the same for every service.
const AWAY: [Situation; 1] = [situation(
    "the database refuses the save at first, and a look for the answer fails",
    Fault::Away,
)];
const ANOTHER: [Situation; 3] = [
    Situation {
        name: "another account before",
        fault: Fault::None,
        another: true,
    },
    Situation {
        name: "another account before, and the database refuses the save at first",
        fault: Fault::Refusing,
        another: true,
    },
    Situation {
        name: "another account before, and only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        another: true,
    },
];
const SHARED: [Situation; 1] = [situation(
    "the save never works, and somebody else connects Todoist meanwhile",
    Fault::Never(ConnectedService::Todoist),
)];

/// The database counts the saves of each service, and refuses the first ones. A sequence also
/// counts those that fail.
const REFUSE: &str = "CREATE TABLE refusing(slug text PRIMARY KEY, tries bigint NOT NULL DEFAULT 0);
  CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$
  DECLARE service text; BEGIN
    SELECT provider_slug INTO service FROM public.integration_accounts WHERE id=NEW.account_id;
    IF nextval('public.refused_'||service)<=(SELECT tries FROM public.refusing WHERE slug=service)
      THEN RAISE EXCEPTION 'not now'; END IF;
    RETURN NEW;
  END $$;
  CREATE TRIGGER refuse BEFORE INSERT ON integration_credentials FOR EACH ROW EXECUTE FUNCTION refuse()";

/// One answer for every question: new tokens, and who the person is there.
async fn answer(State(asked): State<Arc<Mutex<Vec<String>>>>, request: Request) -> Json<Value> {
    let token = request.headers().get("authorization");
    let token = token.and_then(|token| token.to_str().ok());
    let token = token.filter(|token| token.starts_with("Bearer "));
    let mut ask = format!("{} {}", request.method(), request.uri().path());
    if let Some(token) = token {
        ask += &format!(" with {token}");
    }
    asked.lock().unwrap().push(ask);
    let viewer =
        json!({"id":"node","databaseId":7,"login":"me","createdAt":"2026-01-01T00:00:00Z"});
    Json(json!({
        "access_token":"new access","refresh_token":"new refresh","expires_in":21600,
        "id":"7","user_id":7,"athlete":{"id":7},"user":{"id":"7"},"total_count":1,
        "data":{"me":[{"id":7}],"viewer":viewer}
    }))
}

struct World {
    owner: PgPool,
    asked: Arc<Mutex<Vec<String>>>,
}
impl World {
    async fn sql(&self, sql: &str) {
        sqlx::raw_sql(sql).execute(&self.owner).await.unwrap();
    }
    async fn person(&self, who: &str) {
        self.sql(&format!(
            "DELETE FROM \"user\" WHERE id='{who}';
             INSERT INTO \"user\"(id,name,email,created_at,updated_at) VALUES('{who}','Me','{who}@example.test',now(),now())"
        ))
        .await;
    }
    /// The person had another account of this service, with tokens that still work.
    async fn another(&self, who: &str, slug: &str) {
        let ((access, iv), (refresh, nonce)) = (
            key().seal("old access").unwrap(),
            key().seal("old refresh").unwrap(),
        );
        sqlx::query(
            "WITH a AS (INSERT INTO integration_accounts(user_id,provider_slug,external_account_id,status,settings,created_at,updated_at)
               VALUES($1,$2,'9','connected','{}',now(),now()) RETURNING id)
             INSERT INTO integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at)
               SELECT id,'oauth',$3,$4,$5,$6,now()+interval '1 day',now(),now() FROM a",
        )
        .bind(who)
        .bind(slug)
        .bind(access)
        .bind(iv)
        .bind(refresh)
        .bind(nonce)
        .execute(&self.owner)
        .await
        .unwrap();
    }
    /// The person comes back from the service with a code, and waits.
    async fn connect(&self, who: &str, service: ConnectedService) -> String {
        self.connect_by(&self.owner, who, service).await
    }
    async fn connect_by(&self, db: &PgPool, who: &str, service: ConnectedService) -> String {
        let data = json!({"code":"the code","verifier":"v".repeat(43)});
        match job(db, who, service, "link", Some(data)).await {
            Ok(result) => result.to_string(),
            Err(Undone::Busy) => "busy".into(),
            Err(Undone::Hidden) => "hidden".into(),
            Err(Undone::Unavailable) => "no answer".into(),
            Err(Undone::Database(_)) => "an error of the database".into(),
        }
    }
    async fn refuse(&self, slug: &str, tries: i64) {
        self.sql(&format!(
            "UPDATE refusing SET tries={tries} WHERE slug='{slug}'; SELECT setval('refused_{slug}',1,false)"
        ))
        .await;
    }
    /// Until the database has refused a save.
    async fn refused(&self, slug: &str) {
        let sql = format!("SELECT is_called FROM refused_{slug}");
        while !sqlx::query_scalar::<_, bool>(&sql)
            .fetch_one(&self.owner)
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    /// What the service was asked.
    fn asked(&self, slug: &str) -> String {
        let mut asked = self.asked.lock().unwrap();
        let (of, others) = std::mem::take(&mut *asked)
            .into_iter()
            .partition::<Vec<_>, _>(|ask| ask.contains(slug));
        *asked = others;
        of.iter().map(|ask| format!("  asks {ask}\n")).collect()
    }
    async fn left(&self, who: &str) -> String {
        let sql = "SELECT jsonb_strip_nulls(jsonb_build_object('service',a.provider_slug,'account',a.external_account_id,'status',a.status,
               'sync',(SELECT reason FROM kamille_api_sync_jobs s WHERE s.account_id=a.id),
               'access',jsonb_build_array(c.access_token_enc,c.access_token_iv),
               'refresh',jsonb_build_array(c.refresh_token_enc,c.refresh_token_iv)))
             FROM integration_accounts a LEFT JOIN integration_credentials c ON c.account_id=a.id WHERE a.user_id=$1";
        let left = sqlx::query_scalar::<_, Value>(sql).bind(who);
        let Some(mut left) = left.fetch_optional(&self.owner).await.unwrap() else {
            return "nothing".into();
        };
        for kind in ["access", "refresh"] {
            let sealed = left[kind].take();
            let token = sealed[0].as_str().zip(sealed[1].as_str());
            left[kind] = json!(token.map(|(cipher, iv)| key().open(cipher, iv).unwrap()));
        }
        left.to_string()
    }
}

/// The loop of the worker that takes care of this service.
fn pump(service: ConnectedService, db: PgPool) -> Pump {
    use ConnectedService::*;
    match service {
        Spotify => Pump::spotify_account(db),
        Strava => Pump::strava_account(db),
        Whoop => Pump::whoop(db, true),
        Github => Pump::github_grants(db),
        Hardcover | Todoist => Pump::library_connection(db),
        Hevy | GoogleCalendar => unreachable!("no situation has it"),
    }
}

async fn play(world: &World, line: &Line, service: ConnectedService, all: &Situation) -> String {
    let (slug, who) = (service.slug(), format!("me-{}", service.slug()));
    world.person(&who).await;
    world.refuse(slug, 0).await;
    if all.another {
        world.another(&who, slug).await;
    }
    world
        .refuse(
            slug,
            match all.fault {
                Fault::Refusing | Fault::Away => 3,
                Fault::Never(_) => i64::MAX,
                _ => 0,
            },
        )
        .await;
    let db = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(3))
        .connect(line.url())
        .await
        .unwrap();
    let cut = match all.fault {
        // Every save has this, and nothing else that the loop says.
        Fault::Lost(cut) => Some(line.cut(cut, &["\"access\""])),
        _ => None,
    };
    let pump = pump(service, db.clone());
    let mut told = format!("# {slug}: {}\n", all.name);
    if let Fault::Never(other) = all.fault {
        let they = format!("they-{slug}");
        world.person(&they).await;
        let first = world.connect(&who, service);
        let second = async {
            world.refused(slug).await;
            world.connect(&they, other).await
        };
        // Nobody can help the first one, so this does not wait until that one gives up.
        let second = tokio::select! {
            second = second => second,
            first = first => panic!("the first one got {first}"),
        };
        told += &format!("the other one gets {second}\n{}", world.asked(other.slug()));
        told += &format!("  leaves {}\n", world.left(&they).await);
    } else if all.fault == Fault::Away {
        let line = Line::to(&env::var("JOBS_OWNER_URL").unwrap()).await;
        let db = PgPool::connect(line.url()).await.unwrap();
        // Only a look says this word.
        let cut = line.cut(Cut::Before, &["result"]);
        let sees = world.connect_by(&db, &who, service);
        let sees = async { tokio::join!(sees, async { drop(cut.await.unwrap()) }).0 };
        told += &format!("gets {}\n", sees.await);
        db.close().await;
    } else {
        let noticed = async {
            if let Some(cut) = cut {
                // The worker notices it at once.
                drop(cut.await.unwrap());
            }
        };
        let sees = async { tokio::join!(world.connect(&who, service), noticed).0 };
        let sees = tokio::time::timeout(Duration::from_secs(60), sees);
        told += &format!("gets {}\n", sees.await.expect("the line was not cut"));
    }
    // What the worker does after the person has the answer belongs to it.
    pump.stop().await;
    told += &world.asked(slug);
    told += &format!("  leaves {}\n", world.left(&who).await);
    db.close().await;
    told
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn a_service_is_connected_although_the_database_fails() {
    use ConnectedService::*;
    let owner = PgPool::connect(&env::var("JOBS_OWNER_URL").unwrap())
        .await
        .unwrap();
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    outside::stand_in_at(listener.local_addr().unwrap());
    let app = Router::new().fallback(answer).with_state(asked.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let world = World { owner, asked };
    // The second run finds what the first one has made.
    world
        .sql("DROP TABLE IF EXISTS refusing; DROP FUNCTION IF EXISTS refuse CASCADE")
        .await;
    world.sql(REFUSE).await;
    // Hardcover and Todoist have one loop, so one plays after the other.
    let loops: [&[ConnectedService]; 5] = [
        &[Spotify],
        &[Strava],
        &[Whoop],
        &[Github],
        &[Hardcover, Todoist],
    ];
    let plays = loops.map(|services| {
        let world = &world;
        async move {
            let mut told = String::new();
            for &service in services {
                let slug = service.slug();
                world
                    .sql(&format!(
                        "CREATE SEQUENCE IF NOT EXISTS refused_{slug}; INSERT INTO refusing(slug) VALUES('{slug}')"
                    ))
                    .await;
            }
            let line = Line::to(&env::var("JOBS_WORKER_URL").unwrap()).await;
            for &service in services {
                let more: &[Situation] = match service {
                    Spotify => &AWAY,
                    Strava | Whoop => &ANOTHER,
                    Hardcover => &SHARED,
                    _ => &[],
                };
                for situation in EACH.iter().chain(more) {
                    told += &play(world, &line, service, situation).await;
                }
            }
            told
        }
    });
    let [a, b, c, d, e] = plays;
    let (a, b, c, d, e) = tokio::join!(a, b, c, d, e);
    let found = [a, b, c, d, e].concat();
    let expected = include_str!("first_saves.txt");
    if found != expected {
        let file = env::temp_dir().join("first_saves.txt");
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The services are asked or leave something else. Compare {} with jobs/first_saves.txt.\n{}",
            file.display(),
            stored::difference(expected, &found)
        );
    }
}
