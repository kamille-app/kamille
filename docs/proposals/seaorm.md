# Proposal: SeaORM in the feature crates

> **This is a proposal for discussion. Nothing here is decided, and no other part of the code follows it yet.**

The plan is to move database reads to SeaORM where that helps, and to keep SQLx for calls of SQL functions and for anything specific to PostgreSQL. This page has the rules that a feature crate would follow. They come from porting [three music reads](../../api/server/src/public/music/outbound/reads.rs), and `scripts/seaorm-spike.sh` shows what each one is based on.

## Where things go

```text
crates/<feature>/src/outbound/
├── entities/        one file per table or view, named after what it holds
│   └── plays.rs     Model, an empty Relation, an empty ActiveModelBehavior
└── reads.rs         the queries, as functions
```

- **Write entities by hand.** Name only the columns that some query of this feature reads. An entity is not a description of the table.
- **Never name a column that the login may not read.** One such column makes every plain `find()` and `count()` fail with "permission denied".
- **Each feature has its own entities,** also when two features read the same table. An entity never leaves `outbound`.
- **A view needs a primary key** as far as SeaORM is concerned. Name the columns that identify a row, with `auto_increment = false`.
- **Relations stay empty** until a query uses one.

## How a query looks

```rust
pub async fn plays(pool: &PgPool, /* … */) -> sqlx::Result<Vec<Play>> {
    select_plays(/* … */)      // builds the query, and has a test on its SQL
        .into_tuple()          // or .into_partial_model::<T>()
        .all(&orm(pool))
        .await
        .map_err(failure)
}
```

- **Pass a `&PgPool`,** and wrap it inside the function with `orm(pool)`. That uses the same connections, limits, timeouts and read-only setting. Never let SeaORM open a connection of its own.
- **Take the `Writer` or the reader pool explicitly,** as today. SeaORM does not know which login may do what.
- **Inside a transaction, stay with one library.** A SQLx transaction can not be handed to SeaORM. A change that also calls a SQL function is a SQLx transaction from start to end.
- **Name the columns.** Use `into_partial_model` with a struct for a row, or `select_only()` with `columns` for a pair or triple. A plain `find()` reads every column of the entity, also those that cost a count.
- **Return `sqlx::Error`,** converted with `failure`. The callers and the log then tell a time limit, a lock and a full pool apart as before. Never log a `DbErr` or `sqlx::Error` as text: it can hold a value that a person typed.
- **Give every list a complete order,** so that two rows never compare as equal.

## Types

| In PostgreSQL          | In the entity                                                                                         |
| ---------------------- | ----------------------------------------------------------------------------------------------------- |
| `timestamptz`          | `DateTimeUtc`                                                                                         |
| `timestamp`            | `DateTime`, without a zone. `DateTimeUtc` compiles and fails when it runs                             |
| `date`                 | `Date`                                                                                                |
| `uuid`                 | `Uuid`, with the feature `with-uuid`                                                                  |
| `jsonb`                | `Json`, with the feature `with-json`                                                                  |
| `text[]`               | `Vec<String>`                                                                                         |
| text with fixed values | `String`. With `DeriveActiveEnum`, one value that the enum does not know makes the whole query fail   |
| `numeric`              | `f64` with `#[sea_orm(select_as = "float8")]`, as the SQL here does today. Without it the query fails |
| `bigint`               | `i64`                                                                                                 |
| anything nullable      | `Option`. The compiler can not see a wrong one: check it against the table, or the joins of the view  |

## What stays in SQLx

- Every call of a SQL function. The writer and worker logins can only call functions.
- A change of several steps in one transaction, and row locks with `SKIP LOCKED`.
- `FILTER`, an `ORDER BY` inside an aggregate, and building JSON in the database. SeaORM 1.1 has none of them, so they become pieces of SQL in text.
- A query with several `WITH` parts. It can be built, but is then longer and harder to read than its SQL, and the names in it are still text.
- Anything where the exact SQL matters, such as a check of rights at startup.

If more than one expression needs `Expr::cust`, leave the query in SQL.

## Tests

- **A test on the SQL text** for every query with a condition in its construction. It needs no database.
- **A real database for the rest.** Rights, null values, types and order only show there. The HTTP tests of `api/parity/ci.sh` run with the real logins.
- **No `MockDatabase`.** It returns the rows it is given, so it shows none of that. Its feature also changes the type of a connection for every crate in the build.
- **Before a port, a test with enough rows:** at least two pages, two rows with the same time, and null values. With one play in the fixture, a port with the wrong order passed every HTTP test.

## Checklist for a review

1. Does each entity name only columns in `api/reader.json`, or in the rights of the login that is used?
2. Does the query name its columns? Is there a `find()`, `count()` or `exists()` on the whole entity?
3. Is every nullable column an `Option`, and every `timestamp` without a zone a `DateTime`?
4. Is the order complete? Are null values where they were?
5. Does the test on the SQL text cover each branch?
6. Is `EXPLAIN` the same as for the old SQL, with a realistic number of rows?
7. Do errors go through `failure`, and never into the log as text?
8. Did the port change what a route answers? Then say so in the pull request.

## Open questions

- **Prepared statements.** SeaORM 1.1 always prepares by name, so these queries do not follow `DATABASE_PREPARED_STATEMENTS=off`. Behind a connection pooler that shares connections per transaction they fail, unless the pooler keeps track of prepared statements. The sign-in check already has this limit. Judging by their source, SeaORM 2 with SQLx 0.9 can follow the setting, with a statement cache of size zero.
- **When to move to SeaORM 2.** It needs SQLx 0.9, so both move in one step. Moving first means that nothing is ported twice.
