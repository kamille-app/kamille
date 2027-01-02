use super::*;

const SERVICES: [&str; 8] = [
    "github",
    "google-calendar",
    "hardcover",
    "hevy",
    "spotify",
    "strava",
    "todoist",
    "whoop",
];

fn minutes(time: u32) -> Option<NaiveDateTime> {
    let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 1)?;
    day.and_hms_opt(12, time, 0)
}

fn connection(state: &str) -> Connection {
    Connection {
        service: "hevy".into(),
        name: "Hevy".into(),
        state: state.into(),
        last_synced_at: minutes(1),
        problem: None,
        running_since: minutes(10),
        last_manual: minutes(20),
    }
}

/// Settings show only the first six fields.
#[test]
fn a_page_about_connections_also_says_when_it_can_sync() {
    let now = minutes(20).unwrap();
    let brief = connection("connected").brief();
    let mut expected = json!({
        "service": "hevy", "name": "Hevy", "state": "connected",
        "lastSyncedAt": "2027-01-01T12:01:00.000Z", "error": null,
        "manageUrl": format!("{}/dashboard/integrations#hevy", app_origin()),
    });
    assert_eq!(brief, expected);
    expected["isSyncing"] = json!(true);
    expected["canSync"] = json!(true);
    expected["canSyncAt"] = json!("2027-01-01T12:21:00.000Z");
    expected["erasedOnDisconnect"] = Value::Null;
    assert_eq!(connection("connected").full(now), expected);
    // A run that began a quarter of an hour ago is not going on any more.
    let later = connection("connected").full(minutes(25).unwrap());
    assert_eq!(
        (&later["isSyncing"], &later["canSyncAt"]),
        (&json!(false), &Value::Null)
    );
}

#[test]
fn a_connection_that_ended_cannot_sync() {
    let now = minutes(20).unwrap();
    let ended = connection("needs_reconnect").full(now);
    assert_eq!(ended["error"], "Hevy needs to be reconnected.");
    assert_eq!(
        (&ended["canSync"], &ended["canSyncAt"]),
        (&json!(false), &Value::Null)
    );
    assert!(ended["lastSyncedAt"].is_string());
    for state in ["not_connected", "unavailable"] {
        let none = connection(state).full(now);
        assert_eq!(
            (&none["isSyncing"], &none["canSync"]),
            (&json!(false), &json!(false))
        );
        assert_eq!(
            (&none["lastSyncedAt"], &none["error"]),
            (&Value::Null, &Value::Null)
        );
    }
}

#[test]
fn available_slugs_follow_github_character_and_length_limits() {
    assert!(valid_slug("a"));
    assert!(valid_slug(&"z".repeat(100)));
    for s in [
        "",
        "-first",
        "end-",
        "has_underscore",
        "not ascii",
        "UPPER",
        &"a".repeat(101),
    ] {
        assert!(!valid_slug(s));
    }
}

#[test]
fn missing_key_unknown_provider_and_partial_configuration_stay_hidden() {
    let all = |_: &str| Some(String::from("example"));
    for slug in SERVICES {
        assert!(!configured_with(slug, false, all));
        assert!(configured_with(slug, true, all));
        assert_eq!(configured_with(slug, true, |_| None), slug == "hevy");
    }
    assert!(!configured_with("other", true, all));
    assert!(!configured_with("spotify", true, |k| (k
        == "SPOTIFY_CLIENT_ID")
        .then(|| "id".into())));
    assert!(!configured_with("github", true, |k| (k
        != "GITHUB_APP_SLUG")
        .then(|| "value".into())));
    assert!(!configured_with("github", true, |_| Some(
        "invalid slug".into()
    )));
    assert!(!configured_with("google-calendar", true, |k| matches!(
        k,
        "GOOGLE_CALENDAR_CLIENT_ID" | "GOOGLE_CLIENT_SECRET"
    )
    .then(|| "value".into())));
    assert!(configured_with("google-calendar", true, |k| matches!(
        k,
        "GOOGLE_CLIENT_ID" | "GOOGLE_CLIENT_SECRET"
    )
    .then(|| "value".into())));
}

#[test]
fn every_service_is_known_by_its_slug() {
    for slug in SERVICES {
        assert_eq!(ConnectedService::from_slug(slug).unwrap().slug(), slug);
    }
    assert_eq!(ConnectedService::from_slug("apple-health"), None);
}

#[test]
fn a_worker_knows_how_long_the_person_still_waits() {
    let now = 1_800_000_000_000;
    for (asked, seconds) in [
        (Some(now), 32),
        (Some(now - 5_000), 27),
        (Some(now - 20_000), 12),
        // From an older version, or on another clock.
        (None, 12),
        (Some(now - 90_000), 12),
        (Some(now + 90_000), 32),
        (Some(i64::MIN), 12),
    ] {
        assert_eq!(waits(asked, now).as_secs(), seconds, "{asked:?}");
    }
}

#[test]
fn a_request_says_when_the_person_began_to_wait() {
    let before = Utc::now().timestamp_millis();
    let sent = packet("me", Uuid::nil(), "strava", "link", json!({"code":"once"}));
    let asked = asked(sent).unwrap();
    assert!((before..=Utc::now().timestamp_millis()).contains(&asked));
}

/// The result, how many looks it took and after how many seconds.
async fn waited(
    look: impl AsyncFn(u32) -> sqlx::Result<&'static str>,
) -> (Result<String, &'static str>, u32, u64) {
    let (begin, looks) = (Instant::now(), std::cell::Cell::new(0));
    let found = answer(|| {
        looks.set(looks.get() + 1);
        let seen = look(looks.get());
        async { Ok(json!({"result":seen.await?})) }
    })
    .await;
    let found = match found {
        Ok(found) => Ok(found["result"].as_str().unwrap().to_owned()),
        Err(Undone::Database(_)) => Err("the error of the database"),
        Err(_) => Err("no answer"),
    };
    (found, looks.get(), begin.elapsed().as_secs())
}

#[tokio::test(start_paused = true)]
async fn a_look_that_fails_does_not_end_the_wait() {
    let away = || Err(sqlx::Error::PoolTimedOut);
    let found = waited(async |n| if n < 6 { Ok("pending") } else { Ok("ok") }).await;
    assert_eq!(found, (Ok("ok".into()), 6, 3));
    let back = waited(async |n| if n < 6 { away() } else { Ok("ok") }).await;
    assert_eq!(back, found);
    // Nobody can look, or only the last look fails.
    let never = waited(async |_| away()).await;
    assert_eq!(never, (Err("the error of the database"), 36, 33));
    let last = waited(async |n| if n < 36 { Ok("pending") } else { away() }).await;
    assert_eq!(last, never);
    // The worker does not answer, whether looks failed before or not.
    for failing in [0, 20] {
        let silent = async |n| if n <= failing { away() } else { Ok("pending") };
        assert_eq!(waited(silent).await, (Err("no answer"), 36, 33));
    }
}
