//! Spotify's API. Its answers and the addresses in them say who somebody is, so keep
//! them out of errors and logs.
use crate::core::spotify::{Ask, Error, Grant, PAGE, Result, Spotify};
use kamille_platform::{outside, settings};
use reqwest::{Client, ClientBuilder, Response};
use serde_json::Value;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

impl From<reqwest::Error> for Error {
    fn from(_: reqwest::Error) -> Self {
        Self::Unavailable
    }
}

/// It follows no redirect, which could take a token elsewhere, and sends nothing twice.
fn client() -> ClientBuilder {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
}
fn path(ask: Ask<'_>) -> String {
    match ask {
        Ask::Me => "me".into(),
        Ask::Plays { after } => format!("me/player/recently-played?limit={PAGE}&after={after}"),
        Ask::Top { kind, range } => format!("me/top/{kind}s?limit={PAGE}&time_range={range}"),
        Ask::Playlists { offset } => format!("me/playlists?limit={PAGE}&offset={offset}"),
        Ask::Playlist(id) => format!("playlists/{id}?fields=id,name,images,owner"),
        Ask::Entries { playlist, offset } => {
            format!(
                "playlists/{playlist}/items?limit=100&offset={offset}&additional_types=track,episode"
            )
        }
        Ask::Liked { offset } => format!("me/tracks?limit={PAGE}&offset={offset}"),
        Ask::Tracks(ids) => format!("tracks?ids={}", ids.join(",")),
    }
}

/// The longest wait that Kamille takes from an answer, in seconds. Neither a restart nor
/// connecting again ends the wait of an account, so one wrong number must not stop it for good.
const LONGEST: i64 = 24 * 60 * 60;

/// Until when no request goes out. Spotify refused one kind of request and wants no other try
/// before that time. Its limits count for groups of requests that it does not publish, so all
/// of them wait. A restart forgets this, but the wait of each account is in the database too.
#[derive(Default)]
struct Pause(Mutex<Option<Instant>>);
static PAUSE: Pause = Pause(Mutex::new(None));
impl Pause {
    fn check(&self) -> Result<()> {
        let until = *self.0.lock().unwrap();
        let left = until.and_then(|until| until.checked_duration_since(Instant::now()));
        left.map_or(Ok(()), |left| Err(Error::Quota(left.as_secs() as i64 + 1)))
    }
    fn begin(&self, seconds: i64) {
        *self.0.lock().unwrap() = Instant::now().checked_add(Duration::from_secs(seconds as u64));
    }
    /// Begins when this answer says so.
    fn heed(&self, answer: Result<Value>) -> Result<Value> {
        if let Err(Error::Quota(seconds)) = answer {
            self.begin(seconds);
        }
        answer
    }
}

pub(crate) struct Api {
    pause: &'static Pause,
    client: Client,
    id: String,
    secret: String,
    token_url: String,
    base: String,
}
impl Api {
    /// None without the settings for Spotify.
    pub(crate) fn configured() -> Result<Option<Self>> {
        let Some((id, secret)) = settings::credentials("spotify") else {
            return Ok(None);
        };
        Ok(Some(Self {
            pause: &PAUSE,
            client: client().build()?,
            id,
            secret,
            token_url: outside::service("https://accounts.spotify.com/api/token").into(),
            base: outside::service("https://api.spotify.com/v1").into(),
        }))
    }
    /// For a test that answers at this address.
    #[cfg(test)]
    pub(crate) fn at(base: &str) -> Self {
        Self {
            pause: Box::leak(Box::default()),
            client: client().no_proxy().build().unwrap(),
            token_url: format!("{base}/token"),
            base: base.into(),
            id: "test".into(),
            secret: "test".into(),
        }
    }
}
impl Spotify for Api {
    async fn grant(&self, grant: Grant<'_>) -> Result<Value> {
        self.pause.check()?;
        let redirect = kamille_platform::origin::callback("spotify");
        let form = match grant {
            Grant::Refresh(token) => {
                vec![("grant_type", "refresh_token"), ("refresh_token", token)]
            }
            Grant::Code(code) => vec![
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect.as_str()),
            ],
        };
        let response = self
            .client
            .post(&self.token_url)
            .basic_auth(&self.id, Some(&self.secret))
            .form(&form)
            .send()
            .await?;
        let answer = read(response, matches!(grant, Grant::Refresh(_))).await;
        self.pause.heed(answer)
    }
    async fn get(&self, access: &str, ask: Ask<'_>) -> Result<Value> {
        self.pause.check()?;
        let request = self.client.get(format!("{}/{}", self.base, path(ask)));
        let answer = read(request.bearer_auth(access).send().await?, false).await;
        self.pause.heed(answer)
    }
}
/// The answer if it is JSON. An error if it breaks off or is too long.
async fn body(mut r: Response) -> Result<Option<Value>> {
    let mut bytes = vec![];
    while let Some(chunk) = r.chunk().await? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(Error::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes).ok())
}
async fn read(r: Response, refresh: bool) -> Result<Value> {
    let status = r.status().as_u16();
    if status == 429 {
        let wait = r
            .headers()
            .get("retry-after")
            .and_then(|s| s.to_str().ok()?.parse::<i64>().ok())
            .filter(|v| *v > 0)
            .map(|v| v.min(LONGEST));
        let data = body(r).await.ok().flatten().unwrap_or_default();
        return Err(if data["error"]["reason"] == "QUOTA_EXCEEDED" {
            Error::Quota(wait.unwrap_or(3600))
        } else {
            Error::Rate(wait.unwrap_or(60))
        });
    }
    if status == 404 {
        return Err(Error::Missing);
    }
    let data = body(r).await?;
    match status {
        200..=299 => data.ok_or(Error::Unavailable),
        400..=499 if refresh && data.is_some_and(|v| v["error"] == "invalid_grant") => {
            Err(Error::Grant)
        }
        401 | 403 => Err(Error::Denied(status)),
        _ => Err(Error::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Spotify answers this, and anything after it with success.
    async fn answering(answer: String) -> Api {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = Api::at(&format!("http://{}", listener.local_addr().unwrap()));
        tokio::spawn(async move {
            let mut answers = vec!["HTTP/1.1 200 OK\r\n\r\n{}".to_owned(), answer];
            while let Some(answer) = answers.pop() {
                let (mut client, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let _ = client.read(&mut request).await.unwrap();
                let length = answer.split_once("\r\n\r\n").unwrap().1.len();
                let length = format!("\r\nconnection: close\r\ncontent-length: {length}\r\n");
                // The client may hang up before the end of a long answer.
                let _ = client
                    .write_all(answer.replacen("\r\n", &length, 1).as_bytes())
                    .await;
            }
        });
        api
    }

    #[tokio::test]
    async fn each_answer_has_one_meaning() {
        let wait = |header: &str| format!("429 Too Many Requests\r\n{header}\r\n");
        let refused = r#"{"error":"invalid_grant"}"#;
        for (answer, expected) in [
            ("200 OK\r\n\r\n{\"id\":1}".to_owned(), Ok(json!({"id":1}))),
            ("200 OK\r\n\r\n<html>".to_owned(), Err(Error::Unavailable)),
            (
                format!("200 OK\r\n\r\n\"{}\"", "x".repeat(8 << 20)),
                Err(Error::Unavailable),
            ),
            (wait("retry-after: 7\r\n"), Err(Error::Rate(7))),
            (wait("retry-after: 2000000000\r\n"), Err(Error::Rate(86400))),
            (wait("retry-after: -7\r\n"), Err(Error::Rate(60))),
            (wait("retry-after: soon\r\n"), Err(Error::Rate(60))),
            (wait(""), Err(Error::Rate(60))),
            (
                "401 Unauthorized\r\n\r\n".to_owned(),
                Err(Error::Denied(401)),
            ),
            ("403 Forbidden\r\n\r\n".to_owned(), Err(Error::Denied(403))),
            ("404 Not Found\r\n\r\n".to_owned(), Err(Error::Missing)),
            (
                "302 Found\r\nlocation: /me\r\n\r\n".to_owned(),
                Err(Error::Unavailable),
            ),
            // Only a token that Spotify refuses needs the person.
            (
                format!("400 Bad Request\r\n\r\n{refused}"),
                Err(Error::Unavailable),
            ),
        ] {
            let api = answering(format!("HTTP/1.1 {answer}")).await;
            assert_eq!(api.get("token", Ask::Me).await, expected, "{answer:.60}");
        }
        // Spotify names a time for all accounts. Until then nothing is sent.
        let full = |header: &str| {
            let body = r#"{"error":{"status":429,"reason":"QUOTA_EXCEEDED"}}"#;
            format!("HTTP/1.1 {}{body}", wait(header))
        };
        for (header, seconds) in [("", 3600), ("retry-after: 2000000000\r\n", 86400)] {
            let api = answering(full(header)).await;
            for _ in 0..2 {
                let refused = api.get("token", Ask::Me).await;
                assert_eq!(refused, Err(Error::Quota(seconds)));
            }
        }
        let full = full("retry-after: 90\r\n");
        let api = answering(full.clone()).await;
        assert_eq!(api.get("token", Ask::Me).await, Err(Error::Quota(90)));
        assert_eq!(api.get("other", Ask::Me).await, Err(Error::Quota(90)));
        assert_eq!(
            api.grant(Grant::Refresh("old")).await,
            Err(Error::Quota(90))
        );
        api.pause.begin(0);
        assert_eq!(api.get("other", Ask::Me).await, Ok(json!({})));
        let api = answering(full).await;
        for _ in 0..2 {
            let refused = api.grant(Grant::Refresh("old")).await;
            assert_eq!(refused, Err(Error::Quota(90)));
        }
        let refused = format!("HTTP/1.1 400 Bad Request\r\n\r\n{refused}");
        let api = answering(refused.clone()).await;
        assert_eq!(api.grant(Grant::Refresh("token")).await, Err(Error::Grant));
        let api = answering(refused).await;
        let answer = api.grant(Grant::Code("code")).await;
        assert_eq!(answer, Err(Error::Unavailable));
    }
}
