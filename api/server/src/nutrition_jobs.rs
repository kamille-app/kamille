//! What the job for pictures of food asks the product database, and what it leaves in the
//! database and the store, whole, for one situation after another. Then what the weekly
//! check-in calculates. The stored file has a line for each request and row, so a move of
//! the code shows any difference. `scripts/queue-maintenance.sh` prepares the database.
//! Who is told of a check-in is in `jobs/nutrition_jobs.rs`.
use crate::{expenditure::plan_reads::WorkerPlans, public::food_picture_work};
use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use kamille_api::jobs::check_ins::Plans;
use regex::{Captures, Regex};
use serde_json::{Value, json};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{
    collections::HashMap,
    env,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

const TABLES: [&str; 7] = [
    "nutrition_log_entries",
    "nutrition_user_food_pictures",
    "nutrition_food_pictures",
    "kamille_food_picture_gate",
    "storage_files",
    "storage_file_variants",
    "storage_erasures",
];

/// One request, as the stand-in for the product database and the store sees it.
struct Ask<'a> {
    path: &'a str,
    /// Which job of the situation asks, from 0.
    job: usize,
}
enum Reply {
    Data(Value),
    /// A picture of so many pixels to each side.
    Picture(u32),
    /// Something that says it is a picture.
    NoPicture,
    Status(u16),
    /// Too many requests, and what `Retry-After` says.
    Wait(&'static str),
    Broken,
    /// An answer that sends the job somewhere else.
    Moved,
    /// Nothing for longer than the job waits.
    Late,
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Box<Reply>),
}
use Reply::{Broken, Data, Late, Meanwhile, Moved, NoPicture, Picture, Status, Wait};

struct Situation {
    name: &'static str,
    /// Changes the account before the first job.
    setup: &'static str,
    /// SQL that runs before each job.
    jobs: &'static [&'static str],
    answer: fn(&Ask) -> Option<Reply>,
}

const SEARCH: &str = "/world.openfoodfacts.org/cgi/search.pl";
const IMAGES: &str = "https://images.openfoodfacts.org";
/// A food that the person ate often. Its name says what to search for.
const SEARCHED: &str =
    "INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,created_at,updated_at)
  VALUES('eats','quillon lemon','Quillon lemon',now(),now())";
/// A picture that is known, but not yet fetched.
const FOUND: &str = "WITH p AS (INSERT INTO nutrition_food_pictures(code,product_name,image_url,created_at,updated_at)
   VALUES('17000001','Lemon','https://images.openfoodfacts.org/first.png',now(),now()) RETURNING id)
  INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,lookup_status,picture_id,created_at,updated_at)
  SELECT 'eats','quillon lemon','Quillon lemon','found',id,now(),now() FROM p";
/// All times to wait are over.
const LATER: &str =
    "UPDATE kamille_food_picture_gate SET paused=NULL,next_search=NULL,next_read=NULL;
  UPDATE nutrition_user_food_pictures SET next_lookup_at=NULL;
  UPDATE nutrition_food_pictures SET next_attempt_at=NULL";
/// Only the time of the food is over, not that of the product database.
const FOOD_LATER: &str = "UPDATE nutrition_user_food_pictures SET next_lookup_at=NULL;
  UPDATE nutrition_food_pictures SET next_attempt_at=NULL";

fn product(code: &str, name: &str, picture: &str) -> Value {
    json!({"code":code,"product_name":name,"brands":"Quillon, Example","image_front_url":format!("{IMAGES}/{picture}.png"),
        "image_front_small_url":format!("{IMAGES}/{picture}.small.png")})
}
/// The product database as it should be, and a store that takes everything.
fn usual(ask: &Ask) -> Option<Reply> {
    Some(match ask.path {
        SEARCH => Data(
            json!({"products":[product("17000002","Quillon lime","lime"),product("17000001","Quillon lemon","lemon"),
            product("17000003","Quillon lemon","later")]}),
        ),
        "/world.openfoodfacts.org/api/v2/product/17000001.json" => {
            Data(json!({"status":1,"product":product("other","Lemon","again")}))
        }
        "/world.openfoodfacts.org/api/v2/product/17000004.json" => {
            Data(json!({"status":1,"product":product("17000004","Juice","juice")}))
        }
        path if path.starts_with("/images.openfoodfacts.org/") => Picture(1000),
        path if path.starts_with("/synthetic/") => Status(200),
        _ => return None,
    })
}

const SITUATIONS: &[Situation] = &[
    Situation {
        name: "what was eaten gets its names, and a food with a barcode its picture",
        setup: "INSERT INTO nutrition_foods(id,user_id,source,barcode,name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at) VALUES
           ('f1700000-0000-4000-8000-000000000001','eats','custom','17000004','Quillon juice',1,1,1,1,1,now(),now()),
           ('f1700000-0000-4000-8000-000000000002','eats','recipe','17000004','Quillon soup',1,1,1,1,1,now(),now());
          INSERT INTO nutrition_log_entries(user_id,local_date,logged_hour,sort_order,entry_kind,food_id,food_name,brand,calories_kcal,protein_g,carbs_g,
           fat_g,fiber_g,deleted_at,created_at,updated_at)
          SELECT 'eats',current_date,9,n,kind,food::uuid,name,brand,1,1,1,1,1,gone,now()-n*interval '1 minute',now() FROM (VALUES
           (1,'food','f1700000-0000-4000-8000-000000000001','2x Quillon juice, 330 ml','Quillon',NULL::timestamp),
           (2,'food','f1700000-0000-4000-8000-000000000001','Quillon juice (0.5 l)',NULL,NULL),
           (3,'food','f1700000-0000-4000-8000-000000000002','Quillon soup',NULL,NULL),
           (4,'quick_add',NULL,'Lunch at the market',NULL,NULL),
           (5,'quick_add',NULL,'Removed snack',NULL,now()),
           (6,'quick_add',NULL,'120 g',NULL,NULL),
           (7,'food',NULL,'Dish of a friend',NULL,NULL)) e(n,kind,food,name,brand,gone)",
        jobs: &["", ""],
        answer: usual,
    },
    Situation {
        name: "a search, of which the nearest product counts",
        setup: SEARCHED,
        jobs: &["", LATER],
        answer: usual,
    },
    Situation {
        name: "products that do not count, and one with little to say, before a newer picture",
        setup: "INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,created_at,updated_at)
            VALUES('eats','quillon lemon','Quillon lemon',now(),now());
          WITH p AS (INSERT INTO nutrition_food_pictures(code,product_name,image_url,created_at,updated_at)
            VALUES('17000006','Lime','https://images.openfoodfacts.org/newer.png',now(),now()+interval '1 hour') RETURNING id)
          INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,lookup_status,picture_id,created_at,updated_at)
            SELECT 'eats','quillon lime','Quillon lime','found',id,now(),now() FROM p",
        jobs: &["", LATER],
        answer: |ask| match ask.path {
            SEARCH => {
                let elsewhere = "https://pictures.example.test/lemon.png";
                let mut foreign = product("17000007", "Quillon lemon", "foreign");
                foreign["image_front_url"] = json!(elsewhere);
                foreign["image_front_small_url"] = json!(elsewhere);
                let short = product("170", "Quillon lemon", "short");
                Some(Data(json!({"products":[foreign,short,{"code":"17000005","product_name":"","product_name_en":"Quillon lemon",
                    "brands":" ,Quillon","image_front_small_url":format!("{IMAGES}/only-small.png")}]})))
            }
            _ => usual(ask),
        },
    },
    Situation {
        name: "a food and a picture that often failed",
        setup: "INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,lookup_attempts,created_at,updated_at)
            VALUES('eats','quillon lemon','Quillon lemon',12,now(),now());
          WITH p AS (INSERT INTO nutrition_food_pictures(code,product_name,image_url,attempts,created_at,updated_at)
            VALUES('17000006','Lime','https://images.openfoodfacts.org/older.png',7,now(),now()) RETURNING id)
          INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,lookup_status,picture_id,created_at,updated_at)
            SELECT 'eats','quillon lime','Quillon lime','found',id,now(),now() FROM p",
        jobs: &[""],
        answer: |_| Some(Status(500)),
    },
    Situation {
        name: "no product is near",
        setup: SEARCHED,
        jobs: &["", FOOD_LATER, LATER],
        answer: |ask| match (ask.path, ask.job) {
            (SEARCH, 0) => Some(Data(json!({"products":[product("17000002","Quillon lime","lime")]}))),
            _ => usual(ask),
        },
    },
    Situation {
        name: "an unknown barcode",
        setup: "INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,barcode,created_at,updated_at)
          VALUES('eats','quillon lemon','Quillon lemon','17000001',now(),now())",
        jobs: &["", LATER],
        answer: |ask| match ask.job {
            0 => Some(Status(404)),
            _ => {
                let product = product("17000001", "Quillon lemon", "lemon");
                Some(Data(json!({"status":0,"product":product})))
            },
        },
    },
    Situation {
        name: "too many requests, and then again",
        setup: SEARCHED,
        jobs: &["", FOOD_LATER, LATER, LATER],
        answer: |ask| match ask.job {
            0 => Some(Wait("900")),
            2 => Some(Status(403)),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a product database in trouble: busy, broken, and no answer that makes sense",
        setup: SEARCHED,
        jobs: &["", LATER, LATER, LATER, LATER],
        answer: |ask| match ask.job {
            0 => Some(Status(503)),
            1 => Some(Status(500)),
            2 => Some(Broken),
            3 => Some(Moved),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a product database that does not answer in time",
        setup: SEARCHED,
        jobs: &["", LATER],
        answer: |ask| if ask.job == 0 { Some(Late) } else { usual(ask) },
    },
    Situation {
        name: "a picture that is gone, and has another address by now",
        setup: FOUND,
        jobs: &["", "", LATER],
        answer: |ask| match ask.path {
            "/images.openfoodfacts.org/first.png" => Some(Status(404)),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a picture that is none",
        setup: FOUND,
        jobs: &["", FOOD_LATER],
        answer: |ask| match ask.job {
            0 => Some(NoPicture),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a place for pictures that refuses, fails and sends the job elsewhere",
        setup: FOUND,
        jobs: &["", LATER, LATER, LATER],
        answer: |ask| match (ask.path.starts_with("/images."), ask.job) {
            (true, 0) => Some(Status(429)),
            (true, 1) => Some(Status(502)),
            (true, 2) => Some(Moved),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a store that takes nothing",
        setup: FOUND,
        jobs: &["", LATER],
        answer: |ask| match (ask.path.starts_with("/synthetic/"), ask.job) {
            (true, 0) => Some(Status(500)),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a store that takes no small picture",
        setup: FOUND,
        jobs: &[""],
        answer: |ask| if ask.path.ends_with(".small.webp") { Some(Status(500)) } else { usual(ask) },
    },
    Situation {
        name: "a person who wants no picture, during the search",
        setup: SEARCHED,
        jobs: &["", LATER],
        answer: |ask| match ask.path {
            SEARCH => Some(Meanwhile(
                "UPDATE nutrition_user_food_pictures SET choice='none',updated_at=now()",
                Box::new(usual(ask)?),
            )),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a person who wants no picture, while it is fetched",
        setup: FOUND,
        jobs: &["", LATER],
        answer: |ask| match ask.path {
            "/images.openfoodfacts.org/first.png" => Some(Meanwhile(
                "UPDATE nutrition_user_food_pictures SET choice='none',updated_at=now()",
                Box::new(Picture(10)),
            )),
            _ => usual(ask),
        },
    },
    Situation {
        name: "another process that stores the picture first",
        setup: FOUND,
        jobs: &[""],
        answer: |ask| match ask.path {
            "/images.openfoodfacts.org/first.png" => Some(Meanwhile(
                "UPDATE nutrition_food_pictures SET status='stored',updated_at=now()+interval '1 second'",
                Box::new(Picture(10)),
            )),
            _ => usual(ask),
        },
    },
    Situation {
        name: "a product that a person picked, known only by its code",
        setup: "WITH p AS (INSERT INTO nutrition_food_pictures(code,created_at,updated_at) VALUES('17000001',now(),now()),('17000009',now(),now()-interval '1 hour')
            RETURNING id,code)
          INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,choice,lookup_status,picture_id,created_at,updated_at)
          SELECT 'eats',code,'Quillon '||code,'picked','found',id,now(),now() FROM p",
        jobs: &["", "", LATER],
        answer: |ask| match ask.path {
            "/world.openfoodfacts.org/api/v2/product/17000009.json" => Some(Data(json!({"status":0}))),
            _ => usual(ask),
        },
    },
    Situation {
        name: "two accounts: who ate something within the hour comes first",
        setup: "INSERT INTO nutrition_user_food_pictures(user_id,food_key,search_name,looked_up_at,created_at,updated_at) VALUES
           ('waits','quillon lime','Quillon lime',NULL,now(),now()),('eats','quillon lemon','Quillon lemon',now(),now()-interval '1 day',now());
          INSERT INTO nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,food_key,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
           VALUES('eats',current_date,9,'quick_add','Quillon lemon','quillon lemon',1,1,1,1,1,now(),now())",
        jobs: &["", LATER],
        answer: usual,
    },
];

/// What the stand-in knows while a job runs.
struct Running {
    answer: fn(&Ask) -> Option<Reply>,
    job: usize,
    asked: Vec<String>,
}
type Service = (Arc<Mutex<Option<Running>>>, PgPool);

fn png(side: u32) -> Vec<u8> {
    let mut data = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(side, side / 2)
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    data.into_inner()
}

async fn stand_in(State((service, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let header = |name: &str| {
        let value = parts.headers.get(name);
        value.map_or("", |value| value.to_str().unwrap()).to_owned()
    };
    let body = to_bytes(body, 8 << 20).await.unwrap();
    let path = parts.uri.path().to_owned();
    let mut asked = format!("{} {path}", parts.method);
    if path.starts_with("/synthetic/") {
        // The signature is another one in every second.
        assert!(parts.uri.query().unwrap().contains("X-Amz-Signature="));
        if parts.method == Method::PUT {
            let picture = image::load_from_memory(&body).unwrap();
            let size = (picture.width(), picture.height());
            asked += &format!(" {} {size:?}", header("content-type"));
        }
    } else {
        for name in ["authorization", "cookie"] {
            assert_eq!(header(name), "", "{name}");
        }
        asked = format!("{} {}", parts.method, parts.uri);
        asked += &format!(" by {:?}", header("user-agent"));
        if !header("accept").is_empty() {
            asked += &format!(", wants {}", header("accept"));
        }
    }
    let mut reply = {
        let mut running = service.lock().unwrap();
        let running = running.as_mut().unwrap();
        running.asked.push(asked);
        let ask = Ask {
            path: &path,
            job: running.job,
        };
        (running.answer)(&ask).unwrap_or_else(|| panic!("{path}"))
    };
    while let Meanwhile(sql, then) = reply {
        sqlx::raw_sql(sql).execute(&owner).await.unwrap();
        reply = *then;
    }
    match reply {
        Data(data) => axum::Json(data).into_response(),
        Picture(side) => ([("content-type", "image/png")], png(side)).into_response(),
        NoPicture => ([("content-type", "image/png")], "<html>").into_response(),
        Status(code) => StatusCode::from_u16(code).unwrap().into_response(),
        Wait(time) => (StatusCode::TOO_MANY_REQUESTS, [("retry-after", time)]).into_response(),
        Broken => "<html>".into_response(),
        Moved => (StatusCode::FOUND, [("location", "/elsewhere")]).into_response(),
        Late => {
            tokio::time::sleep(Duration::from_secs(25)).await;
            StatusCode::OK.into_response()
        }
        Meanwhile(..) => unreachable!(),
    }
}

/// A time as the minutes from the start of its job, and a name for each new id.
struct Names {
    start: DateTime<Utc>,
    new: HashMap<String, usize>,
}
impl Names {
    fn text(&mut self, text: &str) -> String {
        static TIME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?").unwrap());
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
        });
        static MONTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d{4}/\d\d/").unwrap());
        let start = self.start;
        let named = TIME.replace_all(text, |found: &Captures| {
            let at: DateTime<Utc> = format!("{}Z", &found[0]).parse().unwrap();
            let minutes = (at - start).num_seconds() as f64 / 60.0;
            format!("<{:+} min>", minutes.round() as i64)
        });
        let named = ID.replace_all(&named, |found: &Captures| {
            if found[0].contains("-4000-8000-0000000") {
                return found[0].to_owned();
            }
            let next = self.new.len() + 1;
            let number = self.new.entry(found[0].to_owned()).or_insert(next);
            format!("<id {number}>")
        });
        MONTH.replace_all(&named, "/<month>/").into_owned()
    }
}

/// What is in a table as after the last job takes one line.
async fn rows(
    owner: &PgPool,
    names: &mut Names,
    last: &mut HashMap<&str, Vec<String>>,
) -> Vec<String> {
    let mut lines = vec![];
    for table in TABLES {
        let order = match table {
            "nutrition_log_entries" => "user_id,sort_order",
            "nutrition_user_food_pictures" => "user_id,food_key",
            "nutrition_food_pictures" => "code",
            "kamille_food_picture_gate" => "host",
            "storage_file_variants" => "created_at,variant",
            _ => "created_at,bucket,id",
        };
        let sql = format!("SELECT to_jsonb(t) FROM public.{table} t ORDER BY {order}");
        let found = sqlx::query_scalar::<_, Value>(&sql).persistent(false);
        let mut rows = vec![];
        for mut row in found.fetch_all(owner).await.unwrap() {
            let fields = row.as_object_mut().unwrap();
            if table == "nutrition_log_entries" {
                fields.retain(|name, _| {
                    ["food_name", "food_key", "user_id"].contains(&name.as_str())
                });
            }
            fields.retain(|_, value| !value.is_null());
            rows.push(format!("  {table} {}", names.text(&row.to_string())));
        }
        let before = last.remove(table).unwrap_or_default();
        let new = rows.iter().filter(|row| !before.contains(row)).cloned();
        lines.extend(new);
        let same = rows.iter().filter(|row| before.contains(row)).count();
        if same > 0 {
            lines.push(format!("  {table}: {same} as before"));
        }
        last.insert(table, rows);
    }
    lines
}

async fn play(
    owner: &PgPool,
    worker: &PgPool,
    service: &Service,
    situation: &Situation,
) -> Vec<String> {
    // The job looks at every log, so the accounts of the check-in go too.
    sqlx::raw_sql(
        "DELETE FROM storage_files;DELETE FROM storage_erasures;DELETE FROM nutrition_food_pictures;DELETE FROM kamille_food_picture_gate;
         DELETE FROM public.\"user\" WHERE id IN ('eats','waits') OR id IN (SELECT user_id FROM nutrition_profiles);
         INSERT INTO public.\"user\"(id,name,email,created_at,updated_at) VALUES('eats','Eats','eats@example.test',now(),now()),
          ('waits','Waits','waits@example.test',now(),now())",
    )
    .execute(owner)
    .await
    .unwrap();
    sqlx::raw_sql(situation.setup).execute(owner).await.unwrap();
    *service.0.lock().unwrap() = Some(Running {
        answer: situation.answer,
        job: 0,
        asked: vec![],
    });
    let mut lines = vec![format!("# {}", situation.name)];
    let mut names = Names {
        start: Utc::now(),
        new: HashMap::new(),
    };
    let mut last = HashMap::new();
    for (number, before) in situation.jobs.iter().enumerate() {
        sqlx::raw_sql(before).execute(owner).await.unwrap();
        service.0.lock().unwrap().as_mut().unwrap().job = number;
        names.start = Utc::now();
        let result = food_picture_work(worker.clone()).await.unwrap();
        let asked = std::mem::take(&mut service.0.lock().unwrap().as_mut().unwrap().asked);
        lines.push(format!("the job returns {result}"));
        for ask in asked {
            lines.push(format!("  {}", names.text(&ask)));
        }
        lines.extend(rows(owner, &mut names, &mut last).await);
    }
    lines
}

/// The check-in that the worker calculates, for the accounts of the stored answers of the
/// plan. The second time it is the same one again.
async fn check_ins(owner: &PgPool) -> Vec<String> {
    sqlx::raw_sql("DELETE FROM public.\"user\" WHERE id LIKE 'plan-%'")
        .execute(owner)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../tests/direct/nutrition_plan_answers.sql"))
        .execute(owner)
        .await
        .unwrap();
    let today = "SELECT (now() AT TIME ZONE (preferences->>'timezone'))::date FROM user_preferences WHERE user_id='plan-coached'";
    let today: chrono::NaiveDate = sqlx::query_scalar(today)
        .persistent(false)
        .fetch_one(owner)
        .await
        .unwrap();
    let plans = WorkerPlans(owner.clone(), owner.clone());
    let day = |day: chrono::NaiveDate| format!("<today {:+}>", (day - today).num_days());
    let mut lines = vec!["# the check-in of each plan".to_owned()];
    for user in [
        "plan-coached",
        "plan-holding",
        "plan-manual",
        "plan-none",
        "plan-heights",
        "plan-nowhere",
        "plan-zero",
        "plan-early",
        "plan-small",
    ] {
        let first = plans.refresh(user, today).await;
        let again = plans.refresh(user, today).await;
        assert_eq!(first, again, "{user}");
        let result = match first {
            Ok(Some((_, week))) => format!("one for {}", day(week)),
            Ok(None) => "none".into(),
            Err(()) => "an error".into(),
        };
        lines.push(format!("{user} has {result}"));
        let rows = "SELECT to_jsonb(c)-'id'-'created_at'-'updated_at'-'decided_at' FROM nutrition_check_ins c
            WHERE user_id=$1 AND status='pending'";
        let rows = sqlx::query_scalar::<_, Value>(rows)
            .bind(user)
            .persistent(false);
        for mut row in rows.fetch_all(owner).await.unwrap() {
            let fields = row.as_object_mut().unwrap();
            fields.retain(|_, value| !value.is_null());
            let week = fields["scheduled_for"].as_str().unwrap().parse().unwrap();
            fields["scheduled_for"] = json!(day(week));
            lines.push(format!("  {row}"));
        }
    }
    lines
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn nutrition_jobs() {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        let options = options.after_connect(|db, _| {
            Box::pin(async move {
                let utc = sqlx::query("SET timezone='UTC'")
                    .persistent(false)
                    .execute(db)
                    .await;
                utc.map(|_| ())
            })
        });
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    kamille_platform::outside::stand_in_at(address);
    kamille_platform::files::FIXTURE.set(address).unwrap();
    let service: Service = (Arc::default(), owner.clone());
    let app = Router::new().fallback(stand_in).with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut lines = vec![];
    for situation in SITUATIONS {
        lines.extend(play(&owner, &worker, &service, situation).await);
    }
    server.abort();
    lines.extend(check_ins(&owner).await);
    // Behind a transaction pooler the next statement may come to another connection. These
    // jobs do not follow the setting yet. Turn this around as soon as they do.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = "SELECT count(*) FROM pg_prepared_statements";
        let kept = sqlx::raw_sql(kept).fetch_one(&worker).await.unwrap();
        assert_ne!(kept.get::<i64, _>(0), 0, "nothing stays prepared any more");
    }
    let found = lines.join("\n") + "\n";
    let stored = include_str!("nutrition_jobs/jobs.txt");
    if found != stored {
        let file = format!(
            "{}/../target/nutrition-jobs.txt",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {file} with src/nutrition_jobs/jobs.txt.\n{}",
            kamille_platform::stored::difference(stored, &found)
        );
    }
}
