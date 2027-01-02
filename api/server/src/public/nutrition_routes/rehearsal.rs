//! A meal photo and a recipe photo on the website's own routes: uploaded,
//! attached, shown and deleted, until the worker's job has erased every object.
//! Then a person's own picture of a food, all three in the app, and copied recipes.
//! Here and not in tests/, because only this binary can send its requests for
//! objects to a local store.
use super::*;
use crate::public::app_watching::rehearsal::{Objects, db, login, png, storage, upload};
use axum::{
    body::{Body, to_bytes},
    extract::ConnectInfo,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use kamille_api::{
    identity::{CookieName, Identity},
    jobs::storage::rehearse as erase,
};
use kamille_platform::files::{self, FileStore};
use std::net::SocketAddr;
use tower::ServiceExt;

const USER: &str = "web-photos";
/// Another account, which is no friend of the first.
const OTHER: &str = "app-watch";
const DAY: &str = "GET /api/nutrition/day?date=2026-01-02";
const SECRET: &[u8] = b"synthetic-photo-test-signing-secret";

fn signed(token: &str) -> String {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(SECRET).unwrap();
    mac.update(token.as_bytes());
    format!("{token}.{}", STANDARD.encode(mac.finalize().into_bytes()))
}

/// The whole API, as a browser sees it.
struct Site {
    app: Router,
    objects: std::sync::Arc<Objects>,
}
impl Site {
    /// Ask with the session of one of the two accounts, or signed out.
    async fn visit(&self, who: Option<&str>, route: &str, body: Value) -> Response {
        let (method, path) = route.split_once(' ').unwrap();
        let mut request = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("origin", kamille_api::origin::VITE)
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1))));
        if let Some(who) = who {
            let cookie = format!("better-auth.session_token={}", signed(who));
            request = request.header("cookie", cookie);
        }
        let request = request.body(Body::from(body.to_string())).unwrap();
        self.app.clone().oneshot(request).await.unwrap()
    }
    /// Ask as the app of the first account. A repeated request has the same key.
    async fn app(&self, key: u8, route: &str, body: &Value, expected: u16) -> (bool, Value) {
        let (method, path) = route.split_once(' ').unwrap();
        let token = format!("app_{USER}");
        let sent = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let request = axum::http::Request::builder()
            .method(method)
            .uri(format!("/api/v1/nutrition/{path}"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {}", signed(&token)))
            .header(
                "idempotency-key",
                format!("19750000-0000-4000-8000-0000000001{key:02}"),
            )
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1))))
            .body(sent)
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let again = response.headers().contains_key("idempotency-replayed");
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        assert_eq!(status, expected, "{route} {bytes:?}");
        (again, serde_json::from_slice(&bytes).unwrap())
    }
    /// The same as `send` in the app, where the second time nothing is attached again.
    async fn send_app(&self, key: u8, ticket: &str, mut details: Value, attach: &str) -> Value {
        let before = self.objects.keys().len();
        details["contentType"] = json!("image/png");
        details["sizeBytes"] = json!(png().len());
        let (_, ticket) = self.app(key, ticket, &details, 201).await;
        let id = ticket["id"].as_str().unwrap();
        let sent = if attach.contains("{id}") {
            Value::Null
        } else {
            json!({ "uploadId": id })
        };
        let attach = attach.replace("{id}", id);
        let (_, early) = self.app(key + 1, &attach, &sent, 409).await;
        assert_eq!(early["error"]["code"], "not_uploaded");
        upload(&ticket).await;
        let (again, mut first) = self.app(key + 1, &attach, &sent, 200).await;
        assert!(!again, "{attach}");
        let (again, mut second) = self.app(key + 1, &attach, &sent, 200).await;
        assert!(again, "{attach}");
        assert_eq!(self.objects.keys().len(), before + 3, "{attach}");
        // Every answer signs the addresses anew.
        for answer in [&mut first, &mut second] {
            for photo in ["photo", "picture"] {
                if answer[photo].is_object() {
                    for address in ["url", "thumbnailUrl"] {
                        assert!(answer[photo][address].is_string(), "{answer}");
                        answer[photo][address] = Value::Null;
                    }
                }
            }
        }
        assert_eq!(first, second);
        first
    }
    async fn response(&self, route: &str, body: Value, expected: u16) -> Response {
        let response = self.visit(Some(USER), route, body).await;
        assert_eq!(response.status().as_u16(), expected, "{route}");
        response
    }
    async fn ask(&self, route: &str, body: Value, expected: u16) -> Value {
        let response = self.response(route, body, expected).await;
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
    /// Ask for an upload, send the file as the browser does and attach it. What
    /// stays is the clean copy and its two small versions.
    async fn send(&self, ticket: &str, mut details: Value, attach: &str) -> Value {
        let before = self.objects.keys().len();
        details["contentType"] = json!("image/png");
        details["sizeBytes"] = json!(png().len());
        let food = details["key"].clone();
        let ticket = self.ask(ticket, details, 200).await;
        let id = json!({"uploadId":ticket["uploadId"],"key":food});
        let attach = attach.replace("{id}", ticket["uploadId"].as_str().unwrap());
        assert_eq!(
            self.ask(&attach, id.clone(), 409).await["code"],
            "not_uploaded"
        );
        upload(&ticket).await;
        let sent = self.objects.keys();
        assert_eq!(sent.len(), before + 1);
        let sent = sent
            .iter()
            .find(|key| ticket["putUrl"].as_str().unwrap().contains(*key));
        let attached = self.ask(&attach, id, 200).await;
        let kept = self.objects.keys();
        assert!(!kept.contains(sent.unwrap()), "the sent file is kept");
        assert_eq!(kept.len(), before + 3);
        attached
    }
    /// Only this account gets to the picture at both addresses on the page.
    async fn shows(&self, photo: &Value) {
        assert_eq!(
            (&photo["width"], &photo["height"]),
            (&json!(24), &json!(24))
        );
        for address in ["url", "thumbUrl"] {
            let route = format!("GET {}", photo[address].as_str().unwrap());
            let sent = self.response(&route, Value::Null, 302).await;
            let address = sent.headers()["location"].to_str().unwrap();
            let picture = reqwest::get(files::fixture_url(address.into()))
                .await
                .unwrap();
            assert_eq!(picture.headers()["content-type"], "image/webp");
            let picture = image::load_from_memory(&picture.bytes().await.unwrap()).unwrap();
            assert_eq!((picture.width(), picture.height()), (24, 24));
            self.hides(&route).await;
        }
    }
    /// To another account and to a visitor who is signed out it does not exist.
    async fn hides(&self, route: &str) {
        for who in [Some(OTHER), None] {
            let refused = self.visit(who, route, Value::Null).await;
            assert_eq!(refused.status(), 404, "{route} {who:?}");
            assert!(!refused.headers().contains_key("location"), "{route}");
        }
    }
}

#[tokio::test]
#[ignore = "scripts/queue-maintenance.sh provisions disposable, restricted roles"]
async fn web_photos_until_erased() {
    let owner = login("postgres", "KM_MEDIA_OWNER_PASSWORD").await;
    sqlx::raw_sql(include_str!("../../../../grants/auth.sql"))
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at) SELECT u,u,u,now()+interval '1 hour',now(),now() FROM unnest($1::text[]) u")
        .bind([USER, OTHER])
        .execute(&owner)
        .await
        .unwrap();
    let identity = Identity::new(owner.clone(), SECRET, CookieName::LocalHttp).unwrap();
    let writer = db("km_media_writer").await;
    let reader = db("km_media_reader").await;
    let site = Site {
        app: crate::public::router(reader, Some(writer), identity.into()).unwrap(),
        objects: storage().await,
    };
    let worker = db("km_media_jobs").await;
    // Both sessions work, so a refusal is about the picture.
    for who in [USER, OTHER] {
        let day = site.visit(Some(who), DAY, Value::Null).await;
        assert_eq!(day.status(), 200, "{who}");
    }

    let entry = "19750000-0000-4000-8000-000000000010";
    let uploads = "POST /api/nutrition/photos/uploads";
    let attach = format!("{uploads}/{{id}}/attach");
    let meal = site
        .send(uploads, json!({"entryIds":[entry]}), &attach)
        .await;
    assert_eq!(meal["photo"]["entryIds"], json!([entry]));
    let day = site.ask(DAY, Value::Null, 200).await;
    let [photo] = day["photos"].as_array().unwrap().as_slice() else {
        panic!("{day}");
    };
    assert_eq!(photo["id"], meal["photo"]["id"]);
    site.shows(photo).await;

    let recipe = "/api/recipes/19750000-0000-4000-8000-000000000011";
    let attach = format!("POST {recipe}/photo");
    let changed = site
        .send(&format!("{attach}-upload"), json!({}), &attach)
        .await;
    let picture = changed["recipe"]["photo"].clone();
    site.shows(&picture).await;
    // Nor by the file's own address, which the recipe does not show.
    let file: Uuid =
        sqlx::query_scalar("SELECT photo_file_id FROM public.recipes WHERE user_id=$1")
            .bind(USER)
            .fetch_one(&owner)
            .await
            .unwrap();
    site.hides(&format!("GET /api/files/{file}/view")).await;

    // Deleted photos are no longer shown, but their objects wait for the worker.
    let delete = format!(
        "DELETE /api/nutrition/photos/{}",
        photo["id"].as_str().unwrap()
    );
    let deleted = site.ask(&delete, Value::Null, 200).await;
    assert_eq!(deleted, json!({"deleted":true,"remainingEntryIds":[]}));
    assert_eq!(site.ask(DAY, Value::Null, 200).await["photos"], json!([]));
    let gone = format!("GET {}", photo["url"].as_str().unwrap());
    site.ask(&gone, Value::Null, 404).await;
    let changed = site
        .ask(&format!("DELETE {recipe}/photo"), Value::Null, 200)
        .await;
    assert_eq!(changed["recipe"]["photo"], Value::Null);
    site.ask(&format!("GET {recipe}/photo"), Value::Null, 404)
        .await;
    // For each photo the copy, and once more the address that the browser got.
    let waiting = json!({"moved":0,"notMoved":0,"erased":0,"failed":0,"remaining":4});
    assert_eq!(erase(&worker, &FileStore).await.unwrap(), waiting);
    assert_eq!(site.objects.keys().len(), 6);

    sqlx::query("UPDATE public.storage_erasures SET not_before=now() WHERE keys[1] LIKE $1")
        .bind(format!("users/{USER}/%"))
        .execute(&owner)
        .await
        .unwrap();
    let erased = json!({"moved":0,"notMoved":0,"erased":4,"failed":0,"remaining":0});
    assert_eq!(erase(&worker, &FileStore).await.unwrap(), erased);
    assert_eq!(site.objects.keys(), Vec::<String>::new());

    // A picture of a food that the account took itself.
    let own = "POST /api/nutrition/food-pictures/own";
    let food = site
        .send(&format!("{own}-upload"), json!({"key":"soup"}), own)
        .await;
    assert_eq!(food["picture"]["choice"], "own");
    site.shows(&food["picture"]["picture"]).await;

    // The same three in the app. Each replaces what was there.
    sqlx::query("INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at) VALUES('app','app_'||$1,$1,now()+interval '1 hour',now(),now())")
        .bind(USER)
        .execute(&owner)
        .await
        .unwrap();
    let size = (&json!(24), &json!(24));
    let id = recipe.rsplit('/').next().unwrap();
    let shown = site
        .send_app(
            10,
            &format!("POST recipes/{id}/photo-uploads"),
            json!({}),
            &format!("PUT recipes/{id}/photo"),
        )
        .await;
    assert_eq!(shown["id"], id);
    assert_eq!((&shown["photo"]["width"], &shown["photo"]["height"]), size);
    let shown = site
        .send_app(
            20,
            &format!("POST entries/{entry}/picture-uploads"),
            json!({}),
            &format!("PUT entries/{entry}/picture"),
        )
        .await;
    assert_eq!(shown["id"], entry);
    assert_eq!(shown["picture"]["kind"], "own");
    let shown = site
        .send_app(
            30,
            "POST photo-uploads",
            json!({"entryIds":[entry]}),
            "POST photo-uploads/{id}/attach",
        )
        .await;
    assert_eq!(shown["photo"]["entryIds"], json!([entry]));
    assert_eq!(shown["skippedEntryIds"], json!([]));

    // A copy of a recipe gets a copy of its photo.
    let before = site.objects.keys().len();
    let copy = site
        .ask(&format!("POST {recipe}/copy"), json!({}), 201)
        .await;
    site.shows(&copy["recipe"]["photo"]).await;
    let id = json!({"id":"19750000-0000-4000-8000-000000000012"});
    let route = format!("POST {}/copy", &recipe["/api/".len()..]);
    let (_, copy) = site.app(40, &route, &id, 201).await;
    assert_eq!(copy["id"], id["id"]);
    assert_eq!((&copy["photo"]["width"], &copy["photo"]["height"]), size);
    assert_eq!(site.objects.keys().len(), before + 6);
}
