use super::{LOGIN, ORIGIN, URL, check};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Mutex;
use uuid::Uuid;

/// Which routes a change goes through. What it does has to be the same.
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Web,
    App,
}

impl Way {
    /// The app and the website name the two sides of a request differently.
    fn word(self, relationship: &str) -> &str {
        match (self, relationship) {
            (Way::Web, "request_sent") => "requested",
            (Way::Web, "request_received") => "incoming",
            _ => relationship,
        }
    }
}

/// A fixture account, signed in on the website and in the app.
pub struct Person<'a> {
    pub client: &'a Client,
    pub id: &'static str,
    number: u8,
    pub cookie: String,
    pub token: String,
}

impl<'a> Person<'a> {
    pub async fn sign_in(client: &'a Client, auth: &PgPool, id: &'static str, number: u8) -> Self {
        let browser = check(sign_in(client, auth, id, Way::Web).await, 200).await;
        let app = check(sign_in(client, auth, id, Way::App).await, 200).await;
        let session = browser
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.contains("HttpOnly; SameSite=Lax; Secure"))
            .unwrap();
        Self {
            client,
            id,
            number,
            cookie: session.split(';').next().unwrap().into(),
            token: app.headers()["set-auth-token"].to_str().unwrap().into(),
        }
    }
    pub fn send(&self, way: Way, method: Method, path: &str, sent: Value) -> RequestBuilder {
        let reads = method == Method::GET;
        let mut request = match way {
            Way::Web => self
                .client
                .request(method, format!("{URL}/api/{path}"))
                .header("cookie", &self.cookie)
                .header("origin", ORIGIN),
            Way::App => self
                .client
                .request(method, format!("{URL}/api/v1/{path}"))
                .bearer_auth(&self.token),
        };
        if way == Way::App && !reads {
            request = request.header("idempotency-key", Uuid::new_v4().to_string());
        }
        if sent.is_null() {
            request
        } else {
            request.json(&sent)
        }
    }
    pub fn get(&self, way: Way, path: &str) -> RequestBuilder {
        self.send(way, Method::GET, path, Value::Null)
    }
    /// The first two are for friends, the third is private, the last from Strava.
    pub fn workout(&self, k: u8) -> String {
        format!("a{}000000-0000-4000-8000-00000000000{k}", self.number)
    }
    /// The entries of those two books.
    pub fn reading(&self, k: u8) -> String {
        format!("e{}000000-0000-4000-8000-00000000000{k}", self.number)
    }
    /// The first is for friends, the second private.
    pub fn book(&self, k: u8) -> String {
        format!(
            "book:c{}000000-0000-4000-8000-00000000000{k}:finished",
            self.number
        )
    }
    /// The comments of every post in the app and on the website, in the order
    /// of the workouts and then the books.
    fn threads(&self) -> Vec<[String; 2]> {
        let workouts = (1..=4).map(|k| self.workout(k)).map(|id| {
            [
                format!("posts/workout:{id}/comments"),
                format!("activities/{id}/comments"),
            ]
        });
        let books = (1..=2).map(|k| self.book(k)).map(|key| {
            [
                format!("posts/{key}/comments"),
                format!("feed/updates/{key}/comments"),
            ]
        });
        workouts.chain(books).collect()
    }
}

/// Every group signs in from one address, and that has a limit of its own.
pub async fn sign_in(client: &Client, auth: &PgPool, id: &str, way: Way) -> RequestBuilder {
    sqlx::query("DELETE FROM public.verification WHERE identifier='auth-ip'")
        .execute(auth)
        .await
        .unwrap();
    let request = client
        .post(format!("{URL}{LOGIN}"))
        .json(&json!({"email":format!("{id}@example.test"),"password":"Café parity 42"}));
    match way {
        Way::Web => request.header("origin", ORIGIN),
        Way::App => request,
    }
}

pub async fn body(request: RequestBuilder, status: u16) -> Value {
    check(request, status).await.json().await.unwrap()
}

/// Everything that one account can find of another, on every route that shows
/// people, their friends, workouts, book updates and the comments on them.
pub async fn view(viewer: &Person<'_>, owner: &Person<'_>) -> Value {
    let seen = Mutex::new(String::new());
    let read = async |way: Way, path: String| -> (u16, Value) {
        let response = viewer.get(way, &path).send().await.unwrap();
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        assert!([200, 403, 404].contains(&status), "{path}: {status} {text}");
        seen.lock().unwrap().push_str(&text);
        (status, serde_json::from_str(&text).unwrap())
    };
    let of_owner = |rows: &Value, owner_at: &str| {
        let mut ids: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row.pointer(owner_at).unwrap() == owner.id)
            .map(|row| row["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort_unstable();
        ids
    };
    let name = owner.id;
    // The comments have a rule of their own for who can see the post.
    let threads = owner.threads();
    let lists_viewer = |list: &Value| {
        let me = format!("\"{}\"", viewer.id);
        list.to_string().contains(&me)
    };

    let app = async {
        let (profile, card) = read(Way::App, format!("profiles/{name}")).await;
        let (posts, page) = read(Way::App, format!("profiles/{name}/posts?timeZone=UTC")).await;
        let feed = read(Way::App, "feed?timeZone=UTC&limit=50".into()).await.1;
        let mut single = vec![];
        for k in 1..=4 {
            let path = format!("posts/workout:{}?timeZone=UTC", owner.workout(k));
            single.push(read(Way::App, path).await.0);
        }
        for k in 1..=2 {
            let path = format!("posts/{}?timeZone=UTC", owner.book(k));
            single.push(read(Way::App, path).await.0);
        }
        let mut comments = vec![];
        for [path, _] in &threads {
            comments.push(read(Way::App, path.clone()).await.0);
        }
        let friends = read(Way::App, format!("profiles/{name}/friends")).await;
        json!({
            "profile": profile,
            "relationship": card["relationship"],
            "canViewPosts": card["canViewPosts"],
            "posts": [posts, if posts == 200 { of_owner(&page["items"], "/author/id") } else { vec![] }],
            "feed": of_owner(&feed["items"], "/author/id"),
            "single": single,
            "comments": comments,
            "friends": [friends.0, lists_viewer(&friends.1)],
        })
    };
    let web = async {
        let (profile, card) = read(Way::Web, format!("social/profile/{name}")).await;
        let feed = read(Way::Web, "feed?tz=UTC".into()).await.1;
        let mut comments = vec![];
        for [_, path] in &threads {
            comments.push(read(Way::Web, path.clone()).await.0);
        }
        let friends = read(Way::Web, format!("social/friends/{name}")).await;
        json!({
            "profile": profile,
            "relationship": card["viewerState"]["relationship"],
            "canViewPosts": card["viewerState"]["canViewActivities"],
            "posts": card.get("activities").map(|rows| of_owner(rows, "/userId")),
            "feed": [of_owner(&feed["items"], "/userId"), of_owner(&feed["updates"], "/userId")],
            "comments": comments,
            "friends": [friends.0, lists_viewer(&friends.1)],
        })
    };
    let (app, web) = tokio::join!(app, web);
    let seen = seen.into_inner().unwrap();
    let says = |what: &str| {
        ["walk", "review", "notes"].map(|kind| seen.contains(&format!("{what} {kind} of {name}")))
    };
    // Private notes are for their owner alone, so nobody is ever shown them.
    json!({"app":app,"web":web,"shared":says("Shared"),"hidden":says("Hidden")})
}

/// Someone who may know that the other exists, and nothing else.
pub fn nothing(relationship: &str) -> Value {
    json!({
        "app": {
            "profile": 200, "relationship": relationship, "canViewPosts": false,
            "posts": [403, []], "feed": [], "single": [404, 404, 404, 404, 404, 404],
            "comments": [404, 404, 404, 404, 404, 404], "friends": [404, false],
        },
        "web": {
            "profile": 200, "relationship": Way::Web.word(relationship), "canViewPosts": false,
            "posts": null, "feed": [[], []],
            "comments": [404, 404, 404, 404, 404, 404], "friends": [404, false],
        },
        "shared": [false, false, false], "hidden": [false, false, false],
    })
}

/// A friend, who sees what is for friends and none of what is private.
pub fn shared(owner: &Person<'_>) -> Value {
    let workouts = [owner.workout(1), owner.workout(2)];
    let books = [owner.book(1), owner.book(1).replace("finished", "started")];
    let posts = workouts.each_ref().map(|id| format!("workout:{id}"));
    let feed: Vec<_> = books.iter().chain(&posts).collect();
    json!({
        "app": {
            "profile": 200, "relationship": "friends", "canViewPosts": true,
            "posts": [200, posts], "feed": feed, "single": [200, 200, 404, 404, 200, 404],
            "comments": [200, 200, 404, 404, 200, 404], "friends": [200, true],
        },
        "web": {
            "profile": 200, "relationship": "friends", "canViewPosts": true,
            "posts": workouts, "feed": [workouts, books],
            "comments": [200, 200, 404, 404, 200, 404], "friends": [200, true],
        },
        "shared": [true, true, false], "hidden": [false, false, false],
    })
}

/// Ask, accept, decline or remove, and check the answer.
pub async fn befriend(
    way: Way,
    person: &Person<'_>,
    act: &str,
    other: &str,
    answer: Result<&str, u16>,
) {
    let (method, path, sent) = match (way, act) {
        (Way::Web, "ask") => (
            Method::POST,
            "social/friends".into(),
            json!({"userId":other}),
        ),
        (Way::Web, "remove") => (
            Method::DELETE,
            "social/friends".into(),
            json!({"userId":other}),
        ),
        (Way::Web, act) => (
            Method::POST,
            format!("social/friend-requests/{act}"),
            json!({"userId":other}),
        ),
        (Way::App, "ask") => (Method::PUT, format!("friend-requests/{other}"), Value::Null),
        (Way::App, "remove") => (Method::DELETE, format!("friends/{other}"), Value::Null),
        (Way::App, act) => (
            Method::POST,
            format!("friend-requests/{other}/{act}"),
            Value::Null,
        ),
    };
    let request = person.send(way, method, &path, sent);
    match answer {
        Ok(relationship) => assert_eq!(
            body(request, 200).await,
            json!({"relationship":way.word(relationship)}),
            "{act}"
        ),
        Err(status) => {
            check(request, status).await;
        }
    }
}

/// The accounts of a list of friends or of people who asked.
pub async fn listed(person: &Person<'_>, path: &str) -> Vec<String> {
    let list = body(person.get(Way::App, path), 200).await;
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row.pointer("/user/id")
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// The owner, a friend and another friend, for all groups about sharing.
pub async fn people<'a>(client: &'a Client, auth: &PgPool) -> [Person<'a>; 3] {
    [
        Person::sign_in(client, auth, "sharing-owner", 1).await,
        Person::sign_in(client, auth, "sharing-friend", 2).await,
        Person::sign_in(client, auth, "sharing-other", 3).await,
    ]
}

/// What friends write, and what is left when both friendships end.
pub async fn end(owner: &Person<'_>, friend: &Person<'_>, other: &Person<'_>) {
    let left = comments(owner, friend, other).await;
    part(Way::Web, owner, friend).await;
    comments_of_a_former_friend(owner, friend, &left).await;
    part(Way::App, other, owner).await;
}

/// This takes most of the reads that one account has in a minute.
pub async fn become_friends(
    way: Way,
    owner: &Person<'_>,
    guest: &Person<'_>,
    bystander: &Person<'_>,
) {
    let both = async |guest_is: &str, owner_is: &str| {
        assert_eq!(view(guest, owner).await, nothing(guest_is));
        assert_eq!(view(owner, guest).await, nothing(owner_is));
    };
    both("none", "none").await;
    befriend(way, owner, "accept", guest.id, Err(404)).await;
    befriend(way, guest, "ask", owner.id, Ok("request_sent")).await;
    both("request_sent", "request_received").await;
    // Only the one who was asked can answer.
    befriend(way, guest, "accept", owner.id, Err(404)).await;
    both("request_sent", "request_received").await;
    befriend(way, owner, "decline", guest.id, Ok("none")).await;
    both("none", "none").await;
    befriend(way, guest, "ask", owner.id, Err(429)).await;
    both("none", "none").await;
    // Whoever declined can still ask.
    befriend(way, owner, "ask", guest.id, Ok("request_sent")).await;
    both("request_received", "request_sent").await;
    befriend(way, guest, "accept", owner.id, Ok("friends")).await;
    assert_eq!(view(guest, owner).await, shared(owner));
    assert_eq!(view(owner, guest).await, shared(guest));
    assert!(
        listed(owner, "friends")
            .await
            .contains(&guest.id.to_owned())
    );
    // A friend of a friend is nobody.
    assert_eq!(view(bystander, guest).await, nothing("none"));
}

async fn part(way: Way, person: &Person<'_>, former: &Person<'_>) {
    befriend(way, person, "remove", former.id, Ok("none")).await;
    assert_eq!(view(person, former).await, nothing("none"));
    assert_eq!(view(former, person).await, nothing("none"));
    assert!(
        !listed(former, "friends")
            .await
            .contains(&person.id.to_owned())
    );
}

/// The routes of a post's comments, in the app and on the website.
struct Thread {
    app: String,
    web: String,
}

impl Thread {
    fn of(owner: &Person<'_>) -> [Self; 2] {
        let threads = owner.threads();
        // The first workout and the first book.
        [0, 4].map(|n| {
            let [app, web] = threads[n].clone();
            Self { app, web }
        })
    }
    fn path(&self, way: Way) -> &str {
        match way {
            Way::Web => &self.web,
            Way::App => &self.app,
        }
    }
    async fn add(&self, way: Way, author: &Person<'_>, text: &str) -> String {
        let id = Uuid::new_v4();
        let sent = json!({"id":id,"body":text});
        let request = author.send(way, Method::POST, self.path(way), sent);
        let added = match way {
            Way::Web => body(request, 200).await["comment"].take(),
            Way::App => body(request, 201).await,
        };
        assert_eq!(added["body"], text);
        added["id"].as_str().unwrap().to_owned()
    }
    fn edit(&self, person: &Person<'_>, id: &str, text: &str) -> RequestBuilder {
        let path = format!("{}/{id}", self.app);
        person.send(Way::App, Method::PATCH, &path, json!({"body":text}))
    }
    fn delete(&self, way: Way, person: &Person<'_>, id: &str) -> RequestBuilder {
        let path = format!("{}/{id}", self.path(way));
        person.send(way, Method::DELETE, &path, Value::Null)
    }
    /// The comments as id, text and whether they are the reader's own. The
    /// website lists the same ones.
    async fn read(&self, person: &Person<'_>) -> Value {
        let app = body(person.get(Way::App, &self.app), 200).await;
        let web = body(person.get(Way::Web, &self.web), 200).await;
        let rows = |list: &Value| {
            list.as_array()
                .unwrap()
                .iter()
                .map(|row| json!([row["id"], row["body"]]))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&app["items"]), rows(&web["comments"]));
        app["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!([row["id"], row["body"], row["isOwn"]]))
            .collect()
    }
}

/// The website can add and delete comments, and only the app can edit them.
async fn comments(owner: &Person<'_>, author: &Person<'_>, third: &Person<'_>) -> [String; 2] {
    let threads = Thread::of(owner);
    for thread in &threads {
        for way in [Way::Web, Way::App] {
            let id = thread.add(way, author, "First text").await;
            for person in [owner, third] {
                let refused = body(thread.edit(person, &id, "Not theirs"), 403).await;
                assert_eq!(refused["error"]["code"], "forbidden");
                check(thread.delete(way, person, &id), 403).await;
                assert_eq!(
                    thread.read(person).await,
                    json!([[id, "First text", false]])
                );
            }
            let edited = body(thread.edit(author, &id, "Second text"), 200).await;
            assert_eq!(edited["body"], "Second text");
            for (person, own) in [(owner, false), (third, false), (author, true)] {
                assert_eq!(thread.read(person).await, json!([[id, "Second text", own]]));
            }
            // The app may repeat a delete whose answer was lost.
            let again = match way {
                Way::Web => {
                    let gone = body(thread.delete(way, author, &id), 200).await;
                    assert_eq!(gone, json!({"commentsCount":0}));
                    404
                }
                Way::App => {
                    check(thread.delete(way, author, &id), 204).await;
                    204
                }
            };
            check(thread.delete(way, author, &id), again).await;
            check(thread.edit(author, &id, "Too late"), 404).await;
            for person in [owner, third, author] {
                assert_eq!(thread.read(person).await, json!([]));
            }
        }
    }
    let [workout, book] = &threads;
    [
        workout.add(Way::App, author, "Left behind").await,
        book.add(Way::App, author, "Left behind").await,
    ]
}

/// They stay for the owner, and their author can no longer change them.
async fn comments_of_a_former_friend(owner: &Person<'_>, author: &Person<'_>, left: &[String; 2]) {
    for (thread, id) in Thread::of(owner).iter().zip(left) {
        check(thread.edit(author, id, "Changed"), 404).await;
        for way in [Way::Web, Way::App] {
            check(thread.delete(way, author, id), 404).await;
            check(thread.delete(way, owner, id), 403).await;
        }
        assert_eq!(
            thread.read(owner).await,
            json!([[id, "Left behind", false]])
        );
    }
}
