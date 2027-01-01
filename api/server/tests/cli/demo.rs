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
    let other = f.content(FIRST, true).await;
    assert_ne!(f.content(FIRST, false).await, second);
    // A refresh keeps the seed, and says so if it is asked for another one.
    let refused = f.seed(&[FIRST, "--refresh", "--seed", "1"], false);
    assert!(refused.contains("made with --seed 2"), "{refused}");
    for args in [
        &[FIRST, "--refresh"][..],
        &[FIRST, "--refresh", "--seed", "2"],
    ] {
        f.seed(args, true);
        assert_eq!(f.content(FIRST, true).await, other);
    }
    f.seed(&[FIRST, "--remove"], true);
    f.seed(&[FIRST], true);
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
            .await,
        "A goal or a setting is left"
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
            AND c.column_name NOT IN ('expires_at','refresh_at','recorded_at')
            -- Demo books and films are dated far ahead, so that no refresh takes them.
            AND NOT (c.table_name IN ('books','screen_titles','screen_seasons','screen_episodes')
              AND (c.column_name LIKE '%fetched_at' OR c.column_name IN ('refresh_attempted_at','movie_credits_at')))",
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

    // The import of a film diary recognizes a demo film by its number, which comes
    // with the cached films and not with the exact match. See `without_demo`.
    f.run(
        "INSERT INTO public.watching_imports(id,user_id,status,counts,created_at,updated_at)
           SELECT '70000000-0000-4000-8000-000000000001',id,'matching','{}',now(),now() FROM public.\"user\" WHERE username='demo';
         INSERT INTO public.watching_import_films(import_id,key,position,payload)
           SELECT '70000000-0000-4000-8000-000000000001','film',1,jsonb_build_object('name',title,'year',year,'logs','[]'::jsonb)
             FROM public.screen_titles WHERE kind='movie' ORDER BY tmdb_id LIMIT 1;
         DO $$ DECLARE f jsonb; BEGIN
           SELECT public.kamille_worker_film_next(user_id,id) INTO f FROM public.watching_imports;
           ASSERT f->>'exact' IS NOT NULL AND (SELECT bool_or(c->>'id'=f->>'exact' AND (c->>'tmdb')::int>=2000000000)
             FROM jsonb_array_elements(f->'cached') c), f::text;
         END $$",
        "",
        "",
    )
    .await;

    // A server with TMDB or Hardcover never asks for the demo books and films,
    // and an answer that they do not exist clears nothing.
    f.run(
        "DO $$ DECLARE t record; at timestamp:=timezone('utc',clock_timestamp()); BEGIN
           ASSERT public.kamille_worker_catalog_claim('tmdb',720)='\"idle\"', 'TMDB refresh';
           ASSERT public.kamille_worker_catalog_claim('hardcover',720)='\"idle\"', 'Hardcover refresh';
           ASSERT public.kamille_worker_screen_sweep()->'titles'='[]', 'daily refresh';
           ASSERT (SELECT count(*) FROM public.screen_titles)>10;
           FOR t IN SELECT * FROM public.screen_titles LOOP
             PERFORM public.kamille_worker_catalog_screen(
               jsonb_build_object('id',t.id,'kind',t.kind,'tmdb',t.tmdb_id,'stamp',at),NULL,'gone');
             ASSERT cardinality(public.kamille_worker_follow_seasons(t.id,at+interval '1 year'))=0;
             ASSERT NOT public.kamille_worker_season(t.id,1,at,NULL);
           END LOOP;
           ASSERT (SELECT bool_and(blanked_at IS NULL AND year IS NOT NULL AND genres IS NOT NULL) FROM public.screen_titles);
           ASSERT (SELECT bool_and(name IS NOT NULL) FROM public.screen_episodes);
         END $$",
        "",
        "",
    )
    .await;
}

/// What the jobs could send later about the invented data.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_sends_nothing_later() {
    let f = Fixture::new(&[(FIRST, "demo"), ("person@example.test", "person")]).await;
    let [me, person] = [f.id(FIRST).await, f.id("person@example.test").await];
    let said = f.seed(&[FIRST], true);
    assert!(said.contains("The weekly check-in of the invented nutrition plan sends nothing"));
    assert!(said.contains("if the account switches it on"));
    // The check-in is due as if it were a week later, and reaches nobody.
    let due = "DELETE FROM public.nutrition_check_ins; DELETE FROM public.notifications;
         INSERT INTO public.nutrition_check_ins(user_id,program_id,scheduled_for,adherence_logged_days,adherence_weigh_in_days,
             previous_expenditure_kcal,new_expenditure_kcal,previous_targets,proposed_targets,created_at,updated_at)
           SELECT $me,id,now()::date,7,1,2250,2200,'{}','{}',timezone('utc',now()),timezone('utc',now())
             FROM public.nutrition_programs WHERE user_id=$me;
         SELECT public.kamille_worker_announce($me,id,now()::date) FROM public.nutrition_check_ins";
    let alert = |channel: &str, what: &str| {
        format!(
            "SELECT {what} FROM public.nutrition_check_ins c,
               public.kamille_worker_check_alert(c.user_id,c.id,c.scheduled_for,'{channel}') a"
        )
    };
    assert!(
        f.yes(&format!(
            "SELECT count(*)=1 FROM public.kamille_worker_check_ins() WHERE recipient='{me}'"
        ))
        .await
    );
    f.run(due, &me, &person).await;
    assert!(f.yes(&alert("email", "a.address IS NULL")).await);
    assert!(f.yes(&alert("push", "a.notice IS NULL")).await);
    assert!(
        f.yes("SELECT NOT EXISTS (SELECT FROM public.notifications)")
            .await
    );
    // The same check-in without the setting, to know that the test can fail.
    f.run(
        "UPDATE public.user_preferences SET preferences=preferences-'notifications' WHERE user_id=$me",
        &me,
        &person,
    )
    .await;
    f.run(due, &me, &person).await;
    assert!(f.yes(&alert("email", "a.address IS NOT NULL")).await);
    assert!(f.yes(&alert("push", "a.notice IS NOT NULL")).await);

    // Nobody asked for summaries, so none has a recipient.
    assert!(
        f.yes("SELECT bool_and(preferences#>'{notifications,summaries}' IS NULL AND preferences#>'{notifications,summary}' IS NULL) FROM public.user_preferences")
            .await
    );

    // Somebody's own plan keeps its own check-in, and the command says so.
    f.run(
        "SELECT public.kamille_api_direct_plan($me,gen_random_uuid(),now()::date-30,
           '{\"sex\":\"female\",\"birthYear\":1980,\"heightTenths\":1700,\"activityLevel\":\"active\",\"initialExpenditureKcal\":2200,
             \"checkinDayOfWeek\":1,\"minValidDayKcal\":900,\"timelineStartHour\":6,\"timelineEndHour\":22}',NULL,
           '{\"goalType\":\"maintain\",\"rateMilliPct\":0,\"weightCentiKg\":null}')",
        &person,
        &me,
    )
    .await;
    let said = f.seed(&["person@example.test", "--force"], true);
    assert!(said.contains("a nutrition plan of its own"), "{said}");
    assert!(
        f.yes(&format!(
            "SELECT NOT preferences?'notifications' FROM public.user_preferences WHERE user_id='{person}'"
        ))
        .await
    );
}

/// Somebody works with the demo data before it is refreshed or removed.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_can_be_replaced_after_it_was_used() {
    let f = Fixture::new(&[(FIRST, "demo"), (SECOND, "other")]).await;
    let [me, other] = [f.id(FIRST).await, f.id(SECOND).await];

    // A new goal takes over the programme of the demo plan.
    let new_goal =
        "SELECT public.kamille_api_direct_plan($me,gen_random_uuid(),now()::date,NULL,NULL,
        '{\"goalType\":\"gain\",\"rateMilliPct\":200,\"weightCentiKg\":7000}')";
    let moved =
        "SELECT count(*)=2 AND (SELECT bool_and(g.is_active AND g.id::text NOT LIKE '5eedda7a-%')
          FROM public.nutrition_programs p JOIN public.nutrition_goals g ON g.id=p.goal_id
         WHERE p.id::text LIKE '5eedda7a-%') FROM public.nutrition_goals";
    f.seed(&[SECOND], true);
    f.run(new_goal, &other, "").await;
    assert!(f.yes(moved).await);
    // Demo projects inside each other, with nothing of the person in them.
    let inside = |name: &str, around: &str| {
        format!(
            "SELECT public.kamille_api_task_structure($me,gen_random_uuid(),'project',a.id,jsonb_build_object('parentProjectId',b.id))
               FROM public.task_projects a JOIN public.task_projects b USING(user_id)
              WHERE a.user_id=$me AND a.name='{name}' AND b.name='{around}'"
        )
    };
    for (name, around) in [("Home", "Work"), ("Work", "Training")] {
        f.run(&inside(name, around), &other, "").await;
    }
    assert!(
        f.yes("SELECT count(*)=2 FROM public.task_projects WHERE parent_project_id IS NOT NULL")
            .await
    );
    f.seed(&[SECOND, "--remove"], true);
    assert!(
        f.yes("SELECT NOT EXISTS (SELECT FROM public.task_projects)")
            .await
    );
    assert!(
        f.yes("SELECT NOT EXISTS (SELECT FROM public.nutrition_goals) AND NOT EXISTS (SELECT FROM public.nutrition_programs)")
            .await
    );
    f.seed(&[SECOND], true);
    f.run(new_goal, &other, "").await;
    f.seed(&[SECOND, "--refresh"], true);
    f.seed(&[SECOND, "--remove"], true);

    f.seed(&[FIRST], true);
    // Own tasks in a demo section and in a demo project that is archived later,
    // and an own project inside a demo project, which is inside another one.
    f.run(
        "INSERT INTO public.task_projects(id,user_id,parent_project_id,name,created_at,updated_at)
           SELECT '70000000-0000-4000-8000-000000000001',$me,id,'My project',now(),now()
             FROM public.task_projects WHERE name='Home';
         INSERT INTO public.tasks(id,user_id,project_id,section_id,content,created_at,updated_at)
           SELECT '70000000-0000-4000-8000-000000000002'::uuid,$me,project_id,id,'Mine',now(),now()
             FROM public.task_sections WHERE name='This week'
           UNION ALL SELECT '70000000-0000-4000-8000-000000000003',$me,id,NULL,'Mine',now(),now()
             FROM public.task_projects WHERE name='Training'
           UNION ALL SELECT '70000000-0000-4000-8000-000000000004',$me,id,NULL,'Mine',now(),now()
             FROM public.task_projects WHERE name='My project';
         SELECT public.kamille_api_task_structure($me,gen_random_uuid(),'project',id,'{\"isArchived\":true}')
           FROM public.task_projects WHERE name='Training'",
        &me,
        "",
    )
    .await;
    f.run(&inside("Home", "Lisbon in spring"), &me, "").await;
    // What the job for product pictures does, with the names of the demo foods.
    // One of them is in the person's own log, and for two the person chose a photo or a product.
    let pictures = "INSERT INTO public.nutrition_log_entries(user_id,entry_kind,food_name,local_date,logged_hour,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
           SELECT $me,'quick_add','Banana',now()::date,12,90,1,20,0,2,now(),now()
            WHERE NOT EXISTS (SELECT FROM public.nutrition_log_entries WHERE entry_kind='quick_add');
         DO $$ BEGIN WHILE EXISTS (SELECT FROM public.nutrition_log_entries WHERE food_key IS NULL) LOOP
           PERFORM public.kamille_worker_food_keys((SELECT jsonb_agg(jsonb_build_object('id',entry,'looking',true,'name',food->>'foodName',
             'key',replace(lower(food->>'foodName'),',',''))) FROM public.kamille_worker_food_entries()));
         END LOOP; END $$;
         UPDATE public.nutrition_user_food_pictures SET choice=CASE food_key WHEN 'honey' THEN 'own' ELSE 'picked' END
          WHERE food_key IN ('honey','avocado')";
    f.run(pictures, &me, "").await;
    assert!(
        f.yes("SELECT count(*)>20 AND bool_or(food_key='brown rice cooked') FROM public.nutrition_user_food_pictures")
            .await
    );
    // A name that no entry has any more: somebody changed it in the log.
    f.run(
        "UPDATE public.nutrition_log_entries SET food_name='Rice',food_key=NULL WHERE food_key='brown rice cooked'",
        "",
        "",
    )
    .await;
    let kept = "SELECT array_agg(food_key ORDER BY food_key)=ARRAY['avocado','banana','honey'] FROM public.nutrition_user_food_pictures";
    let projects = "SELECT string_agg(name||CASE WHEN archived_at IS NULL THEN '' ELSE ' (archived)' END,',' ORDER BY name,archived_at NULLS FIRST)
        ='Home,Inbox,Lisbon in spring,My project,Training,Training (archived),Work' FROM public.task_projects WHERE user_id=(SELECT user_id FROM public.tasks WHERE id='70000000-0000-4000-8000-000000000002')";
    let mine = "SELECT count(*)=3 AND bool_or(s.name='This week') FROM public.tasks t LEFT JOIN public.task_sections s ON s.id=t.section_id
        WHERE t.id::text LIKE '70000000-%'";
    for _ in 0..2 {
        f.seed(&[FIRST, "--refresh"], true);
        assert!(f.yes(kept).await);
        assert!(f.yes(projects).await);
        assert!(f.yes(mine).await);
        assert!(
            f.yes("SELECT count(*)=4 FROM public.task_sections").await,
            "a section was made twice"
        );
        f.run(pictures, &me, "").await;
    }
    f.seed(&[FIRST, "--remove"], true);
    assert!(f.yes(kept).await);
    assert!(
        f.yes(
            "SELECT lookup.identity_key='banana' FROM public.kamille_worker_picture_lookup() lookup"
        )
        .await
    );
    assert!(f.yes(mine).await);
    // Only what holds something of the person is left.
    assert!(
        f.yes("SELECT string_agg(name,',' ORDER BY name)='Home,Lisbon in spring,My project,Training,Work' FROM public.task_projects")
            .await
    );
    assert!(f.yes("SELECT count(*)=1 FROM public.task_sections").await);
    f.seed(&[FIRST, "--force"], true);
    assert!(f.yes(projects).await);
}

/// Somebody connects a real service to an account that has demo data. Whoop then
/// takes over the row of the demo connection, with its ID.
#[tokio::test]
#[ignore = "requires PostgreSQL 16 initdb and pg_ctl on PATH"]
async fn demo_data_never_takes_a_real_connection_along() {
    let f = Fixture::new(&[(FIRST, "demo")]).await;
    let me = f.id(FIRST).await;
    f.seed(&[FIRST], true);
    // What the API and its worker do for each service.
    let job = async |service: &str, operation: &str| {
        f.run(
            &format!(
                "DELETE FROM public.kamille_api_provider_jobs;
                 INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
                   VALUES(gen_random_uuid(),$me,'{service}','{operation}','x','x')"
            ),
            &me,
            "",
        )
        .await;
    };
    let refused = async || {
        let before = (
            f.rows().await,
            f.mentions(&me).await,
            f.mentions("real-key").await,
        );
        for option in ["--remove", "--refresh"] {
            let said = f.seed(&[FIRST, option], false);
            assert!(said.contains("Disconnect every service"), "{said}");
        }
        let after = (
            f.rows().await,
            f.mentions(&me).await,
            f.mentions("real-key").await,
        );
        assert_eq!(before, after);
        before.2.len()
    };
    let keys = "'{\"profile\":\"real\",\"access\":\"real-key\",\"iv\":\"n\",\"refresh\":\"r\",\"nonce\":\"n\",\"seconds\":600,\"type\":\"bearer\",\"scope\":\"offline\"}'";

    job("whoop", "link").await;
    assert!(
        f.yes(&format!(
            "SELECT public.kamille_worker_whoop_link((public.kamille_worker_whoop_claim_link()->>'id')::uuid,{keys}) IS NOT NULL"
        ))
        .await
    );
    let real = "SELECT count(*)=1 FROM public.integration_accounts a JOIN public.integration_credentials c ON c.account_id=a.id
                 WHERE a.provider_slug='whoop' AND a.id::text LIKE '5eedda7a-%' AND a.external_account_id='real' AND c.access_token_enc='real-key'";
    assert!(f.yes(real).await);
    assert_eq!(refused().await, 1);
    assert!(f.yes(real).await);
    // The keys stay until the worker has ended the access at Whoop.
    job("whoop", "unlink").await;
    f.yes("SELECT public.kamille_worker_whoop_link((public.kamille_worker_whoop_claim_link()->>'id')::uuid,'null') IS NOT NULL").await;
    assert_eq!(refused().await, 1);
    assert!(
        f.yes("SELECT public.kamille_worker_whoop(id,'erase',jsonb_build_object('mark',settings->>'whoopErasurePending'))='true'
                 FROM public.integration_accounts WHERE provider_slug='whoop'")
            .await
    );
    f.seed(&[FIRST, "--refresh"], true);

    // Hevy would receive every workout that a refresh adds.
    f.run(
        "INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
           VALUES($me,'hevy','connected',now(),now())",
        &me,
        "",
    )
    .await;
    assert!(
        f.seed(&[FIRST, "--refresh"], false)
            .contains("connected service")
    );
    assert!(
        f.yes("SELECT NOT EXISTS (SELECT FROM public.hevy_workout_exports)")
            .await
    );
    f.run(
        "UPDATE public.integration_accounts SET status='revoked' WHERE provider_slug='hevy'",
        "",
        "",
    )
    .await;
    f.seed(&[FIRST, "--refresh"], true);

    // Todoist links every task by its ID, and keeps the comments.
    job("todoist", "link").await;
    assert!(
        f.yes(&format!(
            "SELECT public.kamille_worker_library_connect((public.kamille_worker_library_ticket()->>'id')::uuid,{keys})"
        ))
        .await
    );
    f.run(
        "SELECT public.kamille_api_ensure_inbox($me,gen_random_uuid());
         INSERT INTO public.tasks(id,user_id,project_id,parent_task_id,content,created_at,updated_at)
           SELECT '70000000-0000-4000-8000-000000000001'::uuid,$me,p.id,NULL::uuid,'My own',timezone('utc',now()),timezone('utc',now())
             FROM public.task_projects p WHERE is_inbox
           UNION ALL (SELECT '70000000-0000-4000-8000-000000000002',$me,project_id,id,'My subtask',timezone('utc',now()),timezone('utc',now())
             FROM public.tasks WHERE id::text LIKE '5eedda7a-%' AND parent_task_id IS NULL LIMIT 1);
         INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
           SELECT $me,kind,id,'remote-'||id,1,now(),now() FROM (SELECT 'task' AS kind,id FROM public.tasks
             UNION ALL SELECT 'project',id FROM public.task_projects UNION ALL SELECT 'section',id FROM public.task_sections
             UNION ALL SELECT 'label',id FROM public.task_labels) x;
         INSERT INTO public.todoist_comments(user_id,remote_id,remote_task_id,content,posted_at,synced_at)
           SELECT $me,'comment-'||id,'remote-'||id,'Hello',now(),now() FROM public.tasks;
         INSERT INTO public.reading_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
           SELECT $me,'entry',id,id,1,now(),now() FROM public.reading_entries",
        &me,
        "",
    )
    .await;
    assert_eq!(refused().await, 1);
    job("todoist", "unlink").await;
    f.yes("SELECT public.kamille_worker_library_ticket() IS NOT NULL")
        .await;
    f.seed(&[FIRST, "--remove"], true);
    assert!(
        f.yes(
            "SELECT (SELECT array_agg(id::text)=ARRAY['70000000-0000-4000-8000-000000000001'] FROM public.tasks)
                AND (SELECT count(*)=2 AND bool_and(kind='project' OR local_id='70000000-0000-4000-8000-000000000001') FROM public.todoist_links)
                AND (SELECT array_agg(remote_id)=ARRAY['comment-70000000-0000-4000-8000-000000000001'] FROM public.todoist_comments)
                AND NOT EXISTS (SELECT FROM public.reading_links)"
        )
        .await
    );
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
    // films, the very same goals, a notice, a plan for the day and a friendship.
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
         SELECT public.kamille_api_write_weekly_goal($me,gen_random_uuid(),date_trunc('week',now())::date,g::jsonb)
           FROM unnest(ARRAY['{\"goal\":\"food\",\"target\":6}','{\"goal\":\"workouts\",\"target\":4}']) g;
         SELECT public.kamille_api_local_target($me,gen_random_uuid(),date_trunc('week',now())::date,12);
         SELECT public.kamille_api_write_notification_preferences($me,gen_random_uuid(),
           '{\"likes\":false,\"inApp\":{\"checkInReady\":true}}',NULL,NULL);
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
    // The notice about a check-in is the one setting that changes for a while.
    let mine_now = async || {
        let mut rows = f.mentions(&me).await;
        rows.retain(|(table, _)| table != "public.user_preferences");
        rows
    };
    let settings = async || {
        sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT preferences FROM public.user_preferences WHERE user_id=$1",
        )
        .bind(&me)
        .fetch_one(&f.owner)
        .await
        .unwrap()
    };
    let chosen = settings().await;
    let quiet = {
        let mut quiet = chosen.clone();
        quiet["notifications"]["checkInReady"] = false.into();
        quiet["notifications"]["inApp"]["checkInReady"] = false.into();
        quiet
    };
    let mine = mine_now().await;
    let theirs = [f.mentions(&friend).await, f.mentions(&stranger).await];
    assert!(mine.len() > 130 && theirs[0].len() > 4);

    assert!(f.seed(&[people[0]], false).contains("already has data"));
    assert_eq!(f.rows().await, counts);
    let forced = f.seed(&[people[0], "--force"], true);
    assert!(forced.contains("next to the data it already has"));
    // Every row of the person is still there, letter for letter.
    let after = mine_now().await;
    assert_eq!(settings().await, quiet);
    let changed = mine.difference(&after).collect::<Vec<_>>();
    assert!(changed.is_empty(), "{changed:#?}");
    let others = async || [f.mentions(&friend).await, f.mentions(&stranger).await];
    assert_eq!(others().await, theirs);
    f.seed(&[people[0], "--refresh"], true);
    assert!(mine.is_subset(&mine_now().await));
    assert_eq!(settings().await, quiet);
    assert_eq!(others().await, theirs);

    f.seed(&[people[0], "--remove"], true);
    assert_eq!(f.rows().await, counts);
    assert_eq!(settings().await, chosen);
    let left = mine_now().await;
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
