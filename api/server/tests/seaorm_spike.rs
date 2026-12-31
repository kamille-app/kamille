//! What SeaORM does with the reader's pool, rights and types, next to the SQL it
//! would replace. scripts/seaorm-spike.sh prepares the database. A spike, not
//! part of CI: see docs/proposals/seaorm.md.
#[path = "../src/public/music/outbound/mod.rs"]
mod outbound;

use chrono::{DateTime, Duration as Days, Utc};
use outbound::reads::{self, Play, Position, failure, orm};
use sea_orm::{
    ActiveEnum, ColumnTrait, ConnectionTrait, DbBackend, DeriveActiveEnum, DerivePartialModel,
    EntityTrait, EnumIter, FromQueryResult, PaginatorTrait, QueryFilter, QuerySelect, QueryTrait,
    Statement, TransactionTrait, sea_query,
};
use sea_query_binder::{SqlxBinder, SqlxValues};
use serde_json::{Value, json};
use sqlx::{
    ConnectOptions, PgPool, Row,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

struct Counting;
static CALLS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

const PLAYS: &str = "SELECT played_at,track_id,expires_at FROM public.kamille_api_music_plays
           WHERE user_id=$1 AND binding=$2 AND played_at>$3
             AND ($4::timestamptz IS NULL OR played_at<$4 OR (played_at=$4 AND track_id<$5))
           ORDER BY played_at DESC,track_id DESC LIMIT $6";
const PLAYLISTS: &str = "SELECT playlist_id,jsonb_build_object(
            'listed',floor(extract(epoch FROM listed_until)*1000),
            'read',floor(extract(epoch FROM read_until)*1000),
            'count',item_count,'refused',refused,'complete',complete,'stored',stored)
         FROM public.kamille_api_music_playlists WHERE user_id=$1 AND binding=$2
         ORDER BY position NULLS FIRST,playlist_id";
const INSIGHTS: &str = "WITH own AS MATERIALIZED (
           SELECT binding,playlist_id,counted,song_id,added_at,expires_at
             FROM public.kamille_api_music_owned WHERE user_id=$1
         ), ranked AS (
           SELECT song_id,count(DISTINCT playlist_id) AS n,max(added_at) AS last_added,
                  min(expires_at) AS expiry,array_agg(DISTINCT playlist_id) AS held
             FROM own WHERE song_id IS NOT NULL
            GROUP BY song_id HAVING count(DISTINCT playlist_id)>1
            ORDER BY n DESC,last_added DESC NULLS LAST,song_id LIMIT 50
         )
         SELECT jsonb_build_object(
           'binding',(SELECT binding FROM public.kamille_api_music_playlists WHERE user_id=$1 AND playlist_id='liked-songs'),
           'ownPlaylists',count(DISTINCT playlist_id),
           'countedPlaylists',count(DISTINCT playlist_id) FILTER(WHERE counted),
           'songs',coalesce((SELECT jsonb_agg(jsonb_build_object(
             'id',song_id,'count',n,'playlists',held,'expiresAt',floor(extract(epoch FROM expiry)*1000))
             ORDER BY n DESC,last_added DESC NULLS LAST,song_id) FROM ranked),'[]'::jsonb)
         ) FROM own";

/// The reader pool of `main.rs`.
fn reader() -> (PgConnectOptions, PgPoolOptions) {
    let setting = |name: &str| std::env::var(name).unwrap();
    let options = PgConnectOptions::new()
        .host("127.0.0.1")
        .port(setting("SPIKE_PORT").parse().unwrap())
        .username("spike_reader")
        .password(&setting("SPIKE_PASSWORD"))
        .database("postgres")
        .application_name("kamille-api")
        .options([
            ("timezone", "UTC"),
            ("plan_cache_mode", "force_custom_plan"),
            ("statement_timeout", "3500"),
            ("default_transaction_read_only", "on"),
        ])
        .disable_statement_logging();
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(2));
    (options, pool)
}
async fn pool() -> PgPool {
    let (options, pool) = reader();
    pool.connect_with(options).await.unwrap()
}
async fn binding(pool: &PgPool, user: &str) -> String {
    sqlx::query_scalar("SELECT binding FROM public.kamille_api_music_playlists WHERE user_id=$1 AND playlist_id='liked-songs'")
        .bind(user).fetch_one(pool).await.unwrap()
}
fn code(error: &sqlx::Error) -> String {
    match error.as_database_error().and_then(|e| e.code()) {
        Some(code) => code.into_owned(),
        None => format!("{error:?}"),
    }
}
async fn text(db: &impl ConnectionTrait, sql: &str) -> Result<String, sea_orm::DbErr> {
    db.query_one(Statement::from_string(DbBackend::Postgres, sql))
        .await?
        .unwrap()
        .try_get_by_index(0)
}

async fn plays_by_hand(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: i64,
) -> Vec<Play> {
    sqlx::query_as(PLAYS)
        .bind(user)
        .bind(binding)
        .bind(since)
        .bind(before.map(|p| p.0))
        .bind(before.and_then(|p| p.1))
        .bind(limit)
        .persistent(true)
        .fetch_all(pool)
        .await
        .unwrap()
}
async fn playlists_by_hand(pool: &PgPool, user: &str, binding: &str) -> Vec<(String, Value)> {
    sqlx::query_as(PLAYLISTS)
        .bind(user)
        .bind(binding)
        .fetch_all(pool)
        .await
        .unwrap()
}
async fn insights_by_hand(pool: &PgPool, user: &str) -> Value {
    sqlx::query_scalar(INSIGHTS)
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// SeaORM writes the statement, SQLx runs it.
async fn plays_mixed(
    pool: &PgPool,
    user: &str,
    binding: &str,
    since: DateTime<Utc>,
    before: Option<Position<'_>>,
    limit: u64,
    prepare: bool,
) -> sqlx::Result<Vec<Play>> {
    let (sql, values) = reads::select_plays(user, binding, since, before, limit)
        .into_query()
        .build_sqlx(sea_query::PostgresQueryBuilder);
    sqlx::query_as_with(&sql, values)
        .persistent(prepare)
        .fetch_all(pool)
        .await
}

/// The query that the plan leaves in SQLx, with everything the builder offers.
/// The builder has no FILTER, no ORDER BY inside an aggregate and no JSONB.
fn insights(user: &str) -> sea_query::WithQuery {
    use sea_query::{
        Alias, CommonTableExpression, Expr, Func, NullOrdering, Order, Query, WithClause,
        extension::postgres::PgFunc,
    };
    let col = |name: &str| Expr::col(Alias::new(name));
    let name = Alias::new;
    let own = Query::select()
        .columns(
            [
                "binding",
                "playlist_id",
                "counted",
                "song_id",
                "added_at",
                "expires_at",
            ]
            .map(name),
        )
        .from((name("public"), name("kamille_api_music_owned")))
        .and_where(col("user_id").eq(user))
        .to_owned();
    let ranked = Query::select()
        .column(name("song_id"))
        .expr_as(col("playlist_id").count_distinct(), name("n"))
        .expr_as(col("added_at").max(), name("last_added"))
        .expr_as(col("expires_at").min(), name("expiry"))
        .expr_as(PgFunc::array_agg_distinct(col("playlist_id")), name("held"))
        .from(name("own"))
        .and_where(col("song_id").is_not_null())
        .group_by_col(name("song_id"))
        .and_having(sea_query::ExprTrait::gt(
            col("playlist_id").count_distinct(),
            1,
        ))
        .order_by(name("n"), Order::Desc)
        .order_by_with_nulls(name("last_added"), Order::Desc, NullOrdering::Last)
        .order_by(name("song_id"), Order::Asc)
        .limit(50)
        .to_owned();
    let binding = Query::select()
        .column(name("binding"))
        .from((name("public"), name("kamille_api_music_playlists")))
        .and_where(col("user_id").eq(user))
        .and_where(col("playlist_id").eq("liked-songs"))
        .to_owned();
    let songs = Query::select()
        .expr(Expr::cust(
            "jsonb_agg(jsonb_build_object('id',song_id,'count',n,'playlists',held,
               'expiresAt',floor(extract(epoch FROM expiry)*1000))
               ORDER BY n DESC,last_added DESC NULLS LAST,song_id)",
        ))
        .from(name("ranked"))
        .to_owned();
    let query = Query::select()
        .expr(
            Func::cust(name("jsonb_build_object")).args([
                Expr::val("binding").into(),
                sea_query::SimpleExpr::SubQuery(None, Box::new(binding.into_sub_query_statement())),
                Expr::val("ownPlaylists").into(),
                col("playlist_id").count_distinct(),
                Expr::val("countedPlaylists").into(),
                Expr::cust("count(DISTINCT playlist_id) FILTER(WHERE counted)"),
                Expr::val("songs").into(),
                Func::coalesce([
                    sea_query::SimpleExpr::SubQuery(
                        None,
                        Box::new(songs.into_sub_query_statement()),
                    ),
                    Expr::cust("'[]'::jsonb"),
                ])
                .into(),
            ]),
        )
        .from(name("own"))
        .to_owned();
    let mut with = WithClause::new();
    with.cte(
        CommonTableExpression::new()
            .table_name(name("own"))
            .query(own)
            .materialized(true)
            .to_owned(),
    )
    .cte(
        CommonTableExpression::new()
            .table_name(name("ranked"))
            .query(ranked)
            .to_owned(),
    );
    query.with(with)
}
async fn insights_built(pool: &PgPool, user: &str) -> Value {
    let statement = DbBackend::Postgres.build(&insights(user));
    let row = orm(pool).query_one(statement).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn same_answers() {
    let pool = pool().await;
    let since = Utc::now() - Days::days(29);
    for user in ["big", "user-7", "nobody"] {
        let binding = match user {
            "nobody" => "none".into(),
            _ => binding(&pool, user).await,
        };
        let mut before: Option<(DateTime<Utc>, String)> = None;
        let mut pages = 0;
        for limit in [101, 12, 31, 1].into_iter().cycle().take(40) {
            for track in [true, false] {
                let place = before
                    .as_ref()
                    .map(|(at, id)| (*at, track.then_some(id.as_str())));
                let hand = plays_by_hand(&pool, user, &binding, since, place, limit).await;
                let port = reads::plays(&pool, user, &binding, since, place, limit as u64);
                assert_eq!(port.await.unwrap(), hand);
                let mixed =
                    plays_mixed(&pool, user, &binding, since, place, limit as u64, false).await;
                assert_eq!(mixed.unwrap(), hand);
                if track {
                    before = hand.last().map(|(at, id, _)| (*at, id.clone()));
                }
                pages += 1;
            }
        }
        let hand = playlists_by_hand(&pool, user, &binding).await;
        let mut port = reads::playlists(&pool, user, &binding).await.unwrap();
        for (_, state) in &mut port {
            assert!(
                state
                    .as_object_mut()
                    .unwrap()
                    .remove("refreshing")
                    .is_some()
            );
        }
        assert_eq!(port, hand);
        assert_eq!(
            insights_built(&pool, user).await,
            insights_by_hand(&pool, user).await
        );
        let sharing: Option<(bool, Option<bool>)> = sqlx::query_as(
            "SELECT shares_playlists, liked_enabled FROM public.kamille_api_music_connection
              WHERE user_id = $1 AND status = 'connected'",
        )
        .bind(user)
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert_eq!(reads::sharing(&pool, user).await.unwrap(), sharing);
        println!(
            "{user}: {pages} pages, {} playlists and the insights are equal",
            hand.len()
        );
    }
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn a_pools_and_g_errors() {
    let pool = pool().await;
    let db = orm(&pool);
    for (name, wanted) in [
        ("transaction_read_only", "on"),
        ("statement_timeout", "3500ms"),
        ("plan_cache_mode", "force_custom_plan"),
        ("TimeZone", "UTC"),
        ("application_name", "kamille-api"),
    ] {
        let found = text(&db, &format!("SHOW {name}")).await.unwrap();
        println!("SHOW {name}: {found}");
        assert_eq!(found, wanted);
    }
    let tx = db.begin().await.unwrap();
    assert_eq!(text(&tx, "SHOW transaction_read_only").await.unwrap(), "on");
    let write = tx
        .execute_unprepared("CREATE TEMP TABLE no(a int)")
        .await
        .unwrap_err();
    println!("a write in a SeaORM transaction: {}", code(&failure(write)));
    drop(tx);

    // Both draw on the same three connections.
    let mut held = Vec::new();
    for _ in 0..3 {
        held.push(pool.acquire().await.unwrap());
    }
    let started = Instant::now();
    let error = text(&db, "SELECT 'x'").await.unwrap_err();
    println!(
        "no free connection after {:?}: {error:?}",
        started.elapsed()
    );
    assert!(started.elapsed() >= Duration::from_secs(2));
    assert!(matches!(failure(error), sqlx::Error::PoolTimedOut));
    drop(held);

    let started = Instant::now();
    let error = text(&db, "SELECT pg_sleep(9)::text").await.unwrap_err();
    println!("too slow after {:?}: {error}", started.elapsed());
    assert_eq!(code(&failure(error)), "57014");
    let error = text(&db, "SELECT public.spike_busy()::text")
        .await
        .unwrap_err();
    assert!(error.sql_err().is_none());
    assert_eq!(code(&failure(error)), "K0007");
    let error = text(&db, "SELECT 'private words'::integer::text")
        .await
        .unwrap_err();
    println!("the text of an error: {error}");
    pool.close().await;
    let error = text(&db, "SELECT 'x'").await.unwrap_err();
    assert!(matches!(failure(error), sqlx::Error::PoolClosed));
}

mod files {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(schema_name = "public", table_name = "storage_files")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub user_id: Option<String>,
        pub folder: String,
        pub size_bytes: Option<i64>,
        /// The reader login may not read this one.
        pub key: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}
#[derive(Debug, FromQueryResult, DerivePartialModel)]
#[sea_orm(entity = "files::Entity")]
struct File {
    folder: String,
    size_bytes: Option<i64>,
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn b_columns() {
    let db = orm(&pool().await);
    let all = files::Entity::find().filter(files::Column::UserId.eq("big"));
    println!("find(): {}", all.build(DbBackend::Postgres).sql);
    println!("  {}", all.clone().all(&db).await.unwrap_err());
    println!("count(): {}", all.clone().count(&db).await.unwrap_err());
    let some = all
        .clone()
        .into_partial_model::<File>()
        .all(&db)
        .await
        .unwrap();
    println!("partial model: {some:?}");
    assert_eq!(
        (some[0].folder.as_str(), some[0].size_bytes),
        ("f", Some(3))
    );
    let narrow = all.clone().select_only().column(files::Column::Id);
    println!(
        "select_only().count(): {}",
        narrow.count(&db).await.unwrap()
    );
    let filtered = files::Entity::find()
        .filter(files::Column::Key.eq("k"))
        .into_partial_model::<File>();
    println!("filter on it: {}", filtered.all(&db).await.unwrap_err());
}

async fn statements(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM pg_prepared_statements")
        .persistent(false)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn c_prepared_statements() {
    let one = |options: PgConnectOptions| async {
        reader()
            .1
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap()
    };
    let since = Utc::now() - Days::days(1);
    let port = |pool: PgPool| async move {
        reads::plays(&pool, "big", "x", since, None, 5)
            .await
            .map(|_| ())
    };
    let pool = one(reader().0).await;
    for _ in 0..5 {
        plays_mixed(&pool, "big", "x", since, None, 5, false)
            .await
            .unwrap();
    }
    println!(
        "kept on the server after five unprepared runs through SQLx: {}",
        statements(&pool).await
    );
    assert_eq!(statements(&pool).await, 0);
    for _ in 0..5 {
        port(pool.clone()).await.unwrap();
    }
    println!("and after five through SeaORM: {}", statements(&pool).await);
    assert_eq!(statements(&pool).await, 1);

    let pool = one(reader().0.statement_cache_capacity(0)).await;
    for _ in 0..50 {
        port(pool.clone()).await.unwrap();
    }
    println!(
        "with statement_cache_capacity(0), after fifty: {}",
        statements(&pool).await
    );
    assert_eq!(statements(&pool).await, 50);

    // A transaction pooler hands one server connection to several clients. SQLx
    // numbers its statements from one in each client, so their names meet.
    let pool = one(reader().0).await;
    sqlx::raw_sql("PREPARE sqlx_s_1 AS SELECT 1")
        .execute(&pool)
        .await
        .unwrap();
    plays_mixed(&pool, "big", "x", since, None, 5, false)
        .await
        .unwrap();
    let error = port(pool.clone()).await.unwrap_err();
    println!("the statement of another client is there: {error}");
    assert_eq!(code(&error), "42P05");
}

/// The names of the plan's steps, with the index and the conditions, not the costs.
fn shape(plan: &Value, depth: usize, out: &mut Vec<String>) {
    let mut line = " ".repeat(depth) + plan["Node Type"].as_str().unwrap();
    for key in ["Index Name", "Relation Name", "Sort Key", "Index Cond"] {
        if let Some(value) = plan.get(key) {
            line += &format!(" | {key}: {value}");
        }
    }
    out.push(line);
    for child in plan["Plans"].as_array().into_iter().flatten() {
        shape(child, depth + 1, out);
    }
}
async fn explain(pool: &PgPool, sql: &str, values: SqlxValues) -> (Vec<String>, f64, i64) {
    let sql = format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {sql}");
    let row = sqlx::query_with(&sql, values)
        .fetch_one(pool)
        .await
        .unwrap();
    let plan: Value = row.get(0);
    let plan = &plan[0]["Plan"];
    let mut lines = Vec::new();
    shape(plan, 0, &mut lines);
    let pages =
        plan["Shared Hit Blocks"].as_i64().unwrap() + plan["Shared Read Blocks"].as_i64().unwrap();
    (lines, plan["Total Cost"].as_f64().unwrap(), pages)
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn d_plans() {
    let pool = pool().await;
    let user = "big";
    let binding = binding(&pool, user).await;
    let since = Utc::now() - Days::days(29);
    let first = plays_by_hand(&pool, user, &binding, since, None, 101).await;
    let (at, id, _) = &first[99];
    let builder = || sea_query::PostgresQueryBuilder;
    let hand = |before: Option<Position<'_>>| {
        SqlxValues(sea_query::Values(vec![
            user.into(),
            binding.as_str().into(),
            since.into(),
            before.map(|p| p.0).into(),
            before.and_then(|p| p.1).map(str::to_owned).into(),
            101i64.into(),
        ]))
    };
    let mut cases = Vec::new();
    for (name, before) in [
        ("plays, first page", None),
        ("plays, after a moment", Some((*at, None))),
        ("plays, after a song", Some((*at, Some(id.as_str())))),
    ] {
        let built = reads::select_plays(user, &binding, since, before, 101);
        cases.push((
            name,
            PLAYS,
            hand(before),
            built.into_query().build_sqlx(builder()),
        ));
    }
    let partial = {
        use outbound::entities::playlists::Column as C;
        // What into_partial_model asks for.
        reads::select_playlists(user, &binding)
            .select_only()
            .columns([
                C::PlaylistId,
                C::ListedUntil,
                C::ReadUntil,
                C::ItemCount,
                C::Refused,
                C::Complete,
                C::Refreshing,
                C::Stored,
            ])
    };
    // The count of stored songs, asked for or not.
    use outbound::entities::playlists::Column as C;
    let ids = reads::select_playlists(user, &binding)
        .select_only()
        .column(C::PlaylistId);
    let whole = reads::select_playlists(user, &binding);
    for (name, select) in [("playlist ids only", ids), ("find(), every column", whole)] {
        let (sql, args) = select.into_query().build_sqlx(builder());
        let (lines, cost, pages) = explain(&pool, &sql, args).await;
        let counts = lines.iter().any(|line| line.contains("Aggregate"));
        println!("{name}: cost {cost}, {pages} pages, counts songs: {counts}");
    }
    let values = |list: &[&str]| {
        SqlxValues(sea_query::Values(
            list.iter().map(|v| (*v).into()).collect(),
        ))
    };
    cases.push((
        "playlists",
        PLAYLISTS,
        values(&[user, &binding]),
        partial.into_query().build_sqlx(builder()),
    ));
    cases.push((
        "insights",
        INSIGHTS,
        values(&[user]),
        insights(user).build_sqlx(builder()),
    ));
    for (name, sql, bound, (built, args)) in cases {
        let (old, old_cost, old_pages) = explain(&pool, sql, bound).await;
        let (new, new_cost, new_pages) = explain(&pool, &built, args).await;
        println!("\n## {name}\n{built}");
        println!(
            "by hand: cost {old_cost}, {old_pages} pages. SeaORM: cost {new_cost}, {new_pages} pages"
        );
        if old == new {
            println!("the same plan:\n{}", new.join("\n"));
        } else {
            println!("BY HAND\n{}\nSEAORM\n{}", old.join("\n"), new.join("\n"));
        }
    }
}

#[derive(Clone, Debug, PartialEq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "String", db_type = "Text")]
enum Kind {
    #[sea_orm(string_value = "connected")]
    Connected,
    #[sea_orm(string_value = "error")]
    Error,
}
#[derive(Clone, Debug, PartialEq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "String", db_type = "Text")]
enum Narrow {
    #[sea_orm(string_value = "error")]
    Error,
}
mod types {
    use super::Kind;
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(schema_name = "public", table_name = "spike_types")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub at: DateTimeUtc,
        pub local: DateTime,
        pub day: Date,
        pub doc: Json,
        pub tags: Vec<String>,
        pub kind: Kind,
        #[sea_orm(select_as = "float8")]
        pub amount: f64,
        pub total: Option<i64>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn e_types() {
    use types::Column as C;
    let pool = pool().await;
    let db = orm(&pool);
    let found = types::Entity::find()
        .filter(C::Kind.eq(Kind::Connected))
        .filter(C::Local.lt(Utc::now().naive_utc()))
        .filter(C::Id.is_in([
            uuid::Uuid::from_u128(1),
            uuid::Uuid::from_u128(0x4000_8000_0000_0000_0001),
        ]))
        .all(&db)
        .await
        .unwrap();
    println!("{found:#?}");
    assert_eq!(found[0].doc, json!({"n":0.1,"big":12345678901234567u64}));
    assert_eq!((found[0].amount, found[0].total), (12345678.9, None));
    println!("{}", types::Entity::find().build(DbBackend::Postgres).sql);
    let one = |column: C| types::Entity::find().select_only().column(column);
    let error = one(C::Kind)
        .into_tuple::<Narrow>()
        .all(&db)
        .await
        .unwrap_err();
    println!("a value the enum does not know: {error:?}");
    println!("known: {:?}", Narrow::Error.to_value());
    let error = one(C::Local)
        .into_tuple::<DateTime<Utc>>()
        .all(&db)
        .await
        .unwrap_err();
    println!("a column without a zone read as UTC: {error}");
    let raw = types::Entity::find()
        .select_only()
        .column_as(sea_query::Expr::col(C::Amount), "amount");
    let error = raw.into_tuple::<f64>().all(&db).await.unwrap_err();
    println!("numeric without a cast: {error}");
    let error = one(C::Total)
        .into_tuple::<i64>()
        .all(&db)
        .await
        .unwrap_err();
    println!("null into a plain number: {error}");
    let error = one(C::Total).into_tuple::<Option<i32>>().all(&db).await;
    println!("bigint into i32, when it is null: {error:?}");
}

fn report(name: &str, times: &mut [u128], calls: u64, bytes: u64) {
    times.sort_unstable();
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize] as f64 / 1000.;
    let mean = times.iter().sum::<u128>() as f64 / times.len() as f64 / 1000.;
    let runs = times.len() as u64;
    println!(
        "{name:<34} {runs:>5} runs  p50 {:>8.1}  p95 {:>8.1}  mean {mean:>8.1} µs  {:>6} allocations  {:>8} bytes",
        at(0.5),
        at(0.95),
        calls / runs,
        bytes / runs,
    );
}

/// Run the versions of one query in turn, so that they share every disturbance.
macro_rules! race {
    ($runs:expr, $($name:literal => $work:expr),+ $(,)?) => {{
        $(let _ = $work;)+
        let names = [$($name),+];
        let mut results = names.map(|_| (Vec::new(), 0u64, 0u64));
        for _ in 0..$runs {
            let mut turn = results.iter_mut();
            $({
                let slot = turn.next().unwrap();
                let (calls, bytes) = (CALLS.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed));
                let started = Instant::now();
                let answer = $work;
                slot.0.push(started.elapsed().as_nanos());
                slot.1 += CALLS.load(Ordering::Relaxed) - calls;
                slot.2 += BYTES.load(Ordering::Relaxed) - bytes;
                std::hint::black_box(answer);
            })+
        }
        for (name, (mut times, calls, bytes)) in names.into_iter().zip(results) {
            report(name, &mut times, calls, bytes);
        }
    }};
}

#[tokio::test]
#[ignore = "scripts/seaorm-spike.sh"]
async fn timings() {
    let pool = pool().await;
    let user = "big";
    let binding = binding(&pool, user).await;
    let binding = binding.as_str();
    let since = Utc::now() - Days::days(29);
    let first = plays_by_hand(&pool, user, binding, since, None, 101).await;
    let place = Some((first[99].0, Some(first[99].1.as_str())));
    race!(5000,
        "plays 12: by hand" => plays_by_hand(&pool, user, binding, since, None, 12).await,
        "plays 12: SeaORM" => reads::plays(&pool, user, binding, since, None, 12).await.unwrap(),
        "plays 12: built, run by SQLx" => plays_mixed(&pool, user, binding, since, None, 12, true).await.unwrap(),
    );
    race!(5000,
        "plays 101, page 2: by hand" => plays_by_hand(&pool, user, binding, since, place, 101).await,
        "plays 101, page 2: SeaORM" => reads::plays(&pool, user, binding, since, place, 101).await.unwrap(),
        "plays 101, page 2: built, SQLx" => plays_mixed(&pool, user, binding, since, place, 101, true).await.unwrap(),
    );
    race!(2000,
        "200 playlists: by hand" => playlists_by_hand(&pool, user, binding).await,
        "200 playlists: SeaORM" => reads::playlists(&pool, user, binding).await.unwrap(),
    );
    race!(200,
        "insights: by hand" => insights_by_hand(&pool, user).await,
        "insights: built" => insights_built(&pool, user).await,
        "insights: rows to Rust" => own_rows(&pool, user).await,
    );
}

type Own = (
    String,
    bool,
    Option<String>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);
/// The simple alternative: read the rows, and count them here.
async fn own_rows(pool: &PgPool, user: &str) -> usize {
    use sea_query::Alias;
    let query = sea_query::Query::select()
        .columns(
            [
                "playlist_id",
                "counted",
                "song_id",
                "added_at",
                "expires_at",
            ]
            .map(Alias::new),
        )
        .from((Alias::new("public"), Alias::new("kamille_api_music_owned")))
        .and_where(sea_query::Expr::col(Alias::new("user_id")).eq(user))
        .to_owned();
    let (sql, values) = query.build_sqlx(sea_query::PostgresQueryBuilder);
    let rows: Vec<Own> = sqlx::query_as_with(&sql, values)
        .fetch_all(pool)
        .await
        .unwrap();
    let mut held = std::collections::HashMap::<&str, std::collections::BTreeSet<&str>>::new();
    for (list, _, song, _, _) in &rows {
        if let Some(song) = song {
            held.entry(song).or_default().insert(list);
        }
    }
    held.values().filter(|lists| lists.len() > 1).count()
}
