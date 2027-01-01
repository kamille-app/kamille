//! The website's list of the exercises that somebody has done. Imported sets have only a name
//! until a worker links them to an exercise. Opening the list asks for that.
use super::site::Site;
use std::time::{Duration, Instant};

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn the_list_does_not_wait_for_links() {
    let site = Site::start(true).await;
    // Another program took the request and never ends it. The two names are one exercise.
    sqlx::raw_sql(
        "INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,created_at,updated_at)
         VALUES('d0000000-0000-4000-8000-000000000001','new','integration','strength','Imported','private','active','2026-05-11 08:00',now(),now());
        INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,reps,weight_kg) VALUES
         ('d0000000-0000-4000-8000-000000000001',0,'Synthetic lift',5,40),
         ('d0000000-0000-4000-8000-000000000001',1,'Synthetic  lift',5,50);
        INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,status,lease,lease_until,expires_at)
         VALUES('d0000000-0000-4000-8000-000000000002','new','link','running',gen_random_uuid(),now()+interval '1 hour',now()+interval '1 hour')",
    )
    .execute(&site.owner)
    .await
    .unwrap();
    let list = async || {
        let (status, _, body) = site.ask("new", "GET /api/fitness/exercises").await;
        assert_eq!(status, 200, "{body}");
        body
    };
    let count = async |sql: &str| -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&site.owner)
            .await
            .unwrap()
    };
    let requests = "SELECT count(*) FROM public.kamille_api_fitness_effects WHERE user_id='new'";
    let unlinked = "SELECT count(*) FROM public.activity_sets WHERE activity_id='d0000000-0000-4000-8000-000000000001' AND exercise_id IS NULL";
    let forget = async || {
        sqlx::query("DELETE FROM public.kamille_api_fitness_effects WHERE user_id='new'")
            .execute(&site.owner)
            .await
            .unwrap();
    };

    let began = Instant::now();
    let before = list().await;
    // A read that waits for the linking gives up after 3 seconds, and not sooner.
    assert!(began.elapsed() < Duration::from_secs(3), "the list waited");
    let found = before["exercises"].as_array().unwrap();
    let names: Vec<_> = found.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Synthetic  lift", "Synthetic lift"]);
    assert_eq!(found[0]["heaviestWeightKg"], 50.0);
    assert_eq!(count(unlinked).await, 2);
    assert_eq!(count(requests).await, 1, "one request at a time");

    // Without that request, the list asks and the worker links both.
    forget().await;
    assert_eq!(list().await, before);
    assert_eq!(count(requests).await, 1, "the list asks");
    let until = Instant::now() + Duration::from_secs(20);
    while count(unlinked).await > 0 {
        assert!(Instant::now() < until, "nobody links");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(list().await, before);

    // Then there is nothing to ask for.
    forget().await;
    assert_eq!(list().await, before);
    assert_eq!(count(requests).await, 0);
}
