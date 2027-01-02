//! Open-Meteo's public geocoder. The caller authenticates and charges the
//! shared search limit first. Never forward a user's headers or raw URL.
use crate::core::places::{Found, found};
use kamille_platform::outside;
use reqwest::{Client, redirect::Policy};
use std::{sync::LazyLock, time::Duration};

fn endpoint() -> &'static str {
    outside::service("https://geocoding-api.open-meteo.com/v1/search")
}
static CLIENT: LazyLock<Result<Client, reqwest::Error>> = LazyLock::new(|| {
    Client::builder()
        // A stand-in on this machine has no certificate.
        .https_only(!cfg!(feature = "queue-rehearsal"))
        .no_proxy()
        .redirect(Policy::none())
        .user_agent("Kamille/1.0 (weather)")
        .timeout(Duration::from_secs(5))
        .build()
});

/// The places for a text from `search_text`, or nothing if the service does not answer.
pub(crate) async fn search(text: &str) -> Option<Vec<Found>> {
    ask(CLIENT.as_ref().ok()?, endpoint(), text).await
}

async fn ask(client: &Client, endpoint: &str, name: &str) -> Option<Vec<Found>> {
    let mut response = client
        .get(endpoint)
        .query(&[
            ("name", name),
            ("count", "6"),
            ("language", "en"),
            ("format", "json"),
        ])
        .header("accept", "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > 262144 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(found(&serde_json::from_slice(&data).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::places::web_places;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A build without the feature sends nothing unencrypted. A refused connection is another error.
    #[cfg(not(feature = "queue-rehearsal"))]
    #[tokio::test]
    async fn only_an_encrypted_address_is_asked() {
        let client = CLIENT.as_ref().unwrap();
        let error = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
        assert!(error.is_builder(), "{error:?}");
    }
    #[tokio::test]
    async fn provider_request_uses_only_the_expected_parameters() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let service = format!("http://{}", listener.local_addr().unwrap());
        // The first request gets the places, and every other one is sent elsewhere.
        let elsewhere = format!("307 Temporary Redirect\r\nlocation: {service}/search");
        let server = tokio::spawn(async move {
            let places = r#"{"results":[{"name":"City","latitude":4.89,"longitude":0.04}]}"#;
            let mut asked = vec![];
            for (head, body) in [("200 OK", places), (&*elsewhere, "")] {
                let (mut client, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let length = client.read(&mut request).await.unwrap();
                asked.push(String::from_utf8_lossy(&request[..length]).to_lowercase());
                let length = body.len();
                let answer = format!(
                    "HTTP/1.1 {head}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{body}"
                );
                client.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .unwrap();
        let address = format!("{service}/search");
        let found = ask(&client, &address, "A&B City").await.unwrap();
        assert_eq!(
            web_places(&found),
            json!({"places":[{"name":"City","region":null,"latitude":4.9,"longitude":0.0}]})
        );
        assert!(ask(&client, &address, "A&B City").await.is_none());
        for request in server.await.unwrap() {
            let (first, headers) = request.split_once("\r\n").unwrap();
            assert_eq!(
                first,
                "get /search?name=a%26b+city&count=6&language=en&format=json http/1.1"
            );
            assert!(!headers.contains("authorization") && !headers.contains("cookie"));
        }
    }
}
