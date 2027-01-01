//! Build the authorization redirect along with the single-use account binding.
//! Only public OAuth configuration crosses this boundary. The browser state
//! and PKCE verifier are inserted or stored by the authenticated caller.
use reqwest::Url;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Redirect {
    pub(crate) client_id: String,
    pub(crate) redirect_uri: String,
    pub(crate) challenge: Option<String>,
}

impl Redirect {
    pub(crate) fn build(&self, provider: &str) -> Option<String> {
        let callback = Url::parse(&self.redirect_uri).ok()?;
        if self.client_id.is_empty()
            || self.client_id.len() > 512
            || self.redirect_uri.len() > 1024
            || !callback.username().is_empty()
            || callback.password().is_some()
            || callback.query().is_some()
            || callback.fragment().is_some()
            || callback.path() != format!("/api/integrations/{provider}/callback")
            || !(callback.scheme() == "https"
                || (callback.scheme() == "http"
                    && matches!(
                        callback.host_str(),
                        Some("localhost" | "127.0.0.1" | "[::1]")
                    )))
        {
            return None;
        }
        let (target, scope) = match provider {
            "github" => ("https://github.com/login/oauth/authorize", ""),
            "google-calendar" => (
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly",
            ),
            "hardcover" => (
                "https://hardcover.app/oauth2/authorize",
                "read:me:content read:library write:library write:reviews read:catalog",
            ),
            "spotify" => (
                "https://accounts.spotify.com/authorize",
                "user-read-recently-played user-top-read playlist-read-private playlist-read-collaborative user-library-read",
            ),
            "strava" => (
                "https://www.strava.com/oauth/authorize",
                "read,activity:read_all",
            ),
            "todoist" => (
                "https://app.todoist.com/oauth/authorize",
                "data:read_write,data:delete,project:delete",
            ),
            "whoop" => (
                "https://api.prod.whoop.com/oauth/oauth2/auth",
                "read:recovery read:cycles read:workout read:sleep read:profile read:body_measurement offline",
            ),
            _ => return None,
        };
        let mut url = Url::parse(target).ok()?;
        {
            let mut params = url.query_pairs_mut();
            params
                .append_pair("client_id", &self.client_id)
                .append_pair("redirect_uri", &self.redirect_uri);
            if provider == "github" {
                params.append_pair("allow_signup", "false");
            } else {
                params
                    .append_pair("response_type", "code")
                    .append_pair("scope", scope);
            }
            // Ask again, also after an approval that left a box unticked.
            if provider == "strava" {
                params.append_pair("approval_prompt", "force");
            }
            if provider == "google-calendar" {
                params
                    .append_pair("access_type", "offline")
                    .append_pair("prompt", "consent select_account");
            }
            if provider == "spotify" {
                // Otherwise Spotify returns at once after an earlier approval.
                params.append_pair("show_dialog", "true");
            }
            if matches!(provider, "google-calendar" | "hardcover") {
                let challenge = self.challenge.as_ref()?;
                if challenge.len() != 43
                    || !challenge
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                {
                    return None;
                }
                params
                    .append_pair("code_challenge", challenge)
                    .append_pair("code_challenge_method", "S256");
            } else if self.challenge.is_some() {
                return None;
            }
        }
        Some(url.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strava_always_shows_its_boxes() {
        let build = |provider: &str| {
            let input = Redirect {
                redirect_uri: format!("https://site.test/api/integrations/{provider}/callback"),
                client_id: "id".into(),
                challenge: None,
            };
            Url::parse(&input.build(provider).unwrap()).unwrap()
        };
        let sent = |url: &Url, name: &str| {
            let mut found = url.query_pairs().filter(|(key, _)| key == name);
            let value = found.next().map(|(_, value)| value.into_owned());
            assert!(found.next().is_none());
            value
        };
        let strava = build("strava");
        assert_eq!(
            strava.as_str().split('?').next(),
            Some("https://www.strava.com/oauth/authorize")
        );
        assert_eq!(sent(&strava, "approval_prompt").as_deref(), Some("force"));
        assert_eq!(
            sent(&strava, "scope").as_deref(),
            Some("read,activity:read_all")
        );
        assert_eq!(sent(&build("whoop"), "approval_prompt"), None);
    }
    #[test]
    fn binds_callback_to_provider_and_enforces_pkce() {
        let mut input = Redirect {
            redirect_uri: "https://site.test/api/integrations/hardcover/callback".into(),
            client_id: "public&scope=bad".into(),
            challenge: None,
        };
        assert!(input.build("hardcover").is_none());
        input.challenge = Some("a".repeat(43));
        let url = input.build("hardcover").unwrap();
        assert!(url.contains("client_id=public%26scope%3Dbad"));
        assert!(!url.contains("state="));
        assert!(input.build("google-calendar").is_none());
        for wrong in ["?code=denied", "#part", "/more"] {
            let callback = input.redirect_uri.clone();
            input.redirect_uri.push_str(wrong);
            assert!(input.build("hardcover").is_none(), "{wrong}");
            input.redirect_uri = callback;
            assert!(input.build("hardcover").is_some());
        }
    }

    #[test]
    fn spotify_always_shows_its_approval_page() {
        let input = Redirect {
            redirect_uri: "https://site.test/api/integrations/spotify/callback".into(),
            client_id: "public".into(),
            challenge: None,
        };
        assert!(input.build("spotify").unwrap().contains("show_dialog=true"));
    }
}
