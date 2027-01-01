//! A meal photo and a recipe photo on the website's own routes: uploaded,
//! attached, shown and deleted, until the worker's job has erased every object.
//! Here and not in tests/, because only this binary can send its requests for
//! objects to a local store.
use super::*;
use crate::public::{
    FileStore,
    app_watching::rehearsal::{Objects, db, login, png, storage, upload},
    files,
};
use axum::body::{Body, to_bytes};
use kamille_api::jobs::storage::rehearse as erase;
use tower::ServiceExt;

const USER: &str = "web-photos";
const DAY: &str = "GET /api/nutrition/day?date=2026-01-02";

struct Site {
    app: Router,
    writer: Writer,
    objects: std::sync::Arc<Objects>,
}
impl Site {
    async fn response(&self, route: &str, body: Value, expected: u16) -> Response {
        let (method, path) = route.split_once(' ').unwrap();
        let request = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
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
        let ticket = self.ask(ticket, details, 200).await;
        let id = json!({"uploadId":ticket["uploadId"]});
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
    /// Load the picture from the address that the browser is sent to.
    async fn shows(&self, response: Response) {
        let address = response.headers()["location"].to_str().unwrap();
        let picture = reqwest::get(files::fixture_url(address.into()))
            .await
            .unwrap();
        assert_eq!(picture.headers()["content-type"], "image/webp");
        let picture = image::load_from_memory(&picture.bytes().await.unwrap()).unwrap();
        assert_eq!((picture.width(), picture.height()), (24, 24));
    }
    /// The file behind an address on the page, if this account may see it.
    async fn file(&self, user: &str, address: &Value) -> Option<Response> {
        let address = address.as_str()?.strip_prefix("/api/files/")?;
        let (id, view) = address.split_once("/view")?;
        let variant = view.strip_prefix("?variant=");
        let file = files::redirect(&self.writer, user, parse_uuid(id)?, variant, false);
        file.await.ok()
    }
}

#[tokio::test]
#[ignore = "scripts/queue-maintenance.sh provisions disposable, restricted roles"]
async fn web_photos_until_erased() {
    let writer = Writer(Some(db("km_media_writer").await));
    let reader = db("km_media_reader").await;
    let site = Site {
        app: routes()
            .layer(Extension(reader.clone()))
            .layer(Extension(writer.clone()))
            .layer(Extension(User { id: USER.into() }))
            .with_state(reader),
        writer,
        objects: storage().await,
    };
    let worker = db("km_media_jobs").await;
    let owner = login("postgres", "KM_MEDIA_OWNER_PASSWORD").await;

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
    assert_eq!(
        (&photo["width"], &photo["height"]),
        (&json!(24), &json!(24))
    );
    for address in ["url", "thumbUrl"] {
        site.shows(site.file(USER, &photo[address]).await.unwrap())
            .await;
        assert!(site.file("app-watch", &photo[address]).await.is_none());
    }

    let recipe = "/api/recipes/19750000-0000-4000-8000-000000000011";
    let attach = format!("POST {recipe}/photo");
    let changed = site
        .send(&format!("{attach}-upload"), json!({}), &attach)
        .await;
    let picture = changed["recipe"]["photo"].clone();
    assert_eq!(
        (&picture["width"], &picture["height"]),
        (&json!(24), &json!(24))
    );
    for address in ["url", "thumbUrl"] {
        let address = format!("GET {}", picture[address].as_str().unwrap());
        site.shows(site.response(&address, Value::Null, 302).await)
            .await;
    }

    // Deleted photos are no longer shown, but their objects wait for the worker.
    let delete = format!(
        "DELETE /api/nutrition/photos/{}",
        photo["id"].as_str().unwrap()
    );
    let deleted = site.ask(&delete, Value::Null, 200).await;
    assert_eq!(deleted, json!({"deleted":true,"remainingEntryIds":[]}));
    assert_eq!(site.ask(DAY, Value::Null, 200).await["photos"], json!([]));
    assert!(site.file(USER, &photo["url"]).await.is_none());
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
}
