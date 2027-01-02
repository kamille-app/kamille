//! Check the real startup boundary with a clean environment and no database.
//! Invalid origins must fail before opening a connection or echoing a URL.
use std::{
    io::ErrorKind,
    net::TcpListener,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const MAIL_OFF: &str = "outgoing mail: off";

fn start(settings: &[(&str, &str)]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_kamille-api"))
        .env_clear()
        .envs(settings.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Wait for something. The limit only ends a test that would hang. It says nothing about how
/// long a start may take: macOS alone needs seconds before it runs a program that is new.
fn wait_for(server: &mut Child, mut done: impl FnMut(&mut Child) -> bool) {
    let limit = Instant::now() + Duration::from_secs(120);
    while !done(server) {
        if Instant::now() > limit {
            server.kill().unwrap();
            panic!("still waiting after two minutes");
        }
        sleep(Duration::from_millis(10));
    }
}

/// The log and the error of a server that stops for lack of a database.
fn run(settings: &[(&str, &str)]) -> [String; 2] {
    let mut server = start(settings);
    wait_for(&mut server, |server| server.try_wait().unwrap().is_some());
    let output = server.wait_with_output().unwrap();
    assert!(!output.status.success());
    [output.stdout, output.stderr].map(|text| String::from_utf8(text).unwrap())
}

fn startup(settings: &[(&str, &str)]) -> String {
    let [log, error] = run(settings);
    assert!(log.lines().all(|line| line.ends_with(MAIL_OFF)));
    error
}

#[test]
fn public_origin_is_validated_before_database_startup() {
    const KEY: &str = "KAMILLE_PUBLIC_ORIGIN";
    const LOCAL: &str = "http://localhost:8080";
    for config in [vec![], vec![(KEY, "https://home.example:8443")]] {
        assert!(startup(&config).contains("missing DATABASE_URL"));
    }
    assert!(
        startup(&[("KAMILLE_LOCAL_HTTP", "0"), (KEY, "https://home.example")])
            .contains("missing DATABASE_URL")
    );
    assert!(
        startup(&[("KAMILLE_LOCAL_HTTP", "0"), (KEY, LOCAL)])
            .contains("invalid KAMILLE_PUBLIC_ORIGIN")
    );
    assert!(startup(&[("KAMILLE_LOCAL_HTTP", "false")]).contains("local HTTP requires"));
    for url in [
        "",
        LOCAL,
        "https://user:do-not-print@host.test",
        "https://host.test/path",
    ] {
        let error = startup(&[(KEY, url)]);
        assert!(error.contains("invalid KAMILLE_PUBLIC_ORIGIN"));
        assert!(!error.contains("do-not-print"));
    }

    let mut config = vec![("KAMILLE_LOCAL_HTTP", "1"), ("KAMILLE_API_BIND", "0.0.0.0")];
    assert!(startup(&config).contains("local HTTP requires"));
    config.push((KEY, LOCAL));
    assert!(startup(&config).contains("missing DATABASE_URL"));
    for key in [
        "KAMILLE_EDGE_SECRET",
        "KAMILLE_API_TRUSTED_PROXIES",
        "KAMILLE_API_CLOUDFLARE_PROXIES",
        "RAILWAY_ENVIRONMENT_ID",
    ] {
        config.push((key, "do-not-print"));
        let error = startup(&config);
        assert!(error.contains("local HTTP requires"));
        assert!(!error.contains("do-not-print"));
        config.pop();
    }
}

#[test]
fn only_the_public_mode_is_accepted() {
    const KEY: &str = "KAMILLE_API_MODE";
    let origin = ("KAMILLE_PUBLIC_ORIGIN", "https://home.example");
    for config in [vec![origin], vec![origin, (KEY, "public")]] {
        assert!(startup(&config).contains("missing DATABASE_URL"));
    }
    for mode in ["private", "", "Public", "do-not-print"] {
        let error = startup(&[origin, (KEY, mode)]);
        assert!(error.contains("KAMILLE_API_MODE must be unset or public"));
        assert!(!error.contains("do-not-print"));
    }
}

/// Everything that a server that saves needs. The databases and Redis are at `127.0.0.1:1`,
/// which the test replaces.
const COMPLETE: [(&str, &str); 14] = [
    ("KAMILLE_PUBLIC_ORIGIN", "https://home.example"),
    (
        "DATABASE_URL",
        "postgresql://do-not-print@127.0.0.1:1/kamille",
    ),
    (
        "KAMILLE_API_WRITE_DATABASE_URL",
        "postgresql://do-not-print@127.0.0.1:1/kamille",
    ),
    (
        "KAMILLE_JOBS_DATABASE_URL",
        "postgresql://do-not-print@127.0.0.1:1/kamille",
    ),
    (
        "KAMILLE_PUSH_DATABASE_URL",
        "postgresql://do-not-print@127.0.0.1:1/kamille",
    ),
    ("REDIS_URL", "redis://do-not-print@127.0.0.1:1"),
    (
        "INTEGRATIONS_KMS_KEY",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
    ),
    ("EMAIL_DELIVERY", "off"),
    ("S3_ENDPOINT", "https://storage.example.test"),
    ("S3_REGION", "auto"),
    ("S3_BUCKET", "images"),
    ("S3_ACCESS_KEY_ID", "synthetic"),
    ("S3_SECRET_ACCESS_KEY", "do-not-print"),
    ("KAMILLE_RUST_PUSH", "0"),
];

/// The decision itself has its tests in `src/start.rs`. These show that the program makes it
/// before it opens a connection.
#[test]
fn a_wrong_start_ends_before_the_first_connection() {
    // In the place of every database and of Redis. It answers nothing, and the system keeps
    // each connection until somebody asks for it.
    let services = TcpListener::bind("127.0.0.1:0").unwrap();
    services.set_nonblocking(true).unwrap();
    let address = services.local_addr().unwrap().to_string();
    let connected = || match services.accept() {
        Ok(_) => true,
        Err(e) if e.kind() == ErrorKind::WouldBlock => false,
        Err(e) => panic!("{e}"),
    };
    let complete = COMPLETE.map(|(name, value)| (name, value.replace("127.0.0.1:1", &address)));
    let complete = complete.each_ref().map(|(name, value)| (*name, &**value));
    // With nothing wrong it does connect, so a connection would be noticed.
    let mut server = start(&complete);
    wait_for(&mut server, |_| connected());
    server.kill().unwrap();
    server.wait().unwrap();
    while connected() {}

    for (name, value, says) in [
        (
            "KAMILLE_API_WRITE_DATABASE_URL",
            "",
            "Set KAMILLE_API_WRITER_PAUSED=1",
        ),
        (
            "KAMILLE_API_WRITER_PAUSED",
            "do-not-print",
            "must be 0 or 1",
        ),
        (
            "KAMILLE_RUST_PUSH",
            "do-not-print",
            "set KAMILLE_RUST_PUSH to 0 or 1",
        ),
        ("KAMILLE_RUST_PUSH", "1", "invalid push credentials"),
        (
            "KAMILLE_RUST_PICTURES",
            "do-not-print",
            "set KAMILLE_RUST_PICTURES to 0 or 1",
        ),
        ("REDIS_URL", "do-not-print", "invalid REDIS_URL"),
        (
            "INTEGRATIONS_KMS_KEY",
            "do-not-print",
            "missing integration encryption key",
        ),
        ("S3_BUCKET", "", "missing worker storage configuration"),
    ] {
        let mut settings = complete.to_vec();
        settings.retain(|(other, _)| *other != name);
        settings.push((name, value));
        let error = startup(&settings);
        assert!(error.contains(says), "{name}: {error}");
        assert!(!error.contains("do-not-print"));
        assert!(!connected(), "{name}: it opened a connection first");
    }
}

#[test]
fn settings_without_effect_are_named_once_and_not_shown() {
    let old = [
        ("KAMILLE_STANDALONE", "do-not-print"),
        ("KAMILLE_RUST_JOBS", "0"),
        ("KAMILLE_RUST_GITHUB_SYNC", ""),
    ];
    let origin = ("KAMILLE_PUBLIC_ORIGIN", "https://home.example");
    let [log, error] = run(&[&old[..], &[origin]].concat());
    assert!(error.contains("missing DATABASE_URL"));
    assert!(!log.contains("do-not-print"));
    let lines: Vec<_> = log
        .lines()
        .filter(|l| l.contains("no longer have any effect"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("Going back to an older version needs all eight"));
    for (name, _) in old {
        assert_eq!(log.matches(name).count(), 1, "{name}");
    }
    assert!(!log.contains("KAMILLE_RUST_TODOIST"));
    // Most servers set none of them.
    let [log, _] = run(&[origin]);
    assert!(!log.contains("no longer"));
}

#[test]
fn public_api_release_requires_an_origin() {
    let error = startup(&[]);
    if cfg!(debug_assertions) {
        assert!(error.contains("missing DATABASE_URL"));
    } else {
        assert!(error.contains("missing KAMILLE_PUBLIC_ORIGIN"));
    }
}

#[test]
fn outbound_mail_requires_own_origin_and_sender() {
    let cloudflare = [
        ("CLOUDFLARE_ACCOUNT_ID", "fake"),
        ("CLOUDFLARE_EMAIL_API_TOKEN", "fake"),
        ("EMAIL_ALLOWLIST", "dev@example.test"),
    ];
    let mut settings = cloudflare.to_vec();
    settings.push(("KAMILLE_PUBLIC_ORIGIN", "https://home.example"));
    for mode in ["off", ""] {
        settings.push(("EMAIL_DELIVERY", mode));
        let [log, error] = run(&settings);
        assert!(error.contains("missing DATABASE_URL"));
        assert!(log.contains(MAIL_OFF));
        settings.pop();
    }
    for mode in ["live", "allowlist"] {
        let mut settings = cloudflare.to_vec();
        settings.push(("EMAIL_DELIVERY", mode));
        assert!(startup(&settings).contains("missing KAMILLE_PUBLIC_ORIGIN"));
        settings.push(("KAMILLE_PUBLIC_ORIGIN", "https://home.example"));
        assert!(startup(&settings).contains("EMAIL_FROM"));
        settings.push(("EMAIL_FROM", "do-not-print"));
        let error = startup(&settings);
        assert!(error.contains("EMAIL_FROM"));
        assert!(!error.contains("do-not-print"));
        settings.pop();
        settings.push(("EMAIL_FROM", "Home <admin@example.test>"));
        // Without this line the server would run but send no mail at all.
        let [log, error] = run(&settings);
        assert!(error.contains("missing DATABASE_URL"));
        assert!(log.contains("outgoing mail: on"));
    }
}
