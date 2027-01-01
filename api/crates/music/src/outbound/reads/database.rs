//! Order, ties, empty values and types, which only a real database shows.
//! `api/parity/ci.sh` runs this with the login of the reader, before the API
//! changes anything. `music_answers.sql` and `music.sql` have the rows.
use super::*;
use chrono::Duration;
use kamille_platform::database::{PREPARE, scalar};
use sqlx::postgres::PgPoolOptions;

const LIBRARY: &str = "music-library";

async fn reader() -> PgPool {
    let password = std::env::var("READER_PARITY_DB_PASSWORD").unwrap();
    let login = format!("kamille_parity_reader:{password}");
    let port = std::env::var("PARITY_DB_PORT").unwrap();
    PgPool::connect(&format!(
        "postgres://{login}@127.0.0.1:{port}/kamille_api_test"
    ))
    .await
    .unwrap()
}
async fn binding(pool: &PgPool, user: &str) -> String {
    scalar("SELECT DISTINCT binding FROM public.kamille_api_music_playlists WHERE user_id=$1")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn plays_have_one_order_and_every_page_continues_it() {
    let pool = reader().await;
    let binding = binding(&pool, LIBRARY).await;
    let since = Utc::now() - Duration::days(30);
    async fn page(
        (pool, binding): (&PgPool, &str),
        before: Option<Position<'_>>,
        limit: u32,
    ) -> Vec<Play> {
        let since = Utc::now() - Duration::days(30);
        plays(pool, LIBRARY, binding, since, before, limit)
            .await
            .unwrap()
    }
    let library = (&pool, binding.as_str());
    let all = page(library, None, 1000).await;
    // 40 days ago is too long, and that play is the only one left out.
    assert_eq!(all.len(), 106);
    let newest = all[0].at;
    let minutes = |play: &Play| (newest - play.at).num_minutes();
    let named: Vec<_> = all[..6].iter().map(|p| (minutes(p), &*p.track)).collect();
    let expected = [(0, "Song1"), (1, "Song2"), (2, "Song3")];
    let tie = [(3, "Song3"), (3, "Song2"), (3, "Song1")];
    assert_eq!(named, [expected, tie].concat());
    assert!(all[6..].iter().all(|p| p.track == "Gone"));
    assert!(all.iter().all(|p| p.until == newest + Duration::days(6)));
    assert!(
        all.windows(2)
            .all(|p| (p[0].at, &p[0].track) > (p[1].at, &p[1].track))
    );

    // Pages of any size neither skip nor repeat a play, also inside the tie.
    for limit in [1, 2, 4, 5, 99, 106, 107] {
        let mut paged: Vec<Play> = vec![];
        loop {
            let last = paged.last().cloned();
            let before = last.as_ref().map(|p| (p.at, Some(p.track.as_str())));
            let next = page(library, before, limit).await;
            assert!(next.len() <= limit as usize);
            if next.is_empty() {
                break;
            }
            paged.extend(next);
        }
        assert_eq!(paged, all, "{limit} at a time");
    }
    // An old cursor has no track, and then the whole moment counts as shown.
    assert_eq!(page(library, Some((all[3].at, None)), 1000).await, all[6..]);
    assert_eq!(page(library, Some((newest, None)), 2).await, all[1..3]);

    // The start is not part of the period.
    let recent = plays(&pool, LIBRARY, &binding, all[3].at, None, 1000).await;
    assert_eq!(recent.unwrap(), all[..3]);
    for (user, binding) in [(LIBRARY, "other"), ("music-none", &*binding)] {
        let none = plays(&pool, user, binding, since, None, 1000).await;
        assert!(none.unwrap().is_empty());
    }
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn playlists_keep_the_order_of_the_library_and_their_empty_values() {
    let pool = reader().await;
    let key = binding(&pool, LIBRARY).await;
    let since = Utc::now() - Duration::days(30);
    let newest = plays(&pool, LIBRARY, &key, since, None, 1).await.unwrap()[0].at;
    let days = |n| (newest + Duration::days(n)).timestamp_millis();
    let progress = |listed: Option<i64>, count, stored| Progress {
        listed: listed.map(days),
        read: Some(days(5)),
        count,
        refused: false,
        complete: true,
        refreshing: false,
        stored,
    };
    // Liked songs have no position. ListB and ListC have the same one.
    let expected = [
        ("liked-songs", progress(None, Some(2), 2)),
        (
            "ListA",
            Progress {
                refreshing: true,
                ..progress(Some(6), Some(7), 6)
            },
        ),
        ("ListB", progress(Some(6), Some(2), 2)),
        (
            "ListC",
            Progress {
                refused: true,
                complete: false,
                ..progress(Some(3), None, 0)
            },
        ),
    ];
    let ids: Vec<_> = expected.iter().map(|(id, _)| *id).collect();
    assert_eq!(playlist_ids(&pool, LIBRARY, &key).await.unwrap(), ids);
    let all = playlists(&pool, LIBRARY, &key).await.unwrap();
    assert_eq!(all.len(), 4);
    for ((id, state), (listed, mut every)) in expected.into_iter().zip(all) {
        // The list does not need to say whether a playlist is being read again.
        every.refreshing = state.refreshing;
        assert_eq!((&*listed, &every), (id, &state));
        let one = playlist(&pool, LIBRARY, &key, id).await.unwrap();
        assert_eq!(one, Some(state));
    }
    // This account never had its liked songs read.
    let other = binding(&pool, "auth-parity").await;
    let liked = playlist(&pool, "auth-parity", &other, "liked-songs").await;
    assert_eq!(liked.unwrap(), Some(Progress::default()));
    for (user, binding, id) in [
        (LIBRARY, &*key, "unlisted"),
        (LIBRARY, &*key, "Unknown"),
        (LIBRARY, &*other, "ListA"),
        ("auth-parity", &*key, "ListA"),
    ] {
        let none = playlist(&pool, user, binding, id).await.unwrap();
        assert_eq!(none, None, "{user} {id}");
    }
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn a_connection_says_its_status_and_switches() {
    let pool = reader().await;
    for (user, expected) in [
        (LIBRARY, Some(("connected", true, None))),
        ("music-ended", Some(("error", false, None))),
        ("music-none", None),
    ] {
        let found = sharing(&pool, user).await.unwrap();
        let found = found.as_ref().map(|found| {
            let Switches { playlists, liked } = found.switches;
            (found.status.as_str(), playlists, liked)
        });
        assert_eq!(found, expected, "{user}");
    }
    let key = binding(&pool, LIBRARY).await;
    let since = Utc::now() - Duration::days(30);
    let newest = plays(&pool, LIBRARY, &key, since, None, 1).await.unwrap()[0].at;
    let synced = last_synced(&pool, LIBRARY).await.unwrap();
    assert_eq!(synced, Some((newest + Duration::hours(2)).naive_utc()));
    for user in ["music-ended", "music-none"] {
        assert_eq!(last_synced(&pool, user).await.unwrap(), None);
    }
}

/// Whoever answers a request tells a busy database from a real failure by this.
#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn errors_and_prepared_statements_are_those_of_sqlx() {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        // Opening the connection counts too, and a busy computer needs a while for it.
        .acquire_timeout(std::time::Duration::from_secs(2))
        .connect_with((*reader().await.connect_options()).clone())
        .await
        .unwrap();
    for _ in 0..3 {
        sharing(&pool, LIBRARY).await.unwrap();
    }
    let mut only = pool.acquire().await.unwrap();
    // `ci.sh` runs this with the setting on and off.
    for statement in ["%liked_enabled%", "SELECT $1::text"] {
        let text: String = scalar("SELECT $1::text")
            .bind("text")
            .fetch_one(&mut *only)
            .await
            .unwrap();
        assert_eq!(text, "text");
        let kept: i64 =
            scalar("SELECT count(*) FROM pg_prepared_statements WHERE statement LIKE $1")
                .bind(statement)
                .persistent(false)
                .fetch_one(&mut *only)
                .await
                .unwrap();
        assert_eq!(kept, i64::from(*PREPARE), "{statement}");
    }
    let busy = sharing(&pool, LIBRARY).await;
    assert!(matches!(
        busy,
        Err(Error::Database(sqlx::Error::PoolTimedOut))
    ));
    drop(only);

    let _: String = scalar("SELECT set_config('statement_timeout','1ms',false)")
        .fetch_one(&pool)
        .await
        .unwrap();
    let slow: Result<String, sqlx::Error> =
        scalar("SELECT pg_sleep(1)::text").fetch_one(&pool).await;
    let Error::Database(slow) = Error::from(slow.unwrap_err()) else {
        panic!("not the database's error");
    };
    assert_eq!(
        slow.as_database_error().unwrap().code().as_deref(),
        Some("57014")
    );
}
