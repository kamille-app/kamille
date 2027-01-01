//! What people see of each other, whole: a profile, posts, comments, friends, the search,
//! requests, the feed and the notifications, on the website, in the app and through the tools
//! of an assistant. Friends, a stranger, a former friend, two people of whom one blocked the
//! other, a deleted account, and a request without a sign-in. At the end the same on a server
//! that cannot write, which shows no pictures, and on one without workers.
//!
//! The fixture says in each text who may read it, and `Run::add` checks every answer for what
//! its reader may not see. So nobody can store an answer that shows too much by mistake.
use super::{Answers, Setup, URL, database};
use crate::{
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way},
    start_with,
};
use chrono::{DateTime, Duration, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use std::{fmt::Write as _, sync::LazyLock};

/// An account of the fixture.
#[derive(Clone, Copy, PartialEq)]
struct Who {
    name: &'static str,
    n: u8,
}
const fn who(name: &'static str, n: u8) -> Who {
    Who { name, n }
}
const ANNA: Who = who("anna", 1);
const BEN: Who = who("ben", 2);
const CLEO: Who = who("cleo", 3);
const DORA: Who = who("dora", 4);
const FINN: Who = who("finn", 5);
const STEN: Who = who("sten", 6);
const GAIL: Who = who("gail", 7);

impl Who {
    fn id(self, kind: char, k: u8) -> String {
        format!("5c{}{kind}0000-0000-4000-8000-{k:012}", self.n)
    }
    /// The workout with comments: the open one of the first two, and one for friends.
    fn walk(self) -> String {
        self.id('a', if self.n < 3 { 2 } else { 1 })
    }
    fn book(self) -> String {
        format!("book:{}:finished", self.id('c', 1))
    }
    /// A week of GitHub, which only the first two have.
    fn week(self) -> Option<String> {
        (self.n < 3).then(|| format!("github-week:{}:2020-03-02", self.id('1', 1)))
    }
    fn user(self) -> String {
        format!("social-{}", self.name)
    }
}

struct Signed<'a> {
    who: Who,
    person: Person<'a>,
    /// What an assistant of this account signs in with.
    bearer: String,
}

struct Run<'a> {
    answers: Answers<'a>,
    stage: &'static str,
    /// Who may not see anything of whom.
    hidden: Vec<(Who, Who)>,
    /// Who may not see what is for friends of whom.
    strangers: Vec<(Option<Who>, Who)>,
    /// A server that cannot sign an address shows none.
    pictures: bool,
    leaks: Vec<String>,
}

/// What everybody has, as others see it.
fn of(owner: Who) -> Vec<(Way, String)> {
    let (name, walk, book) = (owner.name, owner.walk(), owner.book());
    let mut paths = vec![
        (Way::Web, format!("social/profile/zwick_{name}")),
        (Way::Web, format!("profile/address?id=social-{name}")),
        (Way::Web, format!("social/friends/zwick_{name}")),
        (Way::Web, format!("activities/{walk}/comments")),
        (Way::Web, format!("feed/updates/{book}/comments")),
        (Way::App, format!("profiles/zwick_{name}")),
        (Way::App, format!("profiles/zwick_{name}/friends")),
        (Way::App, format!("profiles/zwick_{name}/posts")),
        (Way::App, format!("posts/workout:{walk}/comments")),
        (Way::App, format!("posts/{book}")),
        (Way::App, format!("posts/{book}/comments")),
    ];
    for k in 1..=4 {
        paths.push((Way::App, format!("posts/workout:{}", owner.id('a', k))));
    }
    if let Some(week) = owner.week() {
        paths.push((Way::Web, format!("feed/updates/{week}/comments")));
        paths.push((Way::App, format!("posts/{week}")));
        paths.push((Way::App, format!("posts/{week}/comments")));
    }
    paths
}

/// The own pages that show other people.
const OWN: [(Way, &str); 15] = [
    (Way::Web, "social/friends"),
    (Way::Web, "social/blocks"),
    (Way::Web, "social/friend-requests"),
    (Way::Web, "social/search?q=zwick"),
    (Way::Web, "feed"),
    (Way::Web, "notifications"),
    (Way::Web, "notifications/unread-count"),
    (Way::App, "friends"),
    (Way::App, "profiles/me"),
    (Way::App, "blocked-people"),
    (Way::App, "friend-requests"),
    (Way::App, "people?q=zwick"),
    (Way::App, "feed"),
    (Way::App, "notifications"),
    (Way::App, "notifications/unread-count"),
];

impl Run<'_> {
    /// Keep an answer, and note what it shows that `reader` may not see.
    async fn add(&mut self, reader: Option<Who>, what: &str, request: RequestBuilder) {
        static PRIVATE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"Private [A-Za-z ]+ of ([a-z]+)").unwrap());
        static FRIENDS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"Friends [a-z]+ of ([a-z]+)").unwrap());
        let from = reader.map_or("nobody", |who| who.name);
        let name = format!("{}: {from} {what}", self.stage);
        self.answers.add(name.clone(), request).await;
        let found = self.answers.found.last().unwrap();
        let status = found["status"].as_u64().unwrap();
        assert!(status != 429 && status != 500, "{name}: {found}");
        let text = found["body"].to_string();
        let mut leak = |what: &str| self.leaks.push(format!("{name}: {what}"));
        for private in PRIVATE.captures_iter(&text) {
            if Some(&private[1]) != reader.map(|who| who.name) {
                leak(&private[0]);
            }
        }
        for shared in FRIENDS.captures_iter(&text) {
            let strange = |(a, b): &(_, Who)| *a == reader && b.name == &shared[1];
            if self.strangers.iter().any(strange) {
                leak(&shared[0]);
            }
        }
        let pictures = ["X-Amz-", "<signed>", "/api/files/", "https://pictures."];
        if let Some(shown) = pictures
            .iter()
            .find(|part| !self.pictures && text.contains(**part))
        {
            leak(shown);
        }
        // A list of blocked people is there to show them.
        if what.contains("/blocked-people") || what.contains("/social/blocks") {
            return;
        }
        for (_, other) in self.hidden.iter().filter(|(a, _)| Some(*a) == reader) {
            let name = Regex::new(&format!("(?i)(^|[^a-z]){}([^a-z]|$)", other.name)).unwrap();
            if let Some(shown) = name.find(&text) {
                leak(&format!("{} at {}", other.name, shown.start()));
            }
        }
    }

    async fn get(&mut self, reader: &Signed<'_>, way: Way, path: &str) {
        let what = format!("GET {}", Answers::url(way, path));
        self.add(Some(reader.who), &what, reader.person.get(way, path))
            .await;
    }

    async fn send(&mut self, from: &Signed<'_>, way: Way, method: Method, path: &str, sent: Value) {
        let what = format!("{method} {} {sent}", Answers::url(way, path));
        let request = from.person.send(way, method, path, sent);
        self.add(Some(from.who), &what, request).await;
    }

    async fn tool(&mut self, reader: &Signed<'_>, name: &str, sent: Value) {
        let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":sent}});
        let request = reader
            .person
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(&reader.bearer)
            .json(&call);
        let what = format!("{name} {sent}");
        self.add(Some(reader.who), &what, request).await;
    }

    async fn pages_of(&mut self, reader: &Signed<'_>, owner: Who) {
        for (way, path) in of(owner) {
            self.get(reader, way, &path).await;
        }
    }

    /// Everything of one account, asked by another.
    async fn look(&mut self, reader: &Signed<'_>, owner: Who) {
        self.pages_of(reader, owner).await;
        let recipe = json!({"recipeId":owner.id('f', 1)});
        self.tool(reader, "get_recipe", recipe).await;
    }

    /// The pages of an account that show other people, and the comments that others wrote
    /// below its posts.
    async fn own_pages(&mut self, reader: &Signed<'_>) {
        for (way, path) in OWN {
            self.get(reader, way, path).await;
        }
        self.comments(reader, reader.who).await;
    }

    async fn own(&mut self, reader: &Signed<'_>) {
        self.own_pages(reader).await;
        for (name, sent) in [
            ("whoami", json!({})),
            ("get_feed", json!({"limit":20})),
            ("list_recipes", json!({"scope":"friends"})),
        ] {
            self.tool(reader, name, sent).await;
        }
    }

    async fn comments(&mut self, reader: &Signed<'_>, owner: Who) {
        for (way, path) in of(owner) {
            if path.ends_with("/comments") {
                self.get(reader, way, &path).await;
            }
        }
    }

    /// The answers since `from` that the same request did not get just before. There is none
    /// unless the situation changes one.
    fn leave_out_what_was_before(&mut self, from: usize) {
        let found = &mut self.answers.found;
        let asked = |answer: &Value| {
            let request = answer["request"].as_str().unwrap();
            request.split_once(": ").unwrap().1.to_owned()
        };
        let again = found.split_off(from);
        let before = found.split_off(from - again.len());
        let new = before.iter().zip(again).filter(|(before, again)| {
            assert_eq!(asked(before), asked(again));
            ["status", "headers", "body"]
                .iter()
                .any(|part| before[*part] != again[*part])
        });
        let new: Vec<_> = new.map(|(_, again)| again).collect();
        found.extend(before);
        found.extend(new);
    }

    /// Without a sign-in.
    async fn nobody(&mut self, client: &reqwest::Client, owner: Who) {
        for (way, path) in of(owner) {
            let url = Answers::url(way, &path);
            let request = client.get(format!("{URL}{url}"));
            self.add(None, &format!("GET {url}"), request).await;
        }
    }

    /// What one of two people tries with the other: to become friends, to answer a request
    /// that is no more, to comment and to like, and to change what was written before.
    async fn approach(&mut self, from: &Signed<'_>, other: Who) {
        let (post, put) = (Method::POST, Method::PUT);
        let (patch, delete) = (Method::PATCH, Method::DELETE);
        let (user, walk, book) = (other.user(), other.walk(), other.book());
        let person = json!({"userId":user});
        let (words, book_words) = (other.id('d', from.who.n), other.id('e', from.who.n));
        // What the other wrote below the walk of their friend, whom both see.
        let (theirs, place) = (CLEO.id('d', other.n), CLEO.walk());
        let words_of_app = |k| json!({"id":from.who.id('7', k),"body":"New words"});
        let walk = format!("workout:{walk}");
        let mut posts = vec![(walk.clone(), words), (book, book_words)];
        posts.extend(other.week().map(|week| (week, other.id('6', from.who.n))));
        let mut tries = vec![
            (Way::Web, &post, "social/friends".to_owned(), person.clone()),
            (
                Way::Web,
                &post,
                "social/friend-requests/accept".into(),
                person,
            ),
            (
                Way::Web,
                &post,
                format!("comments/{theirs}/likes"),
                Value::Null,
            ),
            (
                Way::App,
                &put,
                format!("friend-requests/{user}"),
                Value::Null,
            ),
            (
                Way::App,
                &post,
                format!("friend-requests/{user}/accept"),
                Value::Null,
            ),
            (
                Way::App,
                &put,
                format!("posts/workout:{place}/comments/{theirs}/like"),
                Value::Null,
            ),
        ];
        for (k, (key, mine)) in (1..).zip(posts) {
            let web = match key.strip_prefix("workout:") {
                Some(id) => format!("activities/{id}"),
                None => format!("feed/updates/{key}"),
            };
            let words = json!({"body":"New words"});
            tries.extend([
                (Way::Web, &post, format!("{web}/comments"), words),
                (Way::Web, &post, format!("{web}/likes"), Value::Null),
                (
                    Way::Web,
                    &delete,
                    format!("{web}/comments/{mine}"),
                    Value::Null,
                ),
                (
                    Way::App,
                    &post,
                    format!("posts/{key}/comments"),
                    words_of_app(k),
                ),
                (Way::App, &put, format!("posts/{key}/like"), Value::Null),
                (
                    Way::App,
                    &patch,
                    format!("posts/{key}/comments/{mine}"),
                    json!({"body":"Other words"}),
                ),
                (
                    Way::App,
                    &delete,
                    format!("posts/{key}/comments/{mine}"),
                    Value::Null,
                ),
            ]);
        }
        for (way, method, path, sent) in tries {
            self.send(from, way, method.clone(), &path, sent).await;
        }
        self.eat(from, other, "after").await;
    }

    /// A tool logs what a friend cooks.
    async fn eat(&mut self, from: &Signed<'_>, other: Who, meal: &str) {
        let sent = json!({"clientRequestId":meal,"recipeId":other.id('f', 1),
            "servings":1,"loggedHour":12,"localDate":"2026-04-03"});
        self.tool(from, "log_recipe", sent).await;
    }
}

fn prepare(body: &mut Value) {
    // A tool answers with a text. Its data comes after a line of its own, between two marks
    // that are new each time.
    if let Some(text) = body.pointer_mut("/result/content/0/text") {
        static DATA: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?s)^(.*)\nData:\n[^{]*(\{.*\})[^}]*$").unwrap());
        let whole = text.as_str().unwrap().to_owned();
        if let Some(found) = DATA.captures(&whole) {
            let data: Value = serde_json::from_str(&found[2]).unwrap();
            *text = json!({"told":found[1],"data":data});
        }
    }
    each(body);
}

fn each(value: &mut Value) {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap());
    match value {
        Value::String(text) => {
            // A signed address has its time and its signature behind the path.
            if let Some((path, signed)) = text.split_once('?')
                && signed.contains("X-Amz-")
            {
                *text = format!("{path}?<signed>");
            }
            let named = TIME.replace_all(text, |found: &Captures| {
                let at: DateTime<Utc> = found[0].parse().unwrap();
                if (Utc::now() - at).abs() < Duration::minutes(20) {
                    "<now>".to_owned()
                } else {
                    found[0].to_owned()
                }
            });
            *text = named.into_owned();
        }
        Value::Array(items) => items.iter_mut().for_each(each),
        Value::Object(fields) => {
            // Which day of the week it is decides what is in it.
            for week in ["week", "thisWeek"] {
                if fields
                    .get(week)
                    .is_some_and(|week| week["commits"].is_u64())
                {
                    fields.insert(week.into(), json!("<this week>"));
                }
            }
            fields.values_mut().for_each(each);
        }
        _ => {}
    }
}

/// Every id of the fixture, which makes them from their parts.
static FIXTURE: LazyLock<String> = LazyLock::new(|| {
    let mut ids = String::new();
    for n in 0..=7 {
        for kind in "123456789abcdef".chars() {
            for k in 1..=7 {
                writeln!(ids, "{}", who("", n).id(kind, k)).unwrap();
            }
        }
    }
    ids
});

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let client = &setup.client;
    let sign_in = async |who: Who| {
        let id = who.user().leak();
        let person = Person::sign_in(client, &setup.auth, id, who.n).await;
        let bearer = grant(&person, "read write").await;
        Signed {
            who,
            person,
            bearer,
        }
    };
    let [anna, ben, cleo] = [sign_in(ANNA).await, sign_in(BEN).await, sign_in(CLEO).await];
    let [dora, finn] = [sign_in(DORA).await, sign_in(FINN).await];
    let [sten, gail] = [sign_in(STEN).await, sign_in(GAIL).await];
    let befriend = async |a: Who, b: Who| {
        sqlx::query("SELECT sharing_test.befriend($1,$2)")
            .bind(a.user())
            .bind(b.user())
            .execute(&setup.auth)
            .await
            .unwrap();
    };

    // The fixture has fixed times only.
    let never = "2000-01-01T00:00:00Z".parse().unwrap();
    let mut strangers: Vec<_> = [ANNA, BEN, CLEO, DORA, FINN, GAIL]
        .iter()
        .flat_map(|owner| [(None, *owner), (Some(STEN), *owner)])
        .collect();
    strangers.extend([(Some(ANNA), GAIL), (Some(ANNA), DORA), (Some(CLEO), DORA)]);
    let mut run = Run {
        answers: Answers::new(client, &[], never, &FIXTURE, prepare),
        stage: "friends",
        hidden: vec![],
        strangers,
        pictures: true,
        leaks: vec![],
    };

    run.look(&anna, BEN).await;
    run.look(&ben, ANNA).await;
    run.look(&finn, DORA).await;
    run.eat(&anna, BEN, "before").await;
    for person in [&anna, &ben, &cleo] {
        run.own(person).await;
    }

    run.stage = "strangers";
    for owner in [ANNA, DORA] {
        run.look(&sten, owner).await;
        run.nobody(client, owner).await;
    }
    run.own(&sten).await;
    // Cleo shows everything but the totals of GitHub.
    run.get(&sten, Way::Web, "social/profile/zwick_cleo").await;
    run.get(&sten, Way::App, "profiles/zwick_cleo").await;
    for query in ["kvi", "kvist", "fjord"] {
        let (web, app) = (
            format!("social/search?q={query}"),
            format!("people?q={query}"),
        );
        run.get(&sten, Way::Web, &web).await;
        run.get(&sten, Way::App, &app).await;
    }

    run.stage = "former friends";
    let none = Value::Null;
    let path = "friends/social-finn";
    run.send(&dora, Way::App, Method::DELETE, path, none.clone())
        .await;
    run.strangers
        .extend([(Some(FINN), DORA), (Some(DORA), FINN)]);
    run.look(&finn, DORA).await;
    run.look(&dora, FINN).await;
    run.own(&finn).await;
    run.own(&dora).await;

    // The first two, and what each of them still sees. Their friend sees both.
    let both = [(ANNA, BEN), (BEN, ANNA)];
    let apart = both.map(|(a, b)| (Some(a), b));
    run.stage = "Anna blocked Ben";
    let block = json!({"userId":"social-ben"});
    run.send(&anna, Way::Web, Method::POST, "social/blocks", block)
        .await;
    run.hidden.extend(both);
    run.strangers.extend(apart);
    apart_from_each_other(&mut run, &anna, &ben, &cleo).await;

    run.stage = "Anna unblocked Ben";
    run.hidden.clear();
    let path = "blocked-people/social-ben";
    run.send(&anna, Way::App, Method::DELETE, path, none.clone())
        .await;
    run.look(&anna, BEN).await;
    run.look(&ben, ANNA).await;
    run.own(&anna).await;

    // Ben asks to be friends again, and blocks Anna before she answers.
    run.stage = "Ben asked Anna";
    let path = "friend-requests/social-anna";
    run.send(&ben, Way::App, Method::PUT, path, none.clone())
        .await;
    for person in [&anna, &ben] {
        run.get(person, Way::Web, "social/friend-requests").await;
        run.get(person, Way::App, "friend-requests").await;
    }
    run.stage = "Ben blocked Anna";
    let path = "blocked-people/social-anna";
    run.send(&ben, Way::App, Method::PUT, path, none.clone())
        .await;
    run.hidden.extend(both);
    apart_from_each_other(&mut run, &anna, &ben, &cleo).await;

    // No change leaves this behind, because a block ends the friendship. Without it, a page
    // for friends would hide them anyway, and would not show that it looks for the block.
    run.stage = "Ben blocked Anna, with a friendship left behind";
    befriend(ANNA, BEN).await;
    let from = run.answers.found.len();
    apart_from_each_other(&mut run, &anna, &ben, &cleo).await;
    run.leave_out_what_was_before(from);

    run.stage = "Gail left";
    let leave = json!({"confirmText":"zwick_gail","password":"Café parity 42"});
    let path = "settings/account-deletion";
    run.send(&gail, Way::App, Method::POST, path, leave).await;
    for reader in [CLEO, DORA, STEN] {
        run.hidden.push((reader, GAIL));
    }
    run.look(&cleo, GAIL).await;
    run.look(&sten, GAIL).await;
    run.nobody(client, GAIL).await;
    run.own(&cleo).await;
    run.own(&dora).await;
    run.get(&gail, Way::App, "friends").await;

    // The sign-ins are in the database, so they outlast the server.
    drop(setup._server);
    let sign_ins = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let read_only = start_with(client, &sign_ins, true, None, &[]).await;
    run.stage = "read-only";
    run.pictures = false;
    run.pages_of(&cleo, ANNA).await;
    run.own_pages(&cleo).await;
    drop(read_only);

    let settings = [
        "KAMILLE_STANDALONE",
        "KAMILLE_RUST_JOBS",
        "KAMILLE_RUST_PICTURES",
    ]
    .map(|worker| (worker, "0"));
    sqlx::query("SELECT social_test.workers_elsewhere()")
        .execute(&setup.auth)
        .await
        .unwrap();
    let _without_workers = start_with(client, &sign_ins, false, None, &settings).await;
    run.stage = "without workers";
    run.pictures = true;
    for path in ["profiles/zwick_anna", "friends", "people?q=zwick"] {
        run.get(&cleo, Way::App, path).await;
    }
    for (post, mine) in [
        (format!("workout:{}", ANNA.walk()), ANNA.id('d', CLEO.n)),
        (ANNA.book(), ANNA.id('e', CLEO.n)),
    ] {
        let path = format!("posts/{post}/comments");
        let one = format!("{path}/{mine}");
        run.send(&cleo, Way::App, Method::DELETE, &one, none.clone())
            .await;
        // It is still there.
        run.get(&cleo, Way::App, &path).await;
    }

    // Before the comparison, which ends the test at any other difference too.
    let leaks = std::mem::take(&mut run.leaks);
    eprintln!("Shown to people who may not see it: {leaks:#?}");
    run.answers
        .compare("social", include_str!("social_answers.json"));
    assert!(leaks.is_empty(), "{leaks:#?}");
}

/// Two people of whom one blocked the other, and the friend of both.
async fn apart_from_each_other(
    run: &mut Run<'_>,
    anna: &Signed<'_>,
    ben: &Signed<'_>,
    cleo: &Signed<'_>,
) {
    for (reader, other) in [(anna, BEN), (ben, ANNA)] {
        run.look(reader, other).await;
        run.own(reader).await;
        // Where both wrote something, and who is a friend of their friend.
        run.look(reader, CLEO).await;
        run.approach(reader, other).await;
    }
    // Nothing that they tried changed anything, and their friend still sees both.
    run.comments(cleo, ANNA).await;
    run.comments(cleo, BEN).await;
    run.comments(cleo, CLEO).await;
    for path in ["profiles/me/friends", "people?q=zwick", "feed"] {
        run.get(cleo, Way::App, path).await;
    }
}
