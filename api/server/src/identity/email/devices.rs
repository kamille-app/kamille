//! Which devices an account has signed in on, and the email about a new one.
//! A browser proves itself with a random cookie, the iPhone app with an ID it
//! keeps. Neither signs anyone in. Only a keyed hash is stored, per account,
//! so a shared browser is known to each account on its own.
use super::*;
use axum::http::HeaderValue;

/// How the iPhone app names its installation. The app sends no cookies.
const APP_DEVICE: &str = "x-kamille-device";
const COOKIE_AGE: u32 = 31_536_000;

fn cookie_name(origin: &str) -> &'static str {
    if origin.starts_with("https://") {
        "__Secure-better-auth.known_device"
    } else {
        "better-auth.known_device"
    }
}

fn browser_device(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .find_map(|(k, v)| {
            (k == name && v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| v.to_owned())
        })
}

fn app_device(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(APP_DEVICE).iter();
    let id = values.next()?.to_str().ok()?;
    ((16..=128).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_graphic())
        && values.next().is_none())
    .then(|| id.to_owned())
}

/// Fixed words only. The header is the caller's own text and must never be
/// repeated in an email.
fn describe(agent: &str, app: bool) -> String {
    let has = |words: &[&str]| words.iter().any(|w| agent.contains(w));
    if app {
        return if agent.starts_with("Kamille/") {
            "Kamille for iPhone"
        } else {
            "An app"
        }
        .to_owned();
    }
    // Nearly every browser also names Chrome or Safari, so those come last.
    let browser = [
        ("Microsoft Edge", &["Edg/", "EdgA/", "EdgiOS/"][..]),
        ("Opera", &["OPR/", "OPT/"]),
        ("Samsung Internet", &["SamsungBrowser/"]),
        ("Firefox", &["Firefox/", "FxiOS/"]),
        ("Chrome", &["Chrome/", "CriOS/"]),
        ("Safari", &["Safari/"]),
    ]
    .into_iter()
    .find(|(_, words)| has(words))
    .map_or("A browser", |(name, _)| name);
    let system = [
        ("an iPhone", &["iPhone"][..]),
        ("an iPad", &["iPad"]),
        ("Android", &["Android"]),
        ("Windows", &["Windows"]),
        ("a Chromebook", &["CrOS"]),
        ("a Mac", &["Macintosh"]),
        ("Linux", &["Linux"]),
    ]
    .into_iter()
    .find(|(_, words)| has(words));
    match system {
        Some((name, _)) => format!("{browser} on {name}"),
        None => browser.to_owned(),
    }
}

fn note(device: &str, at: chrono::DateTime<chrono::Utc>, ip: Option<&str>) -> String {
    let network = match ip {
        // client_ip keeps the network half of an IPv6 address only.
        Some(ip) if ip.contains(':') => format!("\nNetwork: {ip}/64"),
        Some(ip) => format!("\nIP address: {ip}"),
        None => String::new(),
    };
    format!(
        "Someone just signed in to your Kamille account on a device we haven't seen you use before.\n\n\
         Device: {device}\nTime: {} UTC{network}\n\n\
         If this was you, you can ignore this email. A private window, or a browser whose cookies were cleared, also counts as new.\n\n\
         If it wasn't you, change your password now. That signs out every other device and disconnects AI apps. If you can't sign in, choose Forgot password.",
        at.format("%B %-d, %Y at %H:%M")
    )
}

impl Identity {
    // The row that shares its ID with the group says that the account's
    // devices are being recorded. Without it, nobody can tell a new device
    // from one used before this existed.
    fn device_group(&self, user: &str) -> String {
        format!(
            "known-device:{}",
            signed(&self.secret, &["known-devices", user])
        )
    }
    fn device_key(&self, user: &str, device: &str) -> String {
        format!(
            "known-device:{}",
            signed(&self.secret, &["known-device", user, device])
        )
    }
    fn device(&self, headers: &HeaderMap, app: bool) -> Option<String> {
        if app {
            app_device(headers)
        } else {
            browser_device(headers, cookie_name(&self.origin))
        }
    }

    // A row lasts a year from its last use. Visits renew it at most once a
    // month. The value is the user ID, which account deletion erases by.
    async fn save_device(
        &self,
        tx: &mut Tx<'_>,
        user: &str,
        key: &str,
    ) -> Result<bool, CheckError> {
        Ok(sqlx::query(
            "INSERT INTO public.verification AS v(id,identifier,value,created_at,updated_at,expires_at)
             VALUES ($1,$2,$3,timezone('utc',now()),timezone('utc',now()),timezone('utc',now())
               +CASE WHEN $1=$2 THEN interval '10 years' ELSE interval '1 year' END)
             ON CONFLICT (id) DO UPDATE SET updated_at=excluded.updated_at,expires_at=excluded.expires_at
             WHERE v.expires_at<excluded.expires_at-interval '30 days'",
        )
        .bind(key)
        .bind(self.device_group(user))
        .bind(user)
        .execute(&mut **tx)
        .await?
        .rows_affected()
            == 1)
    }

    fn device_cookie(&self, device: &str, out: &mut HeaderMap) -> Result<(), CheckError> {
        let name = cookie_name(&self.origin);
        let secure = if self.origin.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        let cookie: HeaderValue = format!(
            "{name}={device}; Path=/api; HttpOnly; SameSite=Strict{secure}; Max-Age={COOKIE_AGE}"
        )
        .parse()
        .map_err(|_| CheckError::Unavailable)?;
        out.append(header::SET_COOKIE, cookie);
        Ok(())
    }

    /// Records the device that just proved the account's password or inbox.
    /// Returns whether its owner should hear about it. The first sign-in
    /// after sign-up, or after this was released, only starts the record.
    pub(in crate::identity) async fn recognize_device(
        &self,
        tx: &mut Tx<'_>,
        user: &str,
        headers: &HeaderMap,
        app: bool,
        out: &mut HeaderMap,
    ) -> Result<bool, CheckError> {
        let device = self.device(headers, app);
        let group = self.device_group(user);
        let key = device.as_deref().map(|d| self.device_key(user, d));
        let (recorded, known): (bool, bool) = sqlx::query_as(
            "SELECT coalesce(bool_or(id=$1),false),coalesce(bool_or(id=$2),false)
             FROM public.verification WHERE id IN ($1,$2) AND expires_at>timezone('utc',now())",
        )
        .bind(&group)
        .bind(&key)
        .fetch_one(&mut **tx)
        .await?;
        self.save_device(tx, user, &group).await?;
        if app {
            if let Some(key) = key {
                self.save_device(tx, user, &key).await?;
            }
        } else {
            // Keep a cookie that another account on this browser relies on.
            let device = device.unwrap_or_else(random_token);
            self.save_device(tx, user, &self.device_key(user, &device))
                .await?;
            self.device_cookie(&device, out)?;
        }
        Ok(recorded && !known)
    }

    /// A browser that is already signed in is known, also when it signed in
    /// before devices were recorded. Requests of one page can arrive together,
    /// so all of them have to pick the same cookie.
    pub(in crate::identity) async fn adopt_device(
        &self,
        tx: &mut Tx<'_>,
        session: &Session,
        headers: &HeaderMap,
        out: &mut HeaderMap,
    ) -> Result<(), CheckError> {
        let current = self.device(headers, false);
        let missing = current.is_none();
        let device = current
            .unwrap_or_else(|| signed(&self.secret, &["device-cookie", &session.session_id]));
        let user = &session.user_id;
        let saved = self
            .save_device(tx, user, &self.device_key(user, &device))
            .await?;
        if saved {
            self.save_device(tx, user, &self.device_group(user)).await?;
        }
        if saved || missing {
            self.device_cookie(&device, out)?;
        }
        Ok(())
    }

    /// Whatever signs every other device out also makes each of them new
    /// again, so that a stranger who was in once is noticed the next time.
    pub(in crate::identity) async fn forget_devices(
        &self,
        tx: &mut Tx<'_>,
        user: &str,
        headers: &HeaderMap,
    ) -> Result<(), CheckError> {
        let here = self
            .device(headers, false)
            .map(|d| self.device_key(user, &d));
        sqlx::query(
            "DELETE FROM public.verification WHERE identifier=$1 AND id<>$1 AND id IS DISTINCT FROM $2",
        )
        .bind(self.device_group(user))
        .bind(here)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Sends in the background after the sign-in is committed. A failed or
    /// slow email never holds up or undoes the sign-in.
    pub(in crate::identity) fn announce_device(
        self: &Arc<Self>,
        user: &str,
        email: &str,
        headers: &HeaderMap,
        app: bool,
    ) {
        if hit("new-device", user, 10, DAY).is_some() {
            return;
        }
        let agent = headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let note = note(
            &describe(agent, app),
            chrono::Utc::now(),
            client_ip(headers).as_deref(),
        );
        let (auth, email) = (self.clone(), email.to_owned());
        tokio::spawn(async move {
            let url = format!("{}/dashboard/settings/account#change-password", auth.origin);
            if !mail::send(
                &auth,
                &email,
                "New sign-in to your Kamille account",
                &note,
                Some(("Change your password", &url)),
            )
            .await
            {
                tracing::warn!("New device notice failed");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_devices_in_fixed_words() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko)";
        for (agent, expected) in [
            (format!("{mac} Chrome/143.0.0.0 Safari/537.36"), "Chrome on a Mac"),
            (format!("{mac} Version/26.1 Safari/605.1.15"), "Safari on a Mac"),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0".into(),
                "Microsoft Edge on Windows",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/143.0 Mobile/15E148 Safari/604.1".into(),
                "Chrome on an iPhone",
            ),
            (
                "Mozilla/5.0 (Linux; Android 16; SM-S938B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/29.0 Chrome/136.0.0.0 Mobile Safari/537.36".into(),
                "Samsung Internet on Android",
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0".into(),
                "Firefox on Linux",
            ),
            (String::new(), "A browser"),
            ("Visit https://evil.example.test <b>now</b>".into(), "A browser"),
        ] {
            assert_eq!(describe(&agent, false), expected);
        }
        assert_eq!(
            describe("Kamille/12 CFNetwork/3860.100.1 Darwin/25.1.0", true),
            "Kamille for iPhone"
        );
        assert_eq!(describe("curl/8.7.1", true), "An app");
    }

    #[test]
    fn says_when_and_where() {
        let at = "2026-12-31T00:05:09Z".parse().unwrap();
        let text = note("Chrome on a Mac", at, Some("203.0.113.7"));
        assert!(text.contains(
            "Device: Chrome on a Mac\nTime: December 31, 2026 at 00:05 UTC\nIP address: 203.0.113.7\n\n"
        ));
        assert!(note("A browser", at, Some("2001:db8::")).contains("\nNetwork: 2001:db8::/64\n"));
        assert!(note("A browser", at, None).contains("00:05 UTC\n\nIf"));
    }

    #[test]
    fn takes_only_well_formed_device_ids() {
        let name = cookie_name("https://kamille.app");
        let token = random_token();
        let mut headers = HeaderMap::new();
        for value in ["", "short", &"z".repeat(64), &format!("{token}0")] {
            headers.insert(header::COOKIE, format!("{name}={value}").parse().unwrap());
            assert_eq!(browser_device(&headers, name), None);
        }
        headers.insert(
            header::COOKIE,
            format!("a=b; {name}={token}").parse().unwrap(),
        );
        assert_eq!(browser_device(&headers, name), Some(token));
        assert_eq!(browser_device(&headers, "better-auth.known_device"), None);
        assert_eq!(app_device(&headers), None);
        for (value, valid) in [
            ("5a3cbb0e-7f3e-4a55-9c0e-3f1f2f0c9b11", true),
            ("too-short", false),
            ("has spaces in the middle", false),
        ] {
            headers.insert(APP_DEVICE, value.parse().unwrap());
            assert_eq!(app_device(&headers).is_some(), valid);
        }
        headers.insert(APP_DEVICE, "a".repeat(20).parse().unwrap());
        headers.append(APP_DEVICE, "b".repeat(20).parse().unwrap());
        assert_eq!(app_device(&headers), None);
    }
}
