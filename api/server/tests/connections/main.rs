//! Connecting, syncing and disconnecting every service except Google Calendar, with the
//! program, the workers and the database logins of a complete installation. One
//! local server answers for the services. Every other request ends at a proxy that
//! counts it. `api/parity/ci.sh` prepares the empty database. The pictures of the phone app
//! are in `uploads.rs`, the search for films in `films.rs` and the list of exercises in
//! `exercises.rs`, because they need the same program.
#![cfg(feature = "queue-rehearsal")]
mod books;
mod callbacks;
mod exercises;
mod films;
mod notes;
mod site;
mod uploads;
use serde_json::{Value, json};
use site::{SERVICES, Site, difference};
use std::time::{Duration, Instant};

/// What the privacy page and docs/integrations.md promise for each service: the
/// rows that go or change, and what the service itself is asked for.
fn promised(who: &str, service: &str) -> (Vec<&'static str>, Vec<String>) {
    let (rows, asked): (&[&str], &[&str]) = match service {
        "github" => (
            &[
                "- feed_update_comment_likes",
                "- feed_update_comments",
                "- feed_update_likes",
                "- github_activity",
                "- github_pull_requests",
                "- github_repositories",
                "- integration_credentials",
                "- integration_sync_state",
                // The choice stays, the name does not.
                r#"~ integration_accounts {"external_account_id":null,"settings":{"shareTotals":false},"status":"revoked"}"#,
            ],
            &["DELETE api.github.com/applications/synthetic-id/grant access by the app"],
        ),
        // The copied books stay.
        "hardcover" => (
            &[
                "- integration_credentials",
                "- integration_sync_state",
                r#"~ integration_accounts {"status":"revoked"}"#,
            ],
            &["POST api.hardcover.app/oauth2/revoke access by the app"],
        ),
        // So do copied workouts and measurements, but nothing more is sent.
        "hevy" => (
            &[
                "- integration_credentials",
                "- integration_sync_state",
                r#"~ hevy_workout_exports {"permanent":true,"status":"cancelled"}"#,
                r#"~ integration_accounts {"status":"revoked"}"#,
            ],
            &[],
        ),
        "spotify" => (
            &[
                "- feed_update_comment_likes",
                "- feed_update_comments",
                "- feed_update_likes",
                "- integration_accounts",
                "- integration_credentials",
                "- integration_sync_runs",
                "- integration_sync_state",
                "- spotify_feed_settings",
                "- spotify_items",
                "- spotify_liked_songs_feed",
                "- spotify_list_entries",
                "- spotify_play_sources",
                "- spotify_playlist_additions",
                "- spotify_playlist_owners",
                "- spotify_playlist_reads",
                "- spotify_playlist_snapshots",
                "- spotify_playlist_tracks",
                "- spotify_playlist_updates",
                "- spotify_plays",
            ],
            &[],
        ),
        "strava" => (
            &[
                "+ storage_erasures x2",
                "- activities x2",
                "- activity_comments",
                "- activity_likes",
                "- activity_sets",
                "- integration_credentials",
                "- integration_sync_state",
                "- notifications",
                "- strava_activities x2",
                "- strava_activity_comments x2",
                "- strava_activity_kudos x2",
                "- strava_activity_photos",
                r#"~ integration_accounts {"external_account_id":null,"status":"revoked"}"#,
                r#"~ storage_files {"deleted_at":"now","deleted_reason":"strava_erased"} x2"#,
            ],
            &[
                "POST www.strava.com/oauth/token refresh by the app",
                "POST www.strava.com/oauth/deauthorize access",
            ],
        ),
        // The copied tasks and comments stay. The phone app reads the comments again.
        "todoist" => (
            &[
                "+ task_sync_log",
                "- integration_credentials",
                "- integration_sync_state",
                r#"~ integration_accounts {"status":"revoked"}"#,
            ],
            &["POST api.todoist.com/api/v1/revoke access by the app"],
        ),
        "whoop" => (
            &[
                "- fitness_progress_entries",
                "- fitness_progress_measurements",
                "- integration_credentials",
                "- integration_sync_state",
                "- whoop_cycles",
                r#"~ integration_accounts {"external_account_id":null,"status":"revoked"}"#,
            ],
            &[
                "POST api.prod.whoop.com/oauth/oauth2/token refresh by the app",
                "DELETE api.prod.whoop.com/developer/v2/user/access access",
            ],
        ),
        // No account leads to the samples any more. The daily job erases them.
        "apple-health" => (&[r#"~ apple_health_connections {"user_id":null}"#], &[]),
        _ => unreachable!(),
    };
    // Strava and Whoop take the token of a person, which has run out for `app`.
    let asked = asked
        .iter()
        .filter(|line| who == "app" || !line.contains(" refresh "))
        .map(|line| {
            let renewed = who == "app" && line.ends_with(" access");
            let line = if renewed {
                line.replace(" access", " renewed")
            } else {
                (*line).into()
            };
            for kind in [" access", " renewed", " refresh"] {
                if let Some((route, by)) = line.rsplit_once(kind) {
                    return format!("{route} {who}-{service}-{}{by}", kind.trim());
                }
            }
            unreachable!()
        })
        .collect();
    (rows.to_vec(), asked)
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_sync_is_one_job() {
    let site = Site::start().await;
    site.hold_syncs().await;
    assert_eq!(site.jobs().await, []);
    // GitHub sends a person here after they chose repositories for its app.
    let setup = "GET /api/integrations/github/setup?installation_id=1&setup_action=install";
    for who in ["new", "web"] {
        assert_eq!(site.jobs().await, [], "{who} has no connection");
        let (status, headers, _) = site.ask(who, setup).await;
        assert_eq!(status, 302);
        assert_eq!(headers["location"], "/dashboard/productivity?tab=github");
    }
    let asked = site.jobs().await;
    let [(who, service, reason, _)] = asked.as_slice() else {
        panic!("{asked:?}")
    };
    assert_eq!([who, service, reason], ["web", "github", "setup"]);
    site.ask("web", setup).await;
    assert_eq!(site.jobs().await, asked, "the same once more");
    assert_eq!(site.ask("nobody", setup).await.0, 401);
    sqlx::query("DELETE FROM public.kamille_api_sync_jobs")
        .execute(&site.owner)
        .await
        .unwrap();
    for service in SERVICES {
        let route = format!("POST /api/integrations/{service}/sync");
        assert_eq!(site.ask("nobody", &route).await.0, 401, "{service}");
        let before = site.jobs().await;
        let (status, _, body) = site.ask("web", &route).await;
        assert_eq!((status, body), (202, json!({"runId":null})), "{service}");
        let queued = site.jobs().await;
        assert_eq!(queued.len(), before.len() + 1, "{service}");
        let job = queued.iter().find(|job| !before.contains(job)).unwrap();
        assert_eq!(
            (job.0.as_str(), job.1.as_str(), job.2.as_str()),
            ("web", service, "manual")
        );
        // Pressed again, it is still that one.
        let (status, headers, _) = site.ask("web", &route).await;
        assert_eq!(status, 429, "{service}");
        let wait: u32 = headers["retry-after"].to_str().unwrap().parse().unwrap();
        assert!((1..=60).contains(&wait), "{service} {wait}");
        assert_eq!(site.jobs().await, queued, "{service}");
    }
    let web = site.jobs().await;
    // The app waits for a while for the result, which comes too late here.
    let routes = SERVICES.map(|service| format!("POST /api/v1/connections/{service}/sync"));
    let waiting = routes
        .each_ref()
        .map(|r| tokio::spawn(site.request("app", r).send()));
    for (service, reply) in SERVICES.into_iter().zip(waiting) {
        let reply = reply.await.unwrap().unwrap();
        assert_eq!(reply.status(), 200, "{service}");
        let body: Value = reply.json().await.unwrap();
        assert_eq!(body["connection"]["service"], service);
        assert_eq!(body["connection"]["isSyncing"], true, "{service}");
    }
    let all = site.jobs().await;
    let (app, rest): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|job| job.0 == "app");
    assert_eq!(rest, web);
    let services: Vec<_> = app
        .iter()
        .map(|job| (job.1.as_str(), job.2.as_str()))
        .collect();
    assert_eq!(services, SERVICES.map(|service| (service, "manual")));
    for route in &routes {
        assert_eq!(site.ask("app", route).await.0, 429, "{route}");
    }
    assert_eq!(site.jobs().await, all);
    assert_eq!(site.outside.take(), [""; 0]);
    assert_eq!(*site.lost.lock().unwrap(), 0);
}

/// Something in the app was asked for and goes on, and only the answer cannot be read. A
/// repeat would ask for it twice, so the app is not told to send it again.
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_busy_database_after_a_sync_or_refresh_asks_for_no_other() {
    let site = Site::start().await;
    site.hold_syncs().await;
    site.hold_refreshes().await;
    let workout: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM public.activities WHERE user_id='app' AND provider_slug='strava' AND deleted_at IS NULL",
    )
    .fetch_one(&site.owner)
    .await
    .unwrap();
    let asked = [
        "POST /api/v1/fitness/connections/strava/sync".to_owned(),
        format!("POST /api/v1/fitness/workouts/{workout}/refresh"),
    ]
    .map(|route| tokio::spawn(site.request("app", &route).send()));
    let until = Instant::now() + Duration::from_secs(5);
    let accepted = "SELECT (SELECT count(*) FROM public.kamille_api_sync_jobs)
                          +(SELECT count(*) FROM public.kamille_api_fitness_effects WHERE action='strava')";
    while sqlx::query_scalar::<_, i64>(accepted)
        .fetch_one(&site.owner)
        .await
        .unwrap()
        < 2
    {
        assert!(Instant::now() < until, "not both are accepted");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut held = site.owner.begin().await.unwrap();
    sqlx::query(
        "LOCK TABLE public.integration_accounts, public.activities IN ACCESS EXCLUSIVE MODE",
    )
    .execute(&mut *held)
    .await
    .unwrap();
    for reply in asked {
        let reply = reply.await.unwrap().unwrap();
        let path = reply.url().path().to_owned();
        assert_eq!(reply.status(), 503, "{path}");
        assert!(!reply.headers().contains_key("retry-after"), "{path}");
    }
    held.rollback().await.unwrap();
}

/// The database as a sync leaves it that Spotify told to wait, and until when.
async fn told_to_wait(site: &Site, who: &str, minutes: i32) -> String {
    sqlx::query_scalar(
        "WITH t AS (SELECT floor(extract(epoch FROM now()+$2*interval '1 minute')*1000)::bigint ms)
         UPDATE public.integration_sync_state s SET last_status='error',last_error='Spotify HTTP 429. Please try later.',
           cursor=jsonb_build_object('retryAt',t.ms) FROM t,public.integration_accounts a
         WHERE a.id=s.account_id AND a.user_id=$1 AND a.provider_slug='spotify'
         RETURNING to_char(to_timestamp(t.ms/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
    )
    .bind(who)
    .bind(minutes)
    .fetch_one(&site.owner)
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_sync_says_when_spotify_wants_a_wait() {
    let site = Site::start().await;
    site.hold_syncs().await;
    let web = "POST /api/integrations/spotify/sync";
    let app = "POST /api/v1/connections/spotify/sync";
    let wait = |headers: &reqwest::header::HeaderMap| -> u32 {
        headers["retry-after"].to_str().unwrap().parse().unwrap()
    };
    let sentence = |words| format!("Spotify asked Kamille to wait. Try again in {words}.");

    told_to_wait(&site, "web", 42).await;
    let (status, headers, body) = site.ask("web", web).await;
    let seconds = wait(&headers);
    assert!((2400..=2520).contains(&seconds), "{seconds}");
    let expected = json!({"retryAfter":seconds,"error":sentence("42 minutes")});
    assert_eq!((status, body), (429, expected));
    assert_eq!(site.jobs().await, [], "nothing would start");
    // The wait of one person is not that of another, and it ends.
    told_to_wait(&site, "web", -1).await;
    assert_eq!(site.ask("web", web).await.0, 202);
    let queued = site.jobs().await;
    assert_eq!(queued.len(), 1);

    // Spotify refuses the very sync that the app asked for. The worker does not get it, so
    // this does what it would.
    let reply = tokio::spawn(site.request("app", app).send());
    let until = Instant::now() + Duration::from_secs(5);
    while site.jobs().await.len() == 1 {
        assert!(Instant::now() < until, "the app queues no sync");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let until = told_to_wait(&site, "app", 150).await;
    sqlx::query("WITH j AS (DELETE FROM public.kamille_api_sync_jobs j USING public.integration_accounts a
          WHERE a.id=j.account_id AND a.user_id='app' RETURNING j.account_id,clock_timestamp() AT TIME ZONE 'UTC' at)
        INSERT INTO public.integration_sync_runs(account_id,status,trigger,error,started_at,finished_at,created_at,updated_at)
          SELECT account_id,'error','manual','Spotify HTTP 429. Please try later.',at,at,at,at FROM j")
        .execute(&site.owner)
        .await
        .unwrap();
    let reply = reply.await.unwrap().unwrap();
    assert_eq!(reply.status(), 429);
    let seconds = wait(reply.headers());
    assert!((8880..=9000).contains(&seconds), "{seconds}");
    let expected =
        json!({"error":{"code":"rate_limited","message":sentence("3 hours"),"canSyncAt":until}});
    assert_eq!(reply.json::<Value>().await.unwrap(), expected);
    // From now on it is refused at once, on the screen for music too.
    for route in [app, "POST /api/v1/music/sync"] {
        let (status, headers, body) = site.ask("app", route).await;
        assert_eq!((status, &body), (429, &expected), "{route}");
        assert!(wait(&headers) <= seconds, "{route}");
    }
    assert_eq!(site.jobs().await, queued);
    let (_, _, body) = site.ask("app", "GET /api/v1/music/connection").await;
    assert_eq!(body["canSyncAt"], until);
    assert_eq!(site.outside.take(), [""; 0]);
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn workouts_go_to_hevy_as_soon_as_the_person_wants_it() {
    let site = Site::start().await;
    let before = site.queued("hevy-export").await;
    let switch = async |enabled: bool| {
        let request = site.request("web", "PATCH /api/integrations/hevy/settings");
        let sent = json!({"sendWorkouts":enabled});
        let reply = request.json(&sent).send().await.unwrap();
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.json::<Value>().await.unwrap(), sent);
        site.queued("hevy-export").await
    };
    assert_eq!(switch(false).await, before);
    // The website does not wait longer than 0.7 seconds for Redis, and the next sync sends
    // the workouts then. So a slow machine may need another try.
    let mut after = before.clone();
    for _ in 0..20 {
        after = switch(true).await;
        if after != before {
            break;
        }
    }
    after.retain(|job| !before.contains(job));
    let about: Vec<_> = after.into_iter().map(|(_, data)| data).collect();
    assert_eq!(about, [json!({"userId":"web"})]);
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn a_disconnect_removes_what_is_promised() {
    let site = Site::start().await;
    let mut before = site.rows().await;
    for (who, letter) in [("web", 'a'), ("app", 'b')] {
        let own = [format!("\"{letter}0000000-"), format!("\"{who}\"")];
        for service in SERVICES.into_iter().chain(["apple-health"]) {
            let route = match (who, service) {
                ("web", "apple-health") => "DELETE /api/integrations/apple-health".into(),
                ("web", "whoop") => "POST /api/integrations/whoop/disconnect".into(),
                ("web", _) => format!("POST /api/integrations/disconnect/{service}"),
                (_, "apple-health") => "DELETE /api/v1/apple-health".into(),
                (_, "hevy" | "strava" | "whoop") => {
                    format!("DELETE /api/v1/fitness/connections/{service}")
                }
                _ => format!("DELETE /api/v1/connections/{service}"),
            };
            let (status, _, body) = site.ask(who, &route).await;
            let answer = match (who, service) {
                ("app", _) => (204, Value::Null),
                (_, "whoop") => (200, json!({"ok":true})),
                (_, "strava") => (
                    200,
                    json!({"disconnected":true,"erased":{"activities":2,"files":2}}),
                ),
                _ => (200, json!({"disconnected":true})),
            };
            assert_eq!((status, body), answer, "{who} {service}");
            let (rows, asked) = promised(who, service);
            // Some services are asked after the answer.
            let until = Instant::now() + Duration::from_secs(30);
            let mut seen = vec![];
            let after = loop {
                let after = site.rows().await;
                seen.append(&mut site.outside.take());
                let changed = difference(&own, &before, &after);
                if changed == rows && seen == asked {
                    break after;
                }
                if Instant::now() > until {
                    assert_eq!(changed, rows, "{who} {service}");
                    assert_eq!(seen, asked, "{who} {service}");
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            };
            before = after;
            if service != "apple-health" {
                let route = match who {
                    "web" => format!("POST /api/integrations/{service}/sync"),
                    _ => format!("POST /api/v1/connections/{service}/sync"),
                };
                let expected = if who == "web" { 400 } else { 409 };
                assert_eq!(site.ask(who, &route).await.0, expected, "{who} {service}");
            }
        }
        let files: Vec<(Vec<String>, String)> = sqlx::query_as("SELECT keys,reason FROM public.storage_erasures e JOIN public.storage_files f ON f.id=e.file_id WHERE f.user_id=$1 ORDER BY 1")
            .bind(who)
            .fetch_all(&site.owner)
            .await
            .unwrap();
        let file = |names: &[&str]| {
            let keys = names.iter().map(|name| format!("{who}/{name}")).collect();
            (keys, "strava_erased".to_owned())
        };
        assert_eq!(
            files,
            [
                file(&["strava-1.jpg", "thumb.webp"]),
                file(&["strava-2.jpg"])
            ]
        );
    }
    // Nothing came later, no request is left and no job failed.
    assert_eq!(site.rows().await, before);
    let left: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM public.kamille_api_provider_jobs)+(SELECT count(*) FROM public.app_problems)")
        .fetch_one(&site.owner)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(site.outside.take(), [""; 0]);
    assert_eq!(*site.lost.lock().unwrap(), 0);
}
