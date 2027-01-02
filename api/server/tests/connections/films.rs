//! What the website and the app show and keep when they have to ask TMDB: a search, a title
//! that is not here yet or is old, a season, and who made a film. Each answer, each request to
//! TMDB and each row that comes from it is in `films.txt`. What is stored already is in
//! `direct/watching_answers.rs`. The stand-in of `site.rs` passes the requests for TMDB on to
//! here.
use super::{notes::Notes, site::Site};
use axum::{
    Json, RequestExt,
    body::Body,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Timelike, Utc};
use regex::Regex;
use serde_json::{Value, json};
use std::time::Duration;

/// TMDB, as far as somebody waits for it. Returns what it says for a path and a query.
pub fn tmdb(path: &str, query: &str) -> Response {
    let parts: Vec<_> = path.split('/').collect();
    let number = |text: &str| text.parse::<u32>().unwrap();
    match parts.as_slice() {
        ["search", stream] => found(stream, query),
        ["configuration"] => Json(
            json!({"images":{"secure_base_url":"https://image.tmdb.org/t/p/",
            "poster_sizes":["w342","","w500"],"backdrop_sizes":["w1280",7]}}),
        )
        .into_response(),
        ["movie", id] => movie(number(id)),
        ["tv", id] => show(number(id)),
        ["tv", id, "season", season] => season_of(number(id), number(season)),
        ["person", id, "movie_credits"] => films_of(number(id)),
        _ => panic!("{path}"),
    }
}

fn refused(status: u16) -> Response {
    let status = StatusCode::from_u16(status).unwrap();
    (status, Json(json!({"status_message":"Not now"}))).into_response()
}
/// An answer that ends before it is all there: axum reads no more than 2 MB of this.
fn cut() -> Response {
    Request::new(Body::from(vec![b' '; 3 << 20]))
        .into_limited_body()
        .into_response()
}

fn found(stream: &str, query: &str) -> Response {
    let query: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(query[0].0, "query");
    let hits = match (query[0].1.as_str(), stream) {
        // Two films, a show and something that is neither, in an order that is not that of the
        // id, the title, the year or the kind, in either direction.
        ("Quiet Harbour", "multi") => json!([
            {"id":990_002,"media_type":"movie","title":"Quiet Harbour Days","release_date":"1999-02-03",
                "original_language":"en","poster_path":null,"adult":false},
            {"id":990_004,"media_type":"person","name":"Quiet Harbour"},
            {"id":990_003,"media_type":"tv","name":"Quiet Harbour Nights","first_air_date":"2004-05-06",
                "original_language":"en","poster_path":null,"adult":false},
            {"id":990_001,"media_type":"movie","title":"Quiet Harbour","original_title":"Stille havn",
                "release_date":"1985-06-07","overview":"A boat waits.","original_language":"no",
                "poster_path":"/harbour.jpg","backdrop_path":null,"adult":false},
        ]),
        // One with everything, and then what is left out or changed.
        ("wader", "multi") => json!([
            {"id":990_201,"media_type":"movie","title":" Wader ","original_title":"Vadare","release_date":"2011-01-02","overview":" A bird. ",
                "original_language":"sv","poster_path":"/wader.jpg","backdrop_path":"/wader-wide.jpg","adult":false},
            {"id":990_202,"media_type":"tv","name":"Wader Lights","original_name":"","first_air_date":"2012-02-30","poster_path":"wader.jpg"},
            {"id":990_203,"media_type":"person","name":"W. Ader"},
            {"id":990_204,"media_type":"movie","title":"Adult","adult":true},
            {"id":990_205,"media_type":"movie","title":"  "},
            {"id":990_201,"media_type":"movie","title":"Wader again"},
            {"id":0,"media_type":"movie","title":"No number"},
            {"id":990_101,"media_type":"movie","title":"Another name for it"},
        ]),
        ("wader", "movie") => json!([
            {"id":990_206,"title":"Wader the Film","release_date":"9999-01-01"},
            {"id":990_207,"media_type":"tv","title":"Not a film"},
        ]),
        ("wader", "tv") => {
            json!([{"id":990_208,"name":"Wader the Show","first_air_date":"2004-01-01"}])
        }
        ("te" | "ibis" | "nothing" | "tern" | "harbour", _) => json!([]),
        ("odd", _) => return Json(json!({"results":null})).into_response(),
        ("broken", _) => return "not JSON".into_response(),
        ("cut", _) => return cut(),
        ("moved", _) => {
            let to = [("location", "/api.themoviedb.org/3/moved")];
            return (StatusCode::FOUND, to).into_response();
        }
        ("revoked", _) => return refused(401),
        ("limited", _) => return ([("retry-after", "7")], refused(429)).into_response(),
        // Also what the first test looks for when TMDB fails.
        _ => return refused(500),
    };
    Json(json!({"results":hits})).into_response()
}

/// What TMDB says of a film is in the name that `films.sql` gives it. The last two figures of
/// those without one say it too.
fn movie(id: u32) -> Response {
    let film = json!({
        "id":id,"title":format!("Film {id}"),"original_title":" Original ","adult":false,"video":false,
        "release_date":"2014-04-05","runtime":104,"overview":"All about it.","original_language":"en",
        "imdb_id":"tt0","external_ids":{"imdb_id":"tt990"},"poster_path":"/film.jpg","backdrop_path":"/film-wide.jpg",
        "genres":[{"id":1,"name":"Drama"},{"id":0,"name":"None"},{"id":2,"name":" "}],
        "production_countries":[{"iso_3166_1":"SE","name":"Sweden"},{"name":"Nowhere"}],
        "credits":{
            "crew":[{"id":9911,"name":"Dora Director","job":"Director"},{"id":9912,"name":"Wes Writer","job":"Writer"},{"id":9913,"name":" ","job":"Director"}],
            "cast":[{"id":9914,"name":"Second","character":"B","order":1},{"id":9915,"name":"First","character":"A","order":0},
                {"id":9914,"name":"Second","character":"C","order":5},{"id":9916,"name":"Adult","order":2,"adult":true},{"id":9917,"name":"No order"}]}
    });
    let with = |name: &str, value: Value| {
        let mut film = film.clone();
        film[name] = value;
        Json(film).into_response()
    };
    match id % 20 {
        7 => refused(404),
        8 | 10 => refused(500),
        9 => with("id", json!(1)),
        11 => with("adult", json!(true)),
        12 => with("video", json!(true)),
        13 => with("title", Value::Null),
        14 => ([("retry-after", "7")], refused(429)).into_response(),
        15 => cut(),
        _ => Json(film).into_response(),
    }
}
fn show(id: u32) -> Response {
    Json(json!({
        "id":id,"name":format!("Show {id}"),"adult":false,"first_air_date":"2016-06-07","status":"Ended",
        "number_of_seasons":2,"number_of_episodes":3,"episode_run_time":[41,42],"created_by":[{"id":9921,"name":"Cleo Creator"}],
        "credits":{"cast":[{"id":9922,"name":"Somebody","character":""}]},
        "seasons":[{"id":5,"season_number":1,"name":"The first","air_date":"2016-06-07","episode_count":2,"poster_path":"/first.jpg"},
            {"id":4,"season_number":0,"name":"Specials"},{"season_number":2},{"season_number":-1}],
    }))
    .into_response()
}
fn season_of(id: u32, season: u32) -> Response {
    match (id % 20, season) {
        // The second season of `Half Lights` is not there, and the third is another one.
        (4, 2) => refused(404),
        (4, 3) => Json(json!({"id":6,"season_number":1,"episodes":[]})).into_response(),
        _ => Json(json!({
            "id":100 + season,"season_number":season,"name":format!("Season {season} of TMDB"),"air_date":"2016-06-07","poster_path":"/season.jpg",
            "episodes":[{"id":1001,"episode_number":1,"name":"One","air_date":"2016-06-07","runtime":40},
                {"id":1002,"episode_number":2,"name":" ","air_date":"soon"},{"id":1003,"episode_number":0,"name":"None"}]
        }))
        .into_response(),
    }
}
fn films_of(person: u32) -> Response {
    match person {
        9901 => Json(json!({"id":person,
            "crew":[{"id":990_301,"title":"Directed","adult":false,"job":"Director","release_date":"2013-03-04"},
                {"id":990_302,"title":"Written","adult":false,"job":"Writer"},{"id":990_061,"title":"Nothing","job":"Director"}],
            "cast":[{"id":990_301,"title":"Directed","adult":false,"character":"Himself","order":3},
                {"id":990_303,"title":"A clip","adult":false,"video":true},{"id":990_304,"title":"A show","adult":false,"media_type":"tv"},
                {"id":990_305,"title":"Played","adult":false,"character":"","poster_path":"/played.jpg"}]}))
        .into_response(),
        _ => refused(500),
    }
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn a_search_shows_what_tmdb_finds() {
    let site = Site::start().await;
    sqlx::raw_sql(
        r#"DELETE FROM public.screen_titles WHERE tmdb_id IN (990001,990002,990003);
        INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
        VALUES('images','https://image.tmdb.org/t/p/','["w342","w780"]','["w780"]',now() AT TIME ZONE 'UTC')
        ON CONFLICT(id) DO UPDATE SET fetched_at=excluded.fetched_at"#,
    )
    .execute(&site.owner)
    .await
    .unwrap();

    let search = async |query: &str| {
        let route = format!("GET /api/watching/search?{query}");
        let (status, _, mut body) = site.ask("web", &route).await;
        for found in body["results"].as_array_mut().into_iter().flatten() {
            let id = found.as_object_mut().unwrap().remove("id");
            assert!(id.is_some_and(|id| id.is_string()), "a stored title");
        }
        (status, body, site.outside.take())
    };
    let asked = |stream: &str, text: &str| {
        vec![format!(
            "GET api.themoviedb.org/3/search/{stream} synthetic-films?query={text}&include_adult=false&language=en-US&page=1"
        )]
    };

    let (status, body, sent) = search("q=Quiet%20Harbour").await;
    assert_eq!(sent, asked("multi", "Quiet+Harbour"));
    assert_eq!(
        (status, &body["source"]),
        (200, &json!("provider")),
        "{body}"
    );
    let [days, show, film] = body["results"].as_array().unwrap().as_slice() else {
        panic!("{body}");
    };
    let given = |found: &Value, names: &[&str]| -> Value {
        names
            .iter()
            .map(|n| ((*n).to_owned(), found[*n].clone()))
            .collect()
    };
    assert_eq!(
        given(
            film,
            &[
                "kind",
                "tmdbId",
                "title",
                "originalTitle",
                "year",
                "releaseDate",
                "overview",
                "posterPath",
                "backdropUrl"
            ]
        ),
        json!({"kind":"movie","tmdbId":990_001,"title":"Quiet Harbour","originalTitle":"Stille havn","year":1985,
            "releaseDate":"1985-06-07","overview":"A boat waits.","posterPath":"/harbour.jpg","backdropUrl":null})
    );
    let poster = film["posterUrl"].as_str().unwrap();
    assert!(poster.starts_with("https://image.tmdb.org/t/p/w") && poster.ends_with("/harbour.jpg"));
    assert_eq!(
        given(show, &["kind", "tmdbId", "title", "year", "posterUrl"]),
        json!({"kind":"tv","tmdbId":990_003,"title":"Quiet Harbour Nights","year":2004,"posterUrl":null})
    );

    assert_eq!(
        given(days, &["kind", "tmdbId", "title", "year"]),
        json!({"kind":"movie","tmdbId":990_002,"title":"Quiet Harbour Days","year":1999})
    );

    // When TMDB fails, the titles from before are still found.
    let (status, body, sent) = search("q=Quiet%20Harb&kind=movie").await;
    assert_eq!(sent, asked("movie", "Quiet+Harb"));
    assert_eq!(
        (status, &body["source"]),
        (200, &json!("fallback")),
        "{body}"
    );
    assert_eq!(body["results"], json!([film, days]));
    let (status, body, sent) = search("q=Nobody%20knows%20this").await;
    assert_eq!(sent, asked("multi", "Nobody+knows+this"));
    assert_eq!(status, 503, "{body}");
    assert_eq!(*site.lost.lock().unwrap(), 0);
}

/// When what a request starts beside its answer is done.
enum Later {
    /// The worker has done every job that was left for it.
    Jobs,
    /// This title was asked for again.
    Renewed(u32),
    /// TMDB was asked, and nothing comes of it.
    Asked,
}
impl Later {
    async fn wait(&self, site: &Site, asked: &mut Vec<String>) {
        let sql = match self {
            Self::Jobs => "SELECT NOT EXISTS(SELECT FROM public.kamille_api_media_jobs)".into(),
            Self::Renewed(id) => format!(
                "SELECT fetched_at>timezone('utc',now())-interval '1 hour' FROM public.screen_titles WHERE tmdb_id={id}"
            ),
            Self::Asked => "SELECT true".into(),
        };
        let done = async {
            loop {
                let there: bool = sqlx::query_scalar(&sql)
                    .fetch_one(&site.owner)
                    .await
                    .unwrap();
                asked.extend(site.outside.take());
                if there && !(asked.is_empty() && matches!(self, Self::Asked)) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let done = tokio::time::timeout(Duration::from_secs(60), done);
        done.await.expect("nothing came after the answer");
        // Two at once come in no order.
        asked.sort();
    }
}

/// A request that starts something beside its answer. TMDB says nothing for the paths in `held`
/// until the answer is there. The program does not wait for that, and a quick TMDB could come
/// before the answer, which then shows what is new already. Both are right, but only one of them
/// can be stored.
async fn beside(
    site: &Site,
    notes: &mut Notes,
    (who, route, sent): (&str, &str, Value),
    held: &[&str],
    later: Later,
) {
    site.outside.hold(held);
    notes
        .ask_and(site, who, route, sent, async |asked| {
            site.outside.hold(&[]);
            later.wait(site, asked).await
        })
        .await;
}

const SCREENS: &[&str] = &[
    "screen_titles",
    "screen_seasons",
    "screen_episodes",
    "screen_people",
    "screen_movie_credits",
    "tmdb_configuration",
    "watch_entries",
    "watch_episode_plays",
    "watch_logs",
];

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn tmdb_is_asked_for_what_is_not_here() {
    // No day may end in between.
    while (Utc::now().hour(), Utc::now().minute()) >= (23, 57) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let site = Site::start().await;
    sqlx::raw_sql(include_str!("films.sql"))
        .execute(&site.owner)
        .await
        .unwrap();
    let mut notes = Notes::new(&site, SCREENS, true).await;
    website(&site, &mut notes).await;
    app(&site, &mut notes).await;
    assert_eq!(*site.lost.lock().unwrap(), 0);
    drop(site);
    // Each server counts for itself, so this one has not counted anything yet.
    let site = Site::start().await;
    limits(&site, &mut notes).await;
    assert_eq!(*site.lost.lock().unwrap(), 0);
    Notes::compare("films", &notes.text, include_str!("films.txt"));
}

fn title(n: u32) -> String {
    format!("e0000000-0000-4000-8000-{n:012}")
}

async fn website(site: &Site, notes: &mut Notes) {
    let get = |path: String| format!("GET /api/watching/{path}");
    for query in [
        "wader",
        "wader&kind=movie",
        "wader&kind=tv",
        "Wader&source=provider",
        "tern",
        "tern&kind=movie",
        "te",
        "ibis",
        "nothing",
        "odd",
        "broken",
        "cut",
        "moved",
        "revoked",
        "limited",
    ] {
        notes
            .ask(site, "web", &get(format!("search?q={query}")), Value::Null)
            .await;
    }
    // Details for the first time. Then they are here.
    for n in [2, 2, 7, 8, 9] {
        notes
            .ask(
                site,
                "new",
                &get(format!("titles/{}", title(n))),
                Value::Null,
            )
            .await;
    }
    // An old answer comes at once, and a new one for the next time.
    let old = get(format!("titles/{}", title(5)));
    let ask = ("new", &*old, Value::Null);
    beside(site, notes, ask, &["movie/990105"], Later::Renewed(990_105)).await;
    notes.ask(site, "new", &old, Value::Null).await;
    let breaks = get(format!("titles/{}", title(10)));
    let ask = ("new", &*breaks, Value::Null);
    beside(site, notes, ask, &["movie/990110"], Later::Asked).await;
    // Who made a film, and what else they made. The second one is not in it, and the third is
    // known. Nobody asks for one again within a minute.
    for path in [
        format!("movies/{}/credits", title(1)),
        format!("movies/{}/credits?sync=1", title(1)),
        format!("movies/{}/credits", title(12)),
        format!("movies/{}/credits?sync=1", title(61)),
        format!("movies/{}/credits/9901", title(1)),
        format!("movies/{}/credits/9901", title(1)),
        format!("movies/{}/credits/9902", title(1)),
        format!("movies/{}/credits/9902", title(1)),
        format!("movies/{}/credits/9903", title(1)),
        format!("movies/{}/credits/9904", title(1)),
        format!("movies/{}/credits/9911", title(1)),
        format!("movies/{}/credits/0", title(1)),
        format!("movies/{}/credits", title(4)),
    ] {
        notes.ask(site, "new", &get(path), Value::Null).await;
    }
    // Something that is only at TMDB goes on a shelf. The worker gets the episodes of a show.
    for id in [
        990_241, 990_247, 990_248, 990_251, 990_252, 990_253, 990_254, 990_255, 990_249,
    ] {
        let sent = json!({"kind":"movie","tmdbId":id});
        notes
            .ask(site, "stays", "POST /api/watching/entries", sent)
            .await;
    }
    let show = json!({"kind":"tv","tmdbId":990_256,"status":"watching"});
    let ask = ("stays", "POST /api/watching/entries", show);
    beside(site, notes, ask, &["tv/990256/season/"], Later::Jobs).await;
    let marks = |n: u32| {
        format!("POST /api/watching/entries/a0000000-0000-4000-8000-000000000{n}/episodes")
    };
    let others: &[&str] = &["tv/990104/season/2", "tv/990104/season/3"];
    for (n, sent, held) in [
        (
            104,
            json!({"watched":true,"seasonNumber":1,"watchedOn":"2026-03-01"}),
            others,
        ),
        (
            104,
            json!({"watched":true,"upTo":{"seasonNumber":2,"episodeNumber":1},"watchedOn":"2026-03-01"}),
            &[],
        ),
        (
            104,
            json!({"watched":true,"seasonNumber":3,"watchedOn":"2026-03-01"}),
            &[],
        ),
        (
            103,
            json!({"watched":true,"upTo":{"seasonNumber":2,"episodeNumber":1},"watchedOn":"2026-03-01"}),
            &[],
        ),
    ] {
        beside(site, notes, ("web", &marks(n), sent), held, Later::Jobs).await;
    }
    // The worker gets what the shelf shows and does not have, and the sizes of pictures.
    sqlx::query("UPDATE public.tmdb_configuration SET fetched_at=fetched_at-interval '40 days'")
        .execute(&site.owner)
        .await
        .unwrap();
    notes.changes(site).await;
    let shelf = "GET /api/watching/entries?kind=tv";
    let ask = ("web", shelf, Value::Null);
    beside(site, notes, ask, &["configuration", "tv/"], Later::Jobs).await;
}

async fn app(site: &Site, notes: &mut Notes) {
    let get = |path: String| format!("GET /api/v1/watching/{path}");
    for query in [
        "wader",
        "wader&kind=movie&year=2011",
        "wader&kind=tv&year=2004",
        "harbour&year=2001",
        "nothing",
        "revoked",
        "limited",
    ] {
        notes
            .ask(site, "app", &get(format!("search?q={query}")), Value::Null)
            .await;
    }
    for path in [
        format!("titles/{}", title(22)),
        format!("titles/{}", title(27)),
        format!("titles/{}", title(28)),
        format!("titles/{}", title(29)),
        format!("titles/{}/seasons/1", title(24)),
        format!("titles/{}/seasons/2", title(24)),
        format!("titles/{}/seasons/3", title(24)),
        // A season of a show that nobody has.
        format!("titles/{}/seasons/1", title(31)),
    ] {
        notes.ask(site, "app", &get(path), Value::Null).await;
    }
    let old = get(format!("titles/{}", title(25)));
    let ask = ("app", &*old, Value::Null);
    beside(site, notes, ask, &["movie/990125"], Later::Renewed(990_125)).await;
    notes.ask(site, "app", &old, Value::Null).await;
    for sent in [
        json!({"kind":"movie","tmdbId":990_261,"status":"watchlist"}),
        json!({"kind":"movie","tmdbId":990_267,"status":"watchlist"}),
        json!({"kind":"movie","tmdbId":990_268,"status":"watchlist"}),
        json!({"kind":"movie","tmdbId":990_271,"status":"watchlist"}),
    ] {
        notes
            .ask(site, "app", "POST /api/v1/watching/titles", sent)
            .await;
    }
}

/// TMDB is asked 20 times a minute for each account. What is here is still found.
async fn limits(site: &Site, notes: &mut Notes) {
    let mut more = 0;
    loop {
        let length = notes.text.len();
        let route = format!("GET /api/watching/search?q=more%20{more}");
        if notes.ask(site, "stays", &route, Value::Null).await == 429 {
            break;
        }
        // Each is like the one before it.
        notes.text.truncate(length);
        more += 1;
    }
    let seconds = Regex::new(r"retry-after: \d+").unwrap();
    let named = seconds.replace(&notes.text, "retry-after: <seconds>");
    notes.text = format!("{named}{more} more searches before that\n");
    notes
        .ask(
            site,
            "stays",
            "GET /api/watching/search?q=harbour",
            Value::Null,
        )
        .await;
}
