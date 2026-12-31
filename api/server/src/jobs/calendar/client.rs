use super::{Error, Result, parse};
use chrono::{Days, NaiveDate};
use reqwest::{Client, RequestBuilder};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use url::Url;

pub(super) struct Google {
    http: Client,
    id: String,
    secret: String,
    api: Url,
    token: Url,
    revoke: Url,
}
fn reasons(body: &Value) -> impl Iterator<Item = &str> {
    let error = &body["error"];
    ["errors", "details"]
        .into_iter()
        .filter_map(|k| error[k].as_array())
        .flatten()
        .filter_map(|v| v["reason"].as_str())
        .chain(error["status"].as_str())
}
fn classify(status: u16, v: &Value, token: bool) -> Error {
    if status == 429
        || (status == 403
            && reasons(v).any(|s| {
                matches!(
                    s,
                    "rateLimitExceeded"
                        | "userRateLimitExceeded"
                        | "quotaExceeded"
                        | "dailyLimitExceeded"
                        | "RATE_LIMIT_EXCEEDED"
                        | "RESOURCE_EXHAUSTED"
                )
            }))
    {
        return Error::Rate;
    }
    if token {
        if matches!(
            v["error"].as_str(),
            Some("invalid_grant" | "unauthorized_client")
        ) {
            return Error::Auth;
        }
        return Error::Failed;
    }
    if status == 401 {
        return Error::Unauthorized;
    }
    if reasons(v).any(|s| matches!(s, "accessNotConfigured" | "SERVICE_DISABLED")) {
        return Error::Disabled;
    }
    if reasons(v).any(|s| {
        matches!(
            s,
            "insufficientPermissions" | "ACCESS_TOKEN_SCOPE_INSUFFICIENT"
        )
    }) {
        return Error::Auth;
    }
    if matches!(status, 403 | 404 | 410) {
        return Error::Refused;
    }
    Error::Failed
}
async fn send(build: impl Fn() -> RequestBuilder, token: bool) -> Result<Value> {
    for attempt in 0..4 {
        let mut delay = Duration::from_millis(
            (1000 << attempt) + u64::from(uuid::Uuid::new_v4().as_bytes()[0]) * 4,
        );
        let mut error = Error::Failed;
        if let Ok(mut response) = build().send().await {
            let status = response.status();
            if let Some(s) = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|h| h.parse::<u64>().ok())
            {
                delay = delay.max(Duration::from_secs(s));
            }
            let mut bytes = vec![];
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::Failed)? {
                if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
                    return Err(Error::Failed);
                }
                bytes.extend_from_slice(&chunk);
            }
            let value = serde_json::from_slice::<Value>(&bytes);
            if status.is_success() {
                return value.map_err(|_| Error::Failed);
            }
            error = classify(status.as_u16(), &value.unwrap_or_default(), token);
            if error != Error::Rate && !status.is_server_error() {
                return Err(error);
            }
        }
        if attempt == 3 || delay > Duration::from_secs(10) {
            return Err(error);
        }
        tokio::time::sleep(delay).await;
    }
    Err(Error::Failed)
}

impl Google {
    #[cfg(all(test, feature = "queue-rehearsal"))]
    pub(super) fn fixture(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        let mut client = Self::new("fixture".into(), "fixture".into()).unwrap();
        client.api = Url::parse(&format!("http://{addr}")).unwrap();
        client.token = client.api.join("/token").unwrap();
        client.revoke = client.api.join("/revoke").unwrap();
        client
    }
    pub(super) fn configured() -> Result<Option<Self>> {
        let Some((id, secret)) = ["GOOGLE_CALENDAR", "GOOGLE"]
            .into_iter()
            .find_map(|prefix| {
                let get = |suffix: &str| {
                    std::env::var(format!("{prefix}_CLIENT_{suffix}"))
                        .ok()
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                };
                Some((get("ID")?, get("SECRET")?))
            })
        else {
            return Ok(None);
        };
        Self::new(id, secret).map(Some)
    }
    fn new(id: String, secret: String) -> Result<Self> {
        Ok(Self {
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|_| Error::Failed)?,
            id,
            secret,
            api: Url::parse("https://www.googleapis.com/calendar/v3").unwrap(),
            token: Url::parse("https://oauth2.googleapis.com/token").unwrap(),
            revoke: Url::parse("https://oauth2.googleapis.com/revoke").unwrap(),
        })
    }
    pub(super) async fn exchange(&self, code: &str, verifier: &str) -> Result<Value> {
        send(
            || {
                self.http.post(self.token.clone()).form(&[
                    ("client_id", self.id.as_str()),
                    ("client_secret", self.secret.as_str()),
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("code_verifier", verifier),
                    (
                        "redirect_uri",
                        crate::origin::callback("google-calendar").as_str(),
                    ),
                ])
            },
            true,
        )
        .await
    }
    pub(super) async fn renew(&self, refresh: &str) -> Result<Value> {
        send(
            || {
                self.http.post(self.token.clone()).form(&[
                    ("client_id", self.id.as_str()),
                    ("client_secret", self.secret.as_str()),
                    ("refresh_token", refresh),
                    ("grant_type", "refresh_token"),
                ])
            },
            true,
        )
        .await
    }
    /// Ends all access that this refresh token gave. Tried once.
    pub(super) async fn revoke(&self, refresh: &str) -> Result<()> {
        self.http
            .post(self.revoke.clone())
            .form(&[("token", refresh)])
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map(|_| ())
            .map_err(|_| Error::Failed)
    }
    fn endpoint(&self, source: Option<&str>, now: NaiveDate) -> Result<Url> {
        let mut url = self.api.clone();
        if let Some(id) = source {
            if matches!(id, "" | "." | "..") {
                return Err(Error::Failed);
            }
            url.path_segments_mut()
                .unwrap()
                .extend(["calendars", id, "events"]);
            let start = now.checked_sub_days(Days::new(14)).ok_or(Error::Failed)?;
            let end = now.checked_add_days(Days::new(57)).ok_or(Error::Failed)?;
            url.query_pairs_mut().append_pair("singleEvents","true").append_pair("showDeleted","false")
      .append_pair("maxResults","2500").append_pair("maxAttendees","1")
      .append_pair("timeMin",&format!("{start}T00:00:00.000Z")).append_pair("timeMax",&format!("{end}T00:00:00.000Z"))
      .append_pair("fields","kind,nextPageToken,items(id,status,summary,location,start(date,dateTime),end(date,dateTime),transparency,htmlLink,eventType,attendees(self,responseStatus))");
        } else {
            url.path_segments_mut()
                .unwrap()
                .extend(["users", "me", "calendarList"]);
            url.query_pairs_mut().append_pair("showHidden","true").append_pair("maxResults","250")
       .append_pair("fields","nextPageToken,items(id,summary,summaryOverride,backgroundColor,primary,accessRole,timeZone,deleted)");
        }
        Ok(url)
    }
    pub(super) async fn list(
        &self,
        access: &str,
        source: Option<&str>,
        now: NaiveDate,
    ) -> Result<Value> {
        let base = self.endpoint(source, now)?;
        let mut url = base.clone();
        let mut out = BTreeMap::new();
        for _ in 0..40 {
            let page = send(|| self.http.get(url.clone()).bearer_auth(access), false).await?;
            if !page.is_object() {
                return Err(Error::Failed);
            }
            if let Some(rows) = page.get("items") {
                parse::collect(
                    &mut out,
                    rows.as_array().ok_or(Error::Failed)?,
                    source.is_some(),
                );
            } else if source.is_some() && page["kind"] != "calendar#events" {
                return Err(Error::Failed);
            }
            match page.get("nextPageToken") {
                None | Some(Value::Null) => return Ok(Value::Array(out.into_values().collect())),
                Some(Value::String(s)) if s.is_empty() => {
                    return Ok(Value::Array(out.into_values().collect()));
                }
                Some(Value::String(s)) => {
                    url = base.clone();
                    url.query_pairs_mut().append_pair("pageToken", s);
                }
                _ => return Err(Error::Failed),
            }
        }
        Err(Error::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn errors_have_distinct_effects() {
        for (reason, expected) in [
            ("quotaExceeded", Error::Rate),
            ("SERVICE_DISABLED", Error::Disabled),
            ("insufficientPermissions", Error::Auth),
            ("forbidden", Error::Refused),
        ] {
            assert_eq!(
                classify(
                    403,
                    &json!({"error":{"details":[{"reason":reason}]}}),
                    false
                ),
                expected
            );
        }
        assert_eq!(
            classify(400, &json!({"error":"invalid_grant"}), true),
            Error::Auth
        );
        assert_eq!(classify(401, &Value::Null, false), Error::Unauthorized);
    }
    #[test]
    fn fixed_window_and_escaped_calendar() {
        let google = Google::new("test".into(), "test".into()).unwrap();
        let url = google
            .endpoint(Some("x/y?#"), "2026-12-29".parse().unwrap())
            .unwrap();
        assert_eq!(url.path(), "/calendar/v3/calendars/x%2Fy%3F%23/events");
        let args = url.query_pairs().collect::<BTreeMap<_, _>>();
        assert_eq!(args["timeMin"], "2026-12-15T00:00:00.000Z");
        assert_eq!(args["timeMax"], "2027-02-24T00:00:00.000Z");
        assert!(!args["fields"].contains("description"));
    }
}
