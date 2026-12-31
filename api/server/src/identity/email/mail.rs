//! Transactional inbox proofs and notifications after a proven reset/change.
//! The worker's fixed failure alert requires a database claim and verified
//! administrator recipients. The general transport stays private.
use super::*;
use hickory_resolver::{
    TokioResolver,
    config::{ResolverConfig, ResolverOpts},
    lookup::Lookup,
    net::{NetError, runtime::TokioRuntimeProvider},
    proto::rr::{RData, RecordType},
};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set by `validate_mail` alone. A process that skips that check, such as a
/// test or a tool, cannot send mail whatever its settings say.
static CHECKED: AtomicBool = AtomicBool::new(false);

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

/// Check the mail settings and, if they turn mail on, let this process send it.
/// Only the server calls this, before it starts anything that sends.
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
    CHECKED.store(true, Ordering::Release);
    Ok(())
}

/// Whether this process may send mail.
pub fn mail_enabled() -> bool {
    CHECKED.load(Ordering::Acquire)
}

/// The result for a message that must not be sent, or None to send it. For a
/// sign-up code `skipped` counts as sent, so never use it for a missing check.
fn withheld(permitted: bool, checked: bool, skipped: Delivery) -> Option<Delivery> {
    if !permitted {
        Some(skipped)
    } else if !checked {
        tracing::error!("mail not sent: this process did not check its mail settings at start");
        Some(Delivery::NotSent)
    } else {
        None
    }
}

fn allowlisted(to: &str, domain: &str, list: &str) -> bool {
    list.split(',')
        .map(|part| part.trim().to_lowercase())
        .any(|entry| entry == to || entry.strip_prefix('@').unwrap_or(&entry) == domain)
}

async fn deliverable(domain: &str) -> bool {
    match hickory_resolver::system_conf::read_system_conf() {
        Ok((config, options)) => accepts_mail(config, options, domain).await,
        Err(_) => true,
    }
}

async fn accepts_mail(config: ResolverConfig, mut options: ResolverOpts, domain: &str) -> bool {
    let (.., mut servers) = config.into_parts();
    for server in &mut servers {
        // Ask the other name servers before accepting that a domain is missing.
        server.trust_negative_responses = false;
    }
    options.edns0 = false;
    let attempts = std::mem::take(&mut options.attempts);
    let Ok(resolver) = TokioResolver::builder_with_config(
        ResolverConfig::from_name_servers(servers),
        TokioRuntimeProvider::default(),
    )
    .with_options(options)
    .build() else {
        return true;
    };
    let name = format!("{domain}.");
    match lookup(&resolver, attempts, &name, RecordType::MX).await {
        // A null MX is an explicit opt-out. An absent MX can still receive
        // mail through A/AAAA. Never treat a resolver outage as a rejection.
        Ok(records) => {
            let mut hosts = records
                .answers()
                .iter()
                .filter_map(|record| match &record.data {
                    RData::MX(mx) => Some(&mx.exchange),
                    _ => None,
                })
                .peekable();
            hosts.peek().is_none() || hosts.any(|host| !host.is_root())
        }
        Err(NetError::Dns(_)) => {
            let (a, aaaa) = tokio::join!(
                lookup(&resolver, attempts, &name, RecordType::A),
                lookup(&resolver, attempts, &name, RecordType::AAAA)
            );
            !(a.is_err_and(|e| e.is_nx_domain()) && aaaa.is_err_and(|e| e.is_nx_domain()))
        }
        Err(_) => true,
    }
}

// Repeat only a query that got no usable response. The resolver's own attempts
// also repeat one that a name server answered with an error code.
async fn lookup(
    resolver: &TokioResolver,
    attempts: usize,
    name: &str,
    kind: RecordType,
) -> Result<Lookup, NetError> {
    for _ in 0..attempts {
        match resolver.lookup(name, kind).await {
            Err(
                NetError::Timeout
                | NetError::Io(_)
                | NetError::Proto(_)
                | NetError::ConnectionClosed,
            ) => {}
            answer => return answer,
        }
    }
    resolver.lookup(name, kind).await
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

/// Sends in the background, so that a slow email never holds up the change. Like
/// the notices about new devices, at most ten a day for each account.
pub(in crate::identity) fn password_changed(auth: Arc<Identity>, user: &str, to: String) {
    if hit("password-changed", user, 10, DAY).is_some() {
        return;
    }
    tokio::spawn(async move {
        if !send(&auth,&to,"Your Kamille password was changed",
            "The password of your Kamille account was changed. If you didn't do this, reset your password immediately from the sign-in page.",
            Some(("Sign in",&auth.origin))).await {
            tracing::warn!("Password change notice failed")
        }
    });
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

fn sync_key(provider: &str, account: &str) -> String {
    format!("{provider}\0{account}")
}

/// One email until the sync works again, or a day has passed, also when the person
/// starts each sync. `account` is the id of the connection or of its owner. A
/// connection that keeps changing sends at most five a day. The notification in
/// Kamille still shows every failure.
pub(crate) async fn sync_failed_email(provider: &str, account: &str, recipient: &str) {
    let key = sync_key(provider, account);
    if hit("sync-failed", &key, 1, DAY).is_some() || hit("sync-failures", &key, 5, DAY).is_some() {
        return;
    }
    let sent = notification_email(
        recipient,
        &format!("{provider} sync failed"),
        &format!("Kamille could not sync {provider}. Check the connection and try again."),
        "View connections",
        &format!("{}/dashboard/integrations", crate::origin::public()),
    )
    .await;
    if sent == Delivery::NotSent {
        refund("sync-failed", &key);
        refund("sync-failures", &key);
    }
}

/// The next failure of this connection is news again.
pub(crate) fn sync_worked(provider: &str, account: &str) {
    refund("sync-failed", &sync_key(provider, account));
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
    #[cfg(test)]
    super::integration::record(&to, subject, &text);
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
    let permitted = permitted(&mode, &to, domain, &config("EMAIL_ALLOWLIST"));
    if let Some(result) = withheld(permitted, mail_enabled(), skipped) {
        return result;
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
    fn only_a_checked_process_sends() {
        use Delivery::{NotSent, Sent};
        assert_eq!(withheld(true, true, Sent), None);
        // A skipped message keeps the result that its caller chose.
        for checked in [false, true] {
            assert_eq!(withheld(false, checked, Sent), Some(Sent));
            assert_eq!(withheld(false, checked, NotSent), Some(NotSent));
        }
        // Without the check, nobody may be told that a message is on its way.
        assert_eq!(withheld(true, false, Sent), Some(NotSent));
        // This process never made the check, so even live mail stays here.
        let live = permitted("live", "a@notexample.com", "notexample.com", "");
        assert_eq!(withheld(live, mail_enabled(), Sent), Some(NotSent));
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

    // Answers of a stand-in DNS server, written by hand so that they do not
    // depend on the library under test.
    #[derive(Clone, Copy)]
    enum Reply {
        Code(u8),
        Mx(&'static [&'static str]),
        AliasMx(&'static str),
        Address,
        Truncated,
        Counts,
        Silent,
    }
    use Reply::*;
    const NODATA: Reply = Code(0);
    const SERVFAIL: Reply = Code(2);
    const NXDOMAIN: Reply = Code(3);
    const REFUSED: Reply = Code(5);

    fn wire_name(name: &str) -> Vec<u8> {
        let mut wire = Vec::new();
        for label in name.split('.').filter(|label| !label.is_empty()) {
            wire.push(label.len() as u8);
            wire.extend(label.as_bytes());
        }
        wire.push(0);
        wire
    }

    fn record(name: &[u8], kind: u16, data: &[u8]) -> Vec<u8> {
        let mut wire = name.to_vec();
        wire.extend(kind.to_be_bytes());
        wire.extend([0, 1, 0, 0, 0, 60]);
        wire.extend((data.len() as u16).to_be_bytes());
        wire.extend(data);
        wire
    }

    fn respond(query: &[u8], reply: Reply) -> Vec<u8> {
        let end = 12 + query[12..].iter().position(|b| *b == 0).unwrap() + 5;
        let mx = |host: &&str| [vec![0, 10], wire_name(host)].concat();
        let (mut flags, mut code) = (0x80, 0);
        let records = match reply {
            Code(value) => {
                code = value;
                vec![]
            }
            Mx(hosts) => hosts
                .iter()
                .map(|h| record(&[0xc0, 12], 15, &mx(h)))
                .collect(),
            AliasMx(host) => {
                let alias = wire_name("alias.site.test");
                vec![
                    record(&[0xc0, 12], 5, &alias),
                    record(&alias, 15, &mx(&host)),
                ]
            }
            Address => vec![record(&[0xc0, 12], 1, &[192, 0, 2, 1])],
            Truncated => {
                flags |= 2;
                vec![]
            }
            Counts | Silent => vec![],
        };
        let count = if matches!(reply, Counts) {
            u16::MAX
        } else {
            records.len() as u16
        };
        let mut wire = query[..2].to_vec();
        wire.extend([flags | 1, 0x80 | code, 0, 1]);
        wire.extend(count.to_be_bytes());
        wire.extend([0; 4]);
        wire.extend(&query[12..end]);
        wire.extend(records.concat());
        wire
    }

    type Queries = std::sync::Arc<std::sync::Mutex<Vec<(&'static str, u16)>>>;

    fn note(seen: &Queries, transport: &'static str, query: &[u8]) -> u16 {
        let word = |at: usize| u16::from_be_bytes([query[at], query[at + 1]]);
        let kind = word(12 + query[12..].iter().position(|b| *b == 0).unwrap() + 1);
        assert_eq!(
            word(10),
            0,
            "a query without EDNS has no additional records"
        );
        seen.lock().unwrap().push((transport, kind));
        kind
    }

    // Replies for MX, A and AAAA over UDP, then for any query over TCP.
    async fn stand_in([mx, a, aaaa, tcp]: [Reply; 4]) -> (u16, Queries) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = udp.local_addr().unwrap();
        let listener = tokio::net::TcpListener::bind(address).await.unwrap();
        let seen = Queries::default();
        let log = seen.clone();
        tokio::spawn(async move {
            let mut query = [0; 512];
            while let Ok((len, from)) = udp.recv_from(&mut query).await {
                let reply = match note(&log, "udp", &query[..len]) {
                    15 => mx,
                    1 => a,
                    _ => aaaa,
                };
                if !matches!(reply, Silent) {
                    udp.send_to(&respond(&query[..len], reply), from)
                        .await
                        .unwrap();
                }
            }
        });
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut query = vec![0; stream.read_u16().await.unwrap().into()];
                stream.read_exact(&mut query).await.unwrap();
                note(&log, "tcp", &query);
                let wire = respond(&query, tcp);
                stream.write_u16(wire.len() as u16).await.unwrap();
                stream.write_all(&wire).await.unwrap();
            }
        });
        (address.port(), seen)
    }

    async fn check(ports: &[u16]) -> bool {
        use hickory_resolver::config::NameServerConfig;
        let servers = ports.iter().map(|port| {
            let mut server = NameServerConfig::udp_and_tcp([127, 0, 0, 1].into());
            for connection in &mut server.connections {
                connection.port = *port;
            }
            server
        });
        let config = ResolverConfig::from_name_servers(servers.collect());
        let mut options = ResolverOpts::default();
        options.timeout = Duration::from_millis(200);
        accepts_mail(config, options, "site.test").await
    }

    #[tokio::test]
    async fn mail_domains_follow_the_answers_of_the_name_server() {
        const REAL: Reply = Mx(&["mail.site.test"]);
        const NULL: Reply = Mx(&["."]);
        // The transport and record type of each expected query. MX is 15, A 1, AAAA 28.
        const MX: &[(&str, u16)] = &[("udp", 15)];
        const ALL: &[(&str, u16)] = &[("udp", 1), ("udp", 15), ("udp", 28)];
        const TCP: &[(&str, u16)] = &[("tcp", 15), ("udp", 15)];
        const REPEATED: &[(&str, u16)] = &[("udp", 15); 3];
        for (label, replies, accepted, queries) in [
            ("mail host", [REAL, NXDOMAIN, NXDOMAIN, Silent], true, MX),
            ("null MX", [NULL, Address, NODATA, Silent], false, MX),
            (
                "null and real MX",
                [Mx(&[".", "mail.site.test"]), NODATA, NODATA, Silent],
                true,
                MX,
            ),
            (
                "alias of a mail host",
                [AliasMx("mail.site.test"), NODATA, NODATA, Silent],
                true,
                MX,
            ),
            (
                "alias of a null MX",
                [AliasMx("."), NODATA, NODATA, Silent],
                false,
                MX,
            ),
            ("address only", [NODATA, Address, NODATA, Silent], true, ALL),
            ("no records", [NODATA, NODATA, NODATA, Silent], true, ALL),
            (
                "missing domain",
                [NXDOMAIN, NXDOMAIN, NXDOMAIN, Silent],
                false,
                ALL,
            ),
            (
                "missing for one type",
                [NXDOMAIN, NXDOMAIN, NODATA, Silent],
                true,
                ALL,
            ),
            (
                "server failure",
                [SERVFAIL, SERVFAIL, SERVFAIL, Silent],
                true,
                ALL,
            ),
            (
                "failure, then missing",
                [SERVFAIL, NXDOMAIN, NXDOMAIN, Silent],
                false,
                ALL,
            ),
            (
                "refused, then missing",
                [REFUSED, NXDOMAIN, NXDOMAIN, Silent],
                false,
                ALL,
            ),
            (
                "null MX over TCP",
                [Truncated, NODATA, NODATA, NULL],
                false,
                TCP,
            ),
            (
                "mail host over TCP",
                [Truncated, NODATA, NODATA, REAL],
                true,
                TCP,
            ),
            (
                "false record counts",
                [Counts, NXDOMAIN, NXDOMAIN, Silent],
                true,
                REPEATED,
            ),
            (
                "no response",
                [Silent, NXDOMAIN, NXDOMAIN, Silent],
                true,
                REPEATED,
            ),
        ] {
            let (port, seen) = stand_in(replies).await;
            assert_eq!(check(&[port]).await, accepted, "{label}");
            let mut seen = seen.lock().unwrap().clone();
            seen.sort();
            assert_eq!(seen, queries, "{label}");
        }
    }

    #[tokio::test]
    async fn a_failing_sync_sends_one_email_until_it_works_again() {
        let to = "auth-email-parity+sync@example.com";
        let sent = || super::super::integration::subjects(to);
        for (provider, account) in [
            ("Hevy", "one"),
            ("Hevy", "one"),
            ("Strava", "one"),
            ("Hevy", "two"),
            ("Hevy", "one"),
            ("Strava", "one"),
        ] {
            sync_failed_email(provider, account, to).await;
        }
        let first = ["Hevy sync failed", "Strava sync failed", "Hevy sync failed"];
        assert_eq!(sent(), first);
        // Only the connection that worked again sends another one.
        sync_worked("Hevy", "one");
        for (provider, account) in [("Strava", "one"), ("Hevy", "two"), ("Hevy", "one")] {
            sync_failed_email(provider, account, to).await;
        }
        assert_eq!(sent().len(), 4);
        // A connection that works and fails in turns stops at five.
        for _ in 0..9 {
            sync_worked("Hevy", "one");
            sync_failed_email("Hevy", "one", to).await;
        }
        assert_eq!(sent().len(), 3 + 4);
    }

    #[tokio::test]
    async fn password_notices_stop_at_ten_a_day_for_each_account() {
        let pool = sqlx::PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        let auth = Arc::new(
            Identity::new(
                pool,
                b"synthetic-password-notice-test-secret",
                crate::identity::CookieName::LocalHttp,
            )
            .unwrap(),
        );
        let to = "auth-email-parity+password-notice@example.com";
        for (user, sent) in [("one", 10), ("two", 20)] {
            for _ in 0..12 {
                password_changed(auth.clone(), user, to.into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(super::super::integration::subjects(to).len(), sent);
        }
    }

    #[tokio::test]
    async fn one_name_server_cannot_reject_what_another_accepts() {
        for one in [NXDOMAIN, SERVFAIL, REFUSED, NODATA, Silent] {
            let (one, _) = stand_in([one, one, one, Silent]).await;
            let (two, _) = stand_in([Mx(&["mail.site.test"]), NODATA, NODATA, Silent]).await;
            assert!(check(&[one, two]).await);
            assert!(check(&[two, one]).await);
        }
    }
}
