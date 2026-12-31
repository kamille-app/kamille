//! Transactional inbox proofs and notifications after a proven reset/change.
//! The worker's fixed failure alert requires a database claim and verified
//! administrator recipients. The general transport stays private.
use super::*;
use hickory_resolver::{
    TokioAsyncResolver,
    error::{ResolveError, ResolveErrorKind},
    proto::op::ResponseCode,
};

pub(super) fn domain(email: &str) -> Option<&str> {
    let (local, domain) = email.split_once('@')?;
    let local_char = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
    if !(1..=64).contains(&local.len())
        || !local.bytes().all(local_char)
        || domain.len() > 253
        || !domain.contains('.')
        || !domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(domain)
}

fn reserved(domain: &str) -> bool {
    matches!(
        domain.rsplit('.').next(),
        Some("example" | "test" | "invalid" | "localhost")
    ) || ["example.com", "example.net", "example.org"]
        .iter()
        .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
}

// Mail delivery always requires an explicit mode. A copied allowlist or
// Cloudflare token alone must never enable a transport.
fn permitted(mode: &str, to: &str, domain: &str, list: &str) -> bool {
    mode.eq_ignore_ascii_case("live")
        || (mode.eq_ignore_ascii_case("allowlist") && allowlisted(to, domain, list))
}

pub fn validate_mail() -> Result<(), &'static str> {
    match config("EMAIL_DELIVERY").to_ascii_lowercase().as_str() {
        "" | "off" => return Ok(()),
        "allowlist" | "live" => {}
        _ => return Err("invalid EMAIL_DELIVERY"),
    }
    if config("KAMILLE_PUBLIC_ORIGIN").is_empty() {
        return Err("missing KAMILLE_PUBLIC_ORIGIN for email delivery");
    }
    if from(&config("EMAIL_FROM")).is_none() {
        return Err("missing or invalid EMAIL_FROM");
    }
    if config("CLOUDFLARE_ACCOUNT_ID").is_empty() || config("CLOUDFLARE_EMAIL_API_TOKEN").is_empty()
    {
        return Err("missing Cloudflare email configuration");
    }
    Ok(())
}

fn allowlisted(to: &str, domain: &str, list: &str) -> bool {
    list.split(',')
        .map(|part| part.trim().to_lowercase())
        .any(|entry| entry == to || entry.strip_prefix('@').unwrap_or(&entry) == domain)
}

fn nx_domain(e: &ResolveError) -> bool {
    matches!(
        e.kind(),
        ResolveErrorKind::NoRecordsFound {
            response_code: ResponseCode::NXDomain,
            ..
        }
    )
}

async fn deliverable(domain: &str) -> bool {
    let Ok(resolver) = TokioAsyncResolver::tokio_from_system_conf() else {
        return true;
    };
    let name = format!("{domain}.");
    match resolver.mx_lookup(name.as_str()).await {
        // A null MX is an explicit opt-out. An absent MX can still receive
        // mail through A/AAAA. Never treat a resolver outage as a rejection.
        Ok(records) => {
            records.iter().next().is_none() || records.iter().any(|mx| !mx.exchange().is_root())
        }
        Err(e) if matches!(e.kind(), ResolveErrorKind::NoRecordsFound { .. }) => {
            let (a, aaaa) = tokio::join!(
                resolver.ipv4_lookup(name.as_str()),
                resolver.ipv6_lookup(name.as_str())
            );
            !(a.as_ref().is_err_and(nx_domain) && aaaa.as_ref().is_err_and(nx_domain))
        }
        Err(_) => true,
    }
}

fn config(key: &str) -> String {
    std::env::var(key).unwrap_or_default().trim().to_owned()
}

fn from(raw: &str) -> Option<Value> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let (name, addr) = raw
        .strip_suffix('>')
        .and_then(|s| s.rsplit_once('<'))
        .unwrap_or(("", raw));
    let name = name.trim().trim_matches(['"', '\'']);
    if name.contains(['<', '>']) {
        return None;
    }
    let addr = address(addr)?;
    if name.is_empty() {
        Some(json!({"address":addr}))
    } else {
        Some(json!({"address":addr,"name":name}))
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn message(note: &str, link: Option<(&str, &str)>) -> (String, String) {
    let mut html = "<main><h2>Kamille</h2>".to_owned();
    for paragraph in note.split("\n\n") {
        let lines = escape(paragraph).replace('\n', "<br>");
        html.push_str(&format!("<p>{lines}</p>"));
    }
    let mut text = note.to_owned();
    if let Some((label, url)) = link {
        html.push_str(&format!(
            "<p><a href=\"{}\">{}</a></p>",
            escape(url),
            escape(label)
        ));
        text.push_str(&format!("\n\n{label}: {url}"));
    }
    html.push_str("</main>");
    (html, text)
}

fn accepted(result: &Value, to: &str) -> bool {
    result["success"] == true
        && !result["result"]["permanent_bounces"]
            .as_array()
            .is_some_and(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .any(|s| s.trim().eq_ignore_ascii_case(to))
            })
}

pub(super) async fn existing(auth: &Identity, to: &str) -> bool {
    send(auth,to,"You already have a Kamille account",
        "This email is already linked to a Kamille account. Sign in or request a password reset. If you didn't ask for this, ignore this email.",
        Some(("Open Kamille",&auth.origin))).await
}

pub(in crate::identity) async fn send(
    auth: &Identity,
    to: &str,
    subject: &str,
    note: &str,
    link: Option<(&str, &str)>,
) -> bool {
    let Some(to) = address(to) else { return false };
    let (html, text) = message(note, link);
    #[cfg(test)]
    super::integration::record(&to, subject, &text);
    deliver(&auth.client, &auth.origin, to, subject, html, text).await == Delivery::Sent
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Sent,
    NotSent,
    Permanent,
    Suppressed,
    Unknown,
}

pub(crate) async fn check_in_email(recipient: &str) -> Delivery {
    notification_email(
        recipient,
        "Your weekly check-in is ready",
        "Your weekly nutrition check-in is ready to review.",
        "Review check-in",
        &format!("{}/dashboard/health?tab=strategy", crate::origin::public()),
    )
    .await
}

pub(crate) async fn notification_email(
    recipient: &str,
    subject: &str,
    note: &str,
    label: &str,
    url: &str,
) -> Delivery {
    let Some(to) = address(recipient) else {
        return Delivery::Permanent;
    };
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Delivery::NotSent;
    };
    let (html, text) = message(note, Some((label, url)));
    // Unlike identity proofs, this job has no user initiating a local test.
    if !matches!(
        config("EMAIL_DELIVERY").to_ascii_lowercase().as_str(),
        "live" | "allowlist"
    ) {
        return Delivery::Sent;
    }
    deliver(&client, crate::origin::public(), to, subject, html, text).await
}

pub(crate) async fn summary_email(
    recipient: &str,
    subject: &str,
    html: String,
    text: String,
) -> Delivery {
    let Some(to) = address(recipient) else {
        return Delivery::NotSent;
    };
    if !matches!(
        config("EMAIL_DELIVERY").to_ascii_lowercase().as_str(),
        "live" | "allowlist"
    ) {
        return Delivery::NotSent;
    }
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
    else {
        return Delivery::NotSent;
    };
    deliver_checked(
        &client,
        crate::origin::public(),
        to,
        subject,
        html,
        text,
        Delivery::NotSent,
    )
    .await
}

fn classify(status: u16, result: &Value, to: &str) -> Delivery {
    if (400..500).contains(&status) {
        if result["errors"]
            .as_array()
            .is_some_and(|errors| errors.iter().any(|e| e["code"] == 10205))
        {
            return Delivery::Suppressed;
        }
        return Delivery::NotSent;
    }
    if !(200..300).contains(&status) || result["success"] != true {
        return Delivery::Unknown;
    }
    if accepted(result, to) {
        Delivery::Sent
    } else {
        Delivery::Permanent
    }
}

async fn deliver(
    client: &reqwest::Client,
    origin: &str,
    to: String,
    subject: &str,
    html: String,
    text: String,
) -> Delivery {
    deliver_checked(client, origin, to, subject, html, text, Delivery::Sent).await
}

async fn deliver_checked(
    client: &reqwest::Client,
    origin: &str,
    to: String,
    subject: &str,
    html: String,
    text: String,
    skipped: Delivery,
) -> Delivery {
    let Some(domain) = domain(&to) else {
        return Delivery::Permanent;
    };
    let mode = config("EMAIL_DELIVERY");
    if reserved(domain) {
        // Only the debug Vite workflow shows synthetic messages locally.
        if cfg!(debug_assertions)
            && !mode.eq_ignore_ascii_case("live")
            && origin == crate::origin::VITE
        {
            tracing::info!(%to,%subject,%text,"Local synthetic mail");
        }
        return skipped;
    }
    if cfg!(test) || !permitted(&mode, &to, domain, &config("EMAIL_ALLOWLIST")) {
        return skipped;
    }
    let Some(sender) = from(&config("EMAIL_FROM")) else {
        return Delivery::NotSent;
    };
    if !tokio::time::timeout(Duration::from_secs(2), deliverable(domain))
        .await
        .unwrap_or(true)
    {
        return skipped;
    }
    let account = config("CLOUDFLARE_ACCOUNT_ID");
    let token = config("CLOUDFLARE_EMAIL_API_TOKEN");
    if account.is_empty() || !account.bytes().all(|b| b.is_ascii_alphanumeric()) || token.is_empty()
    {
        return Delivery::NotSent;
    }
    let body = json!({"to":to,"from":sender,"subject":subject,"html":html,"text":text});
    let url = format!("https://api.cloudflare.com/client/v4/accounts/{account}/email/sending/send");
    let response = match client
        .post(url)
        .bearer_auth(token)
        .json(&body)
        .timeout(Duration::from_secs(30))
        .send()
        .await
    {
        Ok(response) => response,
        Err(e) if e.is_connect() => return Delivery::NotSent,
        Err(_) => return Delivery::Unknown,
    };
    let status = response.status().as_u16();
    classify(
        status,
        &response.json::<Value>().await.unwrap_or_default(),
        &to,
    )
}

// The hourly claim stays taken on an uncertain result. Never replay a
// potentially delivered alert simply because the provider response was lost.
pub(crate) async fn worker_alert(pool: &sqlx::PgPool, job: &str) -> Result<(), ()> {
    let enabled = match config("PROBLEM_ALERTS_EMAIL").to_ascii_lowercase().as_str() {
        "on" => true,
        "off" => false,
        _ => config("NODE_ENV") == "production",
    };
    if !enabled || !config("EMAIL_DELIVERY").eq_ignore_ascii_case("live") {
        return Ok(());
    }
    if config("CLOUDFLARE_ACCOUNT_ID").is_empty() || config("CLOUDFLARE_EMAIL_API_TOKEN").is_empty()
    {
        return Err(());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| ())?;
    let recipients =
        sqlx::query_scalar::<_, Vec<String>>("SELECT public.kamille_worker_claim_alert($1)")
            .bind(job)
            .fetch_one(pool)
            .await
            .map_err(|_| ())?;
    let mut sends = tokio::task::JoinSet::new();
    for recipient in recipients {
        let Some(to) = address(&recipient) else {
            continue;
        };
        let subject = format!("Kamille alert: job failed: {job}");
        let (html, text) = message(
            &format!(
                "Job failed: {job}. WorkerError at {} UTC.",
                chrono::Utc::now().format("%Y-%m-%d %H:%M:%S")
            ),
            None,
        );
        let client = client.clone();
        sends.spawn(async move {
            deliver(&client, crate::origin::public(), to, &subject, html, text).await
                == Delivery::Sent
        });
    }
    let mut ok = true;
    while let Some(sent) = sends.join_next().await {
        ok &= matches!(sent, Ok(true));
    }
    if ok { Ok(()) } else { Err(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mail_retries_only_definite_refusals() {
        let to = "probe@example.invalid";
        assert_eq!(classify(429, &Value::Null, to), Delivery::NotSent);
        assert_eq!(
            classify(409, &json!({"errors":[{"code":10205}]}), to),
            Delivery::Suppressed
        );
        assert_eq!(
            classify(503, &json!({"success":false}), to),
            Delivery::Unknown
        );
        assert_eq!(classify(200, &Value::Null, to), Delivery::Unknown);
        assert_eq!(
            classify(
                200,
                &json!({"success":true,"result":{"permanent_bounces":[to]}}),
                to
            ),
            Delivery::Permanent
        );
        assert_eq!(classify(200, &json!({"success":true}), to), Delivery::Sent);
    }

    #[test]
    fn delivery_guards_precede_dns_and_provider() {
        assert_eq!(
            address(" A+b@EXAMPLE.com ").as_deref(),
            Some("a+b@example.com")
        );
        for bad in [
            "a@-x.com",
            "a@x.com\r\nbcc:foo",
            "a@x.com,b@x.com",
            "a@b@x.com",
            "a@localhost",
            "a@x..com",
        ] {
            assert!(address(bad).is_none())
        }
        for d in [
            "example.com",
            "example.net",
            "test.example.org",
            "x.localhost",
            "x.invalid",
            "x.test",
            "x.example",
        ] {
            assert!(reserved(d))
        }
        assert!(!reserved("notexample.com"));
        let to = "test@site.example";
        let domain = "site.example";
        for mode in ["", "off", "OFF", "typo"] {
            assert!(!permitted(mode, to, domain, to));
            assert!(!permitted(mode, to, domain, domain));
        }
        assert!(permitted("live", to, domain, ""));
        assert!(permitted("allowlist", to, domain, to));
        assert!(!permitted("allowlist", to, domain, "other@site.example"));
        assert!(allowlisted(
            "a@example.com",
            "example.com",
            "b@example.org, @EXAMPLE.com"
        ));
        assert!(!allowlisted(
            "a@example.com",
            "example.com",
            "b@example.com"
        ));
    }
    #[test]
    fn safe_content_and_provider_contract() {
        for raw in [
            "",
            " ",
            "Bot <>",
            "bad",
            "a@host.test\nbcc:x",
            "a@host.test, b@host.test",
        ] {
            assert!(from(raw).is_none());
        }
        assert_eq!(
            from("bot@example.com"),
            Some(json!({"address":"bot@example.com"}))
        );
        assert_eq!(
            from("\"Bot\" <bot@example.com>"),
            Some(json!({"name":"Bot","address":"bot@example.com"}))
        );
        let (html, text) = message(
            "Use <test> & code",
            Some(("Click", "https://example.com/?a=1&b=2")),
        );
        assert!(html.contains("Use &lt;test&gt; &amp; code"));
        assert!(html.contains("?a=1&amp;b=2"));
        let (lines, plain) = message("One\n\nTwo\n<three>", None);
        assert!(lines.contains("<p>One</p><p>Two<br>&lt;three&gt;</p>"));
        assert_eq!(plain, "One\n\nTwo\n<three>");
        assert!(text.contains("?a=1&b=2"));
        let to = "a@example.com";
        assert!(accepted(&json!({"success":true}), to));
        assert!(!accepted(
            &json!({"success":true,"result":{"permanent_bounces":["A@example.com"]}}),
            to
        ));
        assert!(!accepted(&json!({}), to));
    }
}
