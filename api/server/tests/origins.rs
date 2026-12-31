//! Check the real startup boundary with a clean environment and no database.
//! Invalid origins must fail before opening a connection or echoing a URL.
use std::process::Command;

const MAIL_OFF: &str = "outgoing mail: off";

/// The log and the error of a server that stops for lack of a database.
fn run(settings: &[(&str, &str)]) -> [String; 2] {
    let output = Command::new(env!("CARGO_BIN_EXE_kamille-api"))
        .env_clear()
        .envs(settings.iter().copied())
        .output()
        .unwrap();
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
