//! `kamille demo-seed` on a disposable database: what it adds, what it refuses,
//! and that nothing of anybody else changes.
use super::{Cluster, ORIGINAL};
use sqlx::PgPool;
use std::{collections::BTreeSet, process::Stdio};

// Any 32 bytes. Listening history is stored encrypted.
const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
const FIRST: &str = "demo@demo.invalid";
const SECOND: &str = "other@demo.invalid";

struct Fixture {
    db: Cluster,
    owner: PgPool,
}

impl Fixture {
    async fn new(people: &[(&str, &str)]) -> Self {
        let db = Cluster::new();
        let owner = PgPool::connect(&db.url("postgres")).await.unwrap();
        for (email, name) in people {
            let create = ["users", "create", email, name, "Test", "Person"];
            db.cli(&create, ORIGINAL, false, true);
        }
        Self { db, owner }
    }

    fn seed(&self, args: &[&str], success: bool) -> String {
        self.seed_with(Some("off"), args, success)
    }
    fn seed_with(&self, mail: Option<&str>, args: &[&str], success: bool) -> String {
        let mut command = self.db.binary(env!("CARGO_BIN_EXE_kamille"));
        if let Some(mode) = mail {
            command.env("EMAIL_DELIVERY", mode);
        }
        let result = command
            .env("INTEGRATIONS_KMS_KEY", KEY)
            .arg("demo-seed")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let output = String::from_utf8([result.stdout, result.stderr].concat()).unwrap();
        assert_eq!(result.status.success(), success, "{args:?}: {output}");
        output
    }

    async fn id(&self, email: &str) -> String {
        sqlx::query_scalar("SELECT id FROM public.\"user\" WHERE email=$1")
            .bind(email)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }

    async fn tables(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT format('%I.%I',schemaname,tablename) FROM pg_tables
              WHERE schemaname IN ('public','kamille_auth') ORDER BY 1",
        )
        .fetch_all(&self.owner)
        .await
        .unwrap()
    }

    /// Every row in the database that contains the text, with its table.
    async fn mentions(&self, text: &str) -> BTreeSet<(String, String)> {
        let mut found = BTreeSet::new();
        for table in self.tables().await {
            // Claims of finished calls end by themselves and name nobody.
            // `task_changes` is one number that tells a device to look again.
            if table.ends_with(".kamille_api_write_claims") || table.ends_with(".task_changes") {
                continue;
            }
            let rows = sqlx::query_scalar::<_, String>(&format!(
                "SELECT x::text FROM {table} x WHERE strpos(x::text,$1)>0"
            ))
            .bind(text)
            .fetch_all(&self.owner)
            .await
            .unwrap();
            found.extend(rows.into_iter().map(|row| (table.clone(), row)));
        }
        found
    }

    /// How many rows each table has. Not counted are finished claims, and what
    /// any account keeps once it had a task or a setting: the journal that
    /// tells its devices what to delete, its counter, and empty preferences.
    async fn rows(&self) -> Vec<(String, i64)> {
        let mut counts = Vec::new();
        for table in self.tables().await {
            if [
                "public.kamille_api_write_claims",
                "public.task_sync_log",
                "public.task_changes",
                "public.user_preferences",
            ]
            .contains(&table.as_str())
            {
                continue;
            }
            let n = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&self.owner)
                .await
                .unwrap();
            counts.push((table, n));
        }
        counts
    }

    async fn yes(&self, sql: &str) -> bool {
        sqlx::query_scalar(sql)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }

    async fn run(&self, sql: &str, user: &str, other: &str) {
        let sql = sql
            .replace("$me", &format!("'{user}'"))
            .replace("$friend", &format!("'{other}'"));
        sqlx::raw_sql(&sql).execute(&self.owner).await.unwrap();
    }

    /// What one account contains up to yesterday. Today depends on the time.
    async fn content(&self, email: &str, ids: bool) -> Vec<String> {
        sqlx::query_scalar(
            "WITH u AS (SELECT id FROM public.\"user\" WHERE email=$1), today AS (SELECT now()::date AS d)
             SELECT concat_ws('|',CASE WHEN $2 THEN x.id::text END,x.a,x.b,x.c,x.d) FROM (
               SELECT id,title AS a,start_time::text AS b,distance_m::text AS c,duration_sec::text AS d
                 FROM public.activities,today WHERE user_id=(SELECT id FROM u) AND start_time<today.d
               UNION ALL SELECT s.activity_id,s.exercise_name,s.order_index::text,s.weight_kg::text,s.reps::text
                 FROM public.activity_sets s JOIN public.activities a ON a.id=s.activity_id
                 CROSS JOIN today WHERE a.user_id=(SELECT id FROM u) AND a.start_time<today.d
               UNION ALL SELECT id,food_name,local_date::text,logged_hour::text,calories_kcal::text
                 FROM public.nutrition_log_entries,today WHERE user_id=(SELECT id FROM u) AND local_date<today.d
               UNION ALL SELECT id,local_date::text,logged_hour::text,logged_minute::text,volume_ml::text
                 FROM public.nutrition_water_logs,today WHERE user_id=(SELECT id FROM u) AND local_date<today.d
               UNION ALL SELECT NULL,local_date::text,recovery_score::text,strain::text,performance::text
                 FROM public.whoop_cycles,today WHERE user_id=(SELECT id FROM u) AND local_date<today.d
               UNION ALL SELECT t.id,t.content,c.completed_at::text,c.due_date::text,t.priority::text
                 FROM public.task_completions c JOIN public.tasks t ON t.id=c.task_id CROSS JOIN today
                WHERE c.user_id=(SELECT id FROM u) AND c.completed_at<today.d
               UNION ALL SELECT id,review,watched_on::text,rating::text,NULL FROM public.watch_logs WHERE user_id=(SELECT id FROM u)
               UNION ALL SELECT NULL,p.track_id,p.played_at::text,NULL,NULL FROM public.spotify_plays p
                 JOIN public.integration_accounts a ON a.id=p.account_id CROSS JOIN today
                WHERE a.user_id=(SELECT id FROM u) AND p.played_at<today.d
             ) x ORDER BY 1",
        )
        .bind(email)
        .bind(ids)
        .fetch_all(&self.owner)
        .await
        .unwrap()
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_is_repeatable_and_removable() {
    let f = Fixture::new(&[(FIRST, "demo"), (SECOND, "other")]).await;
    let before = f.rows().await;
    assert!(f.seed(&[FIRST, "--remove"], true).contains("no demo data"));
    f.seed(&[FIRST, "--refresh"], false);
    f.seed(&["nobody@demo.invalid"], false);
    // Without knowing how the API sends mail, or if it does, nothing happens.
    for mode in [None, Some("live")] {
        assert!(
            f.seed_with(mode, &[FIRST], false)
                .contains("EMAIL_DELIVERY")
        );
    }
    assert_eq!(f.rows().await, before);

    // It says whom it means before it starts. Every area gets something.
    let added = f.seed_with(Some("live"), &[FIRST, "--mail-is-live"], true);
    let (plan, result) = added.split_once("Demo data added.\n").unwrap();
    assert!(plan.contains(FIRST) && plan.contains("maya-") && plan.contains("tom-"));
    let counts = result
        .lines()
        .take_while(|line| line.starts_with(' '))
        .map(|line| line.trim().split_once(' ').unwrap())
        .collect::<Vec<_>>();
    assert_eq!(counts.len(), 20, "{added}");
    assert!(counts.iter().all(|(n, _)| *n != "0"), "{added}");

    // The streak reaches yesterday, also for an account from last week.
    let streak = "SELECT count(*)=23 AND max(day)=now()::date-1 FROM public.streak_days";
    assert!(f.yes(streak).await);
    sqlx::query("UPDATE public.\"user\" SET created_at=created_at-interval '7 days'")
        .execute(&f.owner)
        .await
        .unwrap();
    f.seed(&[FIRST, "--refresh"], true);
    assert!(f.yes(streak).await);

    // A second run changes nothing, whatever its options.
    let seeded = f.rows().await;
    let original = f.content(FIRST, true).await;
    assert!(original.len() > 2_500);
    for args in [&[FIRST][..], &[FIRST, "--seed", "2", "--force"]] {
        assert!(f.seed(args, true).contains("Nothing was changed"));
        assert_eq!(f.rows().await, seeded);
        assert_eq!(f.content(FIRST, true).await, original);
    }

    // The same seed gives the same data, in another account too.
    f.seed(&[SECOND], true);
    let second = f.content(SECOND, false).await;
    assert_eq!(f.content(FIRST, false).await, second);
    f.seed(&[FIRST, "--remove"], true);
    assert_eq!(f.content(FIRST, true).await, Vec::<String>::new());
    f.seed(&[FIRST, "--seed", "2"], true);
    assert_ne!(f.content(FIRST, false).await, second);
    f.seed(&[FIRST, "--refresh"], true);
    assert_eq!(f.content(FIRST, true).await, original);

    // Only the journal still names a removed row, by its ID. The friends go too
    // if somebody deleted most of the data before.
    f.seed(&[SECOND, "--remove"], true);
    sqlx::raw_sql(
        "DELETE FROM public.activities a USING public.\"user\" u WHERE u.id=a.user_id AND u.username='demo';
         DELETE FROM public.tasks; DELETE FROM public.nutrition_log_entries",
    )
    .execute(&f.owner)
    .await
    .unwrap();
    f.seed(&[FIRST, "--remove"], true);
    assert_eq!(f.rows().await, before);
    for (table, row) in f.mentions("5eedda7a").await {
        assert_eq!(table, "public.task_sync_log", "{row}");
    }
    assert!(f.mentions("maya").await.is_empty());
    assert!(
        f.yes("SELECT bool_and(preferences='{}') FROM public.user_preferences")
            .await
    );
}

/// What holds for every row that somebody made by using the app.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_follows_the_rules_of_a_real_account() {
    let f = Fixture::new(&[(FIRST, "demo")]).await;
    f.seed(&[FIRST, "--time-zone", "Pacific/Auckland"], true);

    // Nothing waits for a worker, and no worker may use the connections. Without
    // keys to a service there is nothing to ask it with. No file is stored.
    assert!(
        f.yes(
            "SELECT NOT EXISTS (SELECT FROM public.kamille_api_mail_jobs)
                AND NOT EXISTS (SELECT FROM public.kamille_api_sync_jobs)
                AND NOT EXISTS (SELECT FROM public.kamille_api_provider_jobs)
                AND NOT EXISTS (SELECT FROM public.kamille_api_media_jobs)
                AND NOT EXISTS (SELECT FROM public.kamille_api_social_effects)
                AND NOT EXISTS (SELECT FROM public.notification_emails)
                AND NOT EXISTS (SELECT FROM public.integration_credentials)
                AND NOT EXISTS (SELECT FROM public.storage_files)
                AND NOT EXISTS (SELECT FROM public.kamille_worker_whoop_targets())
                AND (SELECT bool_and(last_synced_at IS NULL) FROM public.integration_accounts)
                AND (SELECT bool_and(public.kamille_worker_spotify(id,'start','{}') IS NULL)
                       FROM public.integration_accounts WHERE provider_slug='spotify')
                AND (SELECT public.kamille_worker_whoop(id,'start','{}') IS NULL
                       FROM public.integration_accounts WHERE provider_slug='whoop')"
        )
        .await
    );

    // Every day has its own date where the person is, which is ahead of UTC.
    assert!(
        f.yes(
            "SELECT max(day)=(now() AT TIME ZONE 'Pacific/Auckland')::date-1 AND count(*)=23
               FROM public.streak_days"
        )
        .await
    );

    // Nothing happened in the future, and no change came before its row. A body
    // check-in has a day but no time, which the app stores as noon.
    let columns = sqlx::query_as::<_, (String, String)>(
        "SELECT format('public.%I',c.table_name),c.column_name::text FROM information_schema.columns c
           JOIN pg_tables t ON t.schemaname='public' AND t.tablename=c.table_name
          WHERE c.table_schema='public' AND c.data_type LIKE 'timestamp%'
            AND c.column_name NOT IN ('expires_at','refresh_at','recorded_at')",
    )
    .fetch_all(&f.owner)
    .await
    .unwrap();
    assert!(columns.len() > 100);
    for (table, column) in &columns {
        let zone = "timezone('utc',clock_timestamp())";
        let sql = format!("SELECT NOT EXISTS (SELECT FROM {table} WHERE \"{column}\">{zone})");
        assert!(f.yes(&sql).await, "{table}.{column} is in the future");
        if column == "updated_at" && columns.contains(&(table.clone(), "created_at".into())) {
            let sql =
                format!("SELECT NOT EXISTS (SELECT FROM {table} WHERE created_at>updated_at)");
            assert!(f.yes(&sql).await, "{table} was changed before it existed");
        }
    }
    for (rule, broken) in [
        (
            "a task exists before it is done",
            "public.task_completions c JOIN public.tasks t ON t.id=c.task_id WHERE c.completed_at<t.created_at",
        ),
        (
            "a task that does not repeat is done if it has a completion, and only then",
            "public.tasks t WHERE due_repeat IS NULL AND (completed_at IS NULL)=EXISTS (SELECT FROM public.task_completions WHERE task_id=t.id)",
        ),
        (
            "a workout is over when it is logged",
            "public.activities WHERE created_at<end_time OR end_time<=start_time",
        ),
        (
            "likes and comments come after the workout",
            "public.activities a WHERE EXISTS (SELECT FROM public.activity_likes WHERE activity_id=a.id AND created_at<a.end_time)
               OR EXISTS (SELECT FROM public.activity_comments WHERE activity_id=a.id AND created_at<a.end_time)",
        ),
        (
            "a film is on the shelf when it is logged",
            "public.watch_logs l JOIN public.watch_entries e ON e.id=l.entry_id WHERE l.created_at<e.created_at",
        ),
        (
            "nobody can sign in as a friend",
            "public.account a JOIN public.\"user\" u ON u.id=a.user_id WHERE u.email LIKE '%-%@demo.invalid'
               AND (u.email_verified OR a.password<>'nobody can sign in')",
        ),
    ] {
        assert!(
            f.yes(&format!("SELECT NOT EXISTS (SELECT FROM {broken})")).await,
            "Broken: {rule}"
        );
    }
}

/// `--force` on an account that somebody uses, next to people who know them.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_leaves_everybody_else_alone() {
    let people = [
        "person@example.test",
        "friend@example.test",
        "stranger@example.test",
    ];
    let f = Fixture::new(&[
        (people[0], "person"),
        (people[1], "friend"),
        (people[2], "stranger"),
    ])
    .await;
    let [me, friend, stranger] = [
        f.id(people[0]).await,
        f.id(people[1]).await,
        f.id(people[2]).await,
    ];
    // Things that the seed writes as well: a label, described days, favorite
    // films, goals, a plan for the day and a friendship.
    f.run(
        "SELECT public.kamille_api_change_friendship($me,gen_random_uuid(),'add',$friend,NULL,NULL);
         SELECT public.kamille_api_change_friendship($friend,gen_random_uuid(),'accept',$me,NULL,NULL);
         SELECT public.kamille_api_ensure_inbox($me,gen_random_uuid());
         SELECT public.kamille_api_local_task($me,gen_random_uuid(),'create',NULL,'{\"content\":\"My own\",\"labels\":[\"errand\",\"email\"]}');
         SELECT public.kamille_api_write_nutrition_day($me,gen_random_uuid(),d::date,'normal',true,'Mine',NULL,NULL)
           FROM generate_series(now()-interval '119 days',now()-interval '1 day',interval '1 day') d;
         INSERT INTO public.nutrition_log_entries(user_id,entry_kind,food_name,local_date,logged_hour,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
           SELECT $me,'quick_add','My lunch',d::date,12,500,20,50,20,5,timezone('utc',now()),timezone('utc',now())
             FROM generate_series(now()-interval '9 days',now()-interval '1 day',interval '1 day') d;
         INSERT INTO public.streak_days(user_id,day) SELECT $me,now()::date-n FROM unnest(ARRAY[0,1,2,9]) n;
         SELECT public.kamille_api_write_weekly_goal($me,gen_random_uuid(),date_trunc('week',now())::date,'{\"goal\":\"food\",\"target\":6}');
         INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,created_at,updated_at)
           VALUES('70000000-0000-4000-8000-000000000001','movie',11,'My film',timezone('utc',now()),timezone('utc',now()),timezone('utc',now()));
         SELECT public.kamille_api_add_watch_entry($me,gen_random_uuid(),'70000000-0000-4000-8000-000000000001','watchlist');
         SELECT public.kamille_api_write_top_picks($me,gen_random_uuid(),'movie',array_agg(id),NULL,NULL) FROM public.watch_entries WHERE user_id=$me;
         SELECT public.kamille_api_manual_activity($friend,gen_random_uuid(),gen_random_uuid(),
           '{\"sport\":\"run\",\"visibility\":\"followers\",\"title\":\"My run\",\"startTime\":\"2026-01-01T10:00:00.000Z\",\"endTime\":\"2026-01-01T10:30:00.000Z\",\"durationSec\":1800}')",
        &me,
        &friend,
    )
    .await;
    let counts = f.rows().await;
    let mine = f.mentions(&me).await;
    let theirs = [f.mentions(&friend).await, f.mentions(&stranger).await];
    assert!(mine.len() > 130 && theirs[0].len() > 4);

    assert!(f.seed(&[people[0]], false).contains("already has data"));
    assert_eq!(f.rows().await, counts);
    let forced = f.seed(&[people[0], "--force"], true);
    assert!(forced.contains("next to the data it already has"));
    // Every row of the person is still there, letter for letter.
    let after = f.mentions(&me).await;
    let changed = mine.difference(&after).collect::<Vec<_>>();
    assert!(changed.is_empty(), "{changed:#?}");
    let others = async || [f.mentions(&friend).await, f.mentions(&stranger).await];
    assert_eq!(others().await, theirs);
    f.seed(&[people[0], "--refresh"], true);
    assert!(mine.is_subset(&f.mentions(&me).await));
    assert_eq!(others().await, theirs);

    f.seed(&[people[0], "--remove"], true);
    assert_eq!(f.rows().await, counts);
    let left = f.mentions(&me).await;
    assert!(mine.is_subset(&left));
    for (table, row) in left.difference(&mine) {
        assert_eq!(table, "public.task_sync_log", "{row}");
    }
    assert_eq!(others().await, theirs);

    // A change to an account with a connected service could reach the service.
    f.run(
        "INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
           VALUES($friend,'todoist','connected',now(),now()),($me,'whoop','revoked',now(),now())",
        &stranger,
        &friend,
    )
    .await;
    for person in [people[1], people[2]] {
        assert!(
            f.seed(&[person, "--force"], false)
                .contains("connected service")
        );
    }
}

/// The friends are accounts of their own, so they outlive a deleted account
/// until the operator runs `--remove`. Those of other accounts stay.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_friends_of_a_deleted_account_can_be_removed() {
    let f = Fixture::new(&[("person@example.test", "person")]).await;
    let before = f.rows().await;
    let create = |email, name| {
        f.db.cli(
            &["users", "create", email, name, "Test", "Person"],
            ORIGINAL,
            false,
            true,
        );
    };
    create(SECOND, "other");
    f.seed(&[SECOND], true);
    let other = f.rows().await;
    create(FIRST, "demo");
    f.seed(&[FIRST], true);
    for (email, left) in [(FIRST, &other), (SECOND, &before)] {
        sqlx::query("DELETE FROM public.\"user\" WHERE email=$1")
            .bind(email)
            .execute(&f.owner)
            .await
            .unwrap();
        assert_ne!(f.rows().await, *left);
        let gone = f.seed(&[email, "--remove"], true);
        assert!(gone.contains("Removed 2 invented friends"), "{gone}");
        assert_eq!(f.rows().await, *left);
        assert!(f.seed(&[email, "--remove"], true).contains("Removed 0"));
    }
}
