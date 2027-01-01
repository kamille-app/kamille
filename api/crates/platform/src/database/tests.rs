//! The helpers for queries, with the login of the reader. `api/parity/ci.sh` runs this
//! with `DATABASE_PREPARED_STATEMENTS` on and off.
use super::*;
use sea_orm::{ColumnTrait, QueryFilter, QueryOrder, QuerySelect};
use sqlx::postgres::PgPoolOptions;

mod plays {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(schema_name = "public", table_name = "kamille_api_music_plays")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: String,
        pub track_id: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

#[derive(Debug, FromRow, PartialEq)]
struct Named {
    name: String,
    number: Option<i32>,
}

/// How many statements with this text PostgreSQL keeps for the connection.
async fn kept(db: &mut PgConnection, text: &str) -> i64 {
    scalar("SELECT count(*) FROM pg_prepared_statements WHERE statement LIKE $1")
        .bind(text)
        .persistent(false)
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn each_helper_follows_the_setting_on_a_pool_and_in_a_transaction() {
    let password = env::var("READER_PARITY_DB_PASSWORD").unwrap();
    let port = env::var("PARITY_DB_PORT").unwrap();
    let url =
        format!("postgres://kamille_parity_reader:{password}@127.0.0.1:{port}/kamille_api_test");
    // One connection, so that all of this is about the same one.
    let pool = PgPoolOptions::new().max_connections(1);
    let pool = pool.connect(&url).await.unwrap();
    let songs = || {
        use plays::Column::{TrackId, UserId};
        plays::Entity::find()
            .select_only()
            .column(TrackId)
            .filter(UserId.eq("music-library"))
            .order_by_asc(TrackId)
            .limit(1)
    };
    let first: Vec<(String,)> = rows(&pool, songs()).await.unwrap();
    assert_eq!(first, [("Gone".to_owned(),)]);
    let both: (i32, String) = record("SELECT $1, $2")
        .bind(7)
        .bind("seven")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(both, (7, "seven".into()));

    // What a feature needs when several reads have to fit together.
    let snapshot = "BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY";
    let mut tx = pool.begin_with(snapshot).await.unwrap();
    let level: String = scalar("SELECT current_setting('transaction_isolation')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(level, "repeatable read");
    let again: Vec<(String,)> = rows(&mut *tx, songs()).await.unwrap();
    assert_eq!(again, first);
    let named: Vec<Named> =
        record("SELECT 'one' AS name, $1 AS number UNION ALL SELECT 'two', NULL")
            .bind(1)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let expected = [("one", Some(1)), ("two", None)];
    let expected = expected.map(|(name, number)| Named {
        name: name.into(),
        number,
    });
    assert_eq!(named, expected);
    // An answer that does not matter can be of any type, also of none.
    for ignored in ["SELECT pg_sleep(0)", "SELECT true", "SELECT 1, NULL::jsonb"] {
        command(ignored).execute(&mut *tx).await.unwrap();
    }
    for text in [
        "SELECT \"kamille_api_music_plays\"%",
        "SELECT $1, $2",
        "SELECT current_setting(%",
        "SELECT 'one'%",
        "SELECT pg_sleep(0)",
        "SELECT true",
        "SELECT 1, NULL::jsonb",
    ] {
        assert_eq!(kept(&mut tx, text).await, i64::from(*PREPARE), "{text}");
    }
    tx.commit().await.unwrap();
}
