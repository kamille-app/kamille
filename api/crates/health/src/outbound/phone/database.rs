//! What only a real database shows. `api/parity/ci.sh` runs this with the login of the
//! reader.
use super::*;
use sqlx::postgres::PgPoolOptions;
use std::{env, time::Duration};

/// The app sends a batch in halves after the third 500, and the same one again after a 503.
#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn only_a_statement_that_took_too_long_is_about_the_size() {
    let password = env::var("READER_PARITY_DB_PASSWORD").unwrap();
    let port = env::var("PARITY_DB_PORT").unwrap();
    let url =
        format!("postgres://kamille_parity_reader:{password}@127.0.0.1:{port}/kamille_api_test");
    let options = PgPoolOptions::new()
        .max_connections(1)
        // Opening the connection counts too, and a busy computer needs a while for it.
        .acquire_timeout(Duration::from_secs(2));
    let pool = options.connect(&url).await.unwrap();
    let ask = async |sql: &str| unless_too_long(scalar(sql).fetch_one(&pool).await);

    let only = pool.acquire().await.unwrap();
    let waited = ask("SELECT '{}'::jsonb").await;
    assert!(waited.is_err_and(|error| error.is_busy()));
    drop(only);
    assert_eq!(ask("SELECT '{}'::jsonb").await.unwrap(), Some(json!({})));
    let failed = ask("SELECT to_jsonb(1/0)").await;
    assert!(failed.is_err_and(|error| !error.is_busy()));
    let _: String = scalar("SELECT set_config('statement_timeout','1ms',false)")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        ask("SELECT to_jsonb(pg_sleep(1)::text)").await.unwrap(),
        None
    );
}
