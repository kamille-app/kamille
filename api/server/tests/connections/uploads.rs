//! A picture from the phone app, from the first request to the picture that it shows:
//! reserved, sent to the storage, checked, and read back at the address in the answer.
use super::site::Site;
use axum::{
    Router,
    body::{Bytes, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{DynamicImage, GenericImageView, ImageFormat};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Cursor,
    sync::{Arc, Mutex},
};

/// The files by their path, each with its type.
type Files = Arc<Mutex<BTreeMap<String, (String, Bytes)>>>;

/// Keeps what is sent. It does not check a signature: the Compose rehearsal has a real
/// storage for that.
async fn store(State(files): State<Files>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_owned();
    if !parts.uri.query().unwrap_or("").contains("X-Amz-Signature=") {
        return StatusCode::FORBIDDEN.into_response();
    }
    if parts.method == Method::PUT {
        let kind = parts.headers[header::CONTENT_TYPE].to_str().unwrap().into();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        files.lock().unwrap().insert(path, (kind, body));
        return StatusCode::OK.into_response();
    }
    if parts.method == Method::DELETE {
        files.lock().unwrap().remove(&path);
        return StatusCode::NO_CONTENT.into_response();
    }
    match files.lock().unwrap().get(&path).cloned() {
        Some((kind, bytes)) => ([(header::CONTENT_TYPE, kind)], bytes).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What a camera may leave in a file. A decoder skips it after the end of the picture.
const PRIVATE: &[u8] = b"taken at home";

fn photo() -> Vec<u8> {
    let mut png = Cursor::new(vec![]);
    DynamicImage::new_rgb8(300, 200)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    [png.into_inner().as_slice(), PRIVATE].concat()
}

struct Phone {
    site: Site,
    files: Files,
}
impl Phone {
    async fn send(&self, route: &str, body: &Value) -> (u16, Value) {
        let request = self.site.request("app", route).json(body);
        let request = request.header("idempotency-key", uuid::Uuid::new_v4().to_string());
        let reply = request.send().await.unwrap();
        let status = reply.status().as_u16();
        (status, reply.json().await.unwrap_or_default())
    }

    /// Asks for an address and sends the bytes there, as the answer says.
    async fn upload(&self, route: &str, bytes: &[u8]) -> (String, String) {
        let asked = json!({"contentType":"image/png","sizeBytes":bytes.len()});
        let (status, ticket) = self.send(route, &asked).await;
        assert_eq!(status, 201, "{route} {ticket}");
        let address = ticket["putUrl"].as_str().unwrap().to_owned();
        let kind = ticket["headers"]["Content-Type"].as_str().unwrap();
        let put = reqwest::Client::builder().no_proxy().build().unwrap();
        let put = put.put(&address).header("content-type", kind);
        let sent = put.body(bytes.to_vec()).send().await.unwrap();
        assert_eq!(sent.status(), 200, "{route}");
        (ticket["id"].as_str().unwrap().to_owned(), address)
    }

    /// Opens the address in an answer and gives the size of the picture there.
    async fn shown(&self, address: &Value, sent_to: &str) -> (u32, u32) {
        let address = address.as_str().unwrap();
        let path = |url: &str| url.split('?').next().unwrap().to_owned();
        assert_ne!(
            path(address),
            path(sent_to),
            "the phone can still change it"
        );
        let get = reqwest::Client::builder().no_proxy().build().unwrap();
        let reply = get.get(address).send().await.unwrap();
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()[header::CONTENT_TYPE.as_str()], "image/webp");
        let bytes = reply.bytes().await.unwrap();
        assert!(!bytes.windows(PRIVATE.len()).any(|part| part == PRIVATE));
        image::load_from_memory(&bytes).unwrap().dimensions()
    }

    fn kept(&self) -> usize {
        self.files.lock().unwrap().len()
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_picture_from_the_phone_is_shown() {
    let files = Files::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(store).with_state(files.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // With the workers: without them no fitness data can change.
    let site = Site::start_with(true, Some(address)).await;
    let phone = Phone { site, files };
    let (photo, text) = (photo(), vec![b'x'; 300]);

    // A profile picture. Neither one that did not arrive nor another file is taken.
    let (reserve, set) = ("POST /api/v1/me/picture-uploads", "PUT /api/v1/me/picture");
    let choose = |id: &str| json!({"uploadId":id,"isPublic":false});
    let asked = json!({"contentType":"image/png","sizeBytes":photo.len()});
    let (_, ticket) = phone.send(reserve, &asked).await;
    let (status, refused) = phone
        .send(set, &choose(ticket["id"].as_str().unwrap()))
        .await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (409, &json!("not_uploaded"))
    );
    let (id, _) = phone.upload(reserve, &text).await;
    let (status, refused) = phone.send(set, &choose(&id)).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (422, &json!("picture_rejected"))
    );

    let before = phone.kept();
    let (id, sent_to) = phone.upload(reserve, &photo).await;
    let (status, me) = phone.send(set, &choose(&id)).await;
    assert_eq!(status, 200, "{me}");
    // What was sent, the clean copy and its two smaller ones.
    assert_eq!(phone.kept(), before + 4);
    assert_eq!(phone.shown(&me["avatarUrl"], &sent_to).await, (64, 43));
    assert_eq!(
        phone.shown(&me["largeAvatarUrl"], &sent_to).await,
        (256, 171)
    );
    let (_, _, again) = phone.site.ask("app", "GET /api/v1/me").await;
    assert_eq!(phone.shown(&again["avatarUrl"], &sent_to).await, (64, 43));

    // A progress photo, which then belongs to a check-in.
    let reserve = "POST /api/v1/fitness/photo-uploads";
    let complete = |id: &str| format!("{reserve}/{id}/complete");
    let (id, _) = phone.upload(reserve, &text).await;
    let (status, refused) = phone.send(&complete(&id), &json!({})).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (422, &json!("photo_rejected"))
    );
    let (id, sent_to) = phone.upload(reserve, &photo).await;
    let (status, done) = phone.send(&complete(&id), &json!({})).await;
    assert_eq!((status, done), (200, json!({"id":id})));
    let entry = json!({"id":uuid::Uuid::new_v4(),"date":"2026-12-07","notes":null,"measurements":[],"photoIds":[id]});
    let (status, saved) = phone
        .send("POST /api/v1/fitness/body-check-ins", &entry)
        .await;
    assert_eq!(status, 201, "{saved}");
    let read = format!(
        "GET /api/v1/fitness/body-check-ins/{}",
        entry["id"].as_str().unwrap()
    );
    let (_, _, read) = phone.site.ask("app", &read).await;
    assert_eq!(read["photos"].as_array().unwrap().len(), 1, "{read}");
    let shown = &read["photos"][0];
    assert_eq!(phone.shown(&shown["url"], &sent_to).await, (300, 200));
    assert_eq!(
        phone.shown(&shown["thumbnailUrl"], &sent_to).await,
        (256, 171)
    );

    // Nobody else gets it, not even with its ID.
    let other = format!("GET /api/files/{id}/view");
    assert_eq!(phone.site.ask("nobody", &other).await.0, 404);
    assert_eq!(*phone.site.lost.lock().unwrap(), 0);
}
