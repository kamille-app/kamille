//! Save an already fetched catalogue page. No provider requests, account
//! identifiers, reading history, or credentials belong in this job.
use chrono::DateTime;
use serde_json::{Value, json};
use sqlx::PgPool;

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|v| !v.is_empty())
}

pub(super) fn integer(v: &Value) -> Option<i64> {
    v.as_f64()
        .filter(|f| f.fract() == 0. && f.abs() <= 9_007_199_254_740_991.)
        .map(|f| f as i64)
}

pub(super) fn facts(row: &Value) -> Option<Value> {
    let id = integer(&row["id"]).filter(|v| *v > 0)?;
    let title = text(&row["title"])?;
    let mut size = 0;
    let title = title
        .chars()
        .take_while(|c| {
            size += c.len_utf16();
            size <= 500
        })
        .collect::<String>();
    let authors = row["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .collect::<Vec<_>>();
    let mut result = json!({"id":id,"title":title,"authors":authors});
    for key in [
        "subtitle",
        "seriesName",
        "seriesPosition",
        "isbn10",
        "isbn13",
        "coverUrl",
        "slug",
    ] {
        result[key] = json!(text(&row[key]));
    }
    for key in [
        "pageCount",
        "audioSeconds",
        "releaseYear",
        "defaultEditionId",
    ] {
        result[key] = json!(integer(&row[key]));
    }
    Some(result)
}

pub(super) async fn run(db: &PgPool, data: &Value) -> bullmq::Result<Value> {
    let (mut saved, mut unchanged, mut failed) = (0, 0, 0);
    let fetched = data["fetchedAt"]
        .as_str()
        .and_then(|v| DateTime::parse_from_rfc3339(v).ok());
    if let Some(time) = fetched {
        for row in data["books"]
            .as_array()
            .into_iter()
            .flatten()
            .take(100)
            .filter_map(facts)
        {
            let result =
                sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_book_cache($1,$2,$3)")
                    .bind(row)
                    .bind(data["complete"] == true)
                    .bind(time.naive_utc())
                    .fetch_one(db)
                    .await;
            match result {
                Ok(true) => saved += 1,
                Ok(false) => unchanged += 1,
                Err(sqlx::Error::Database(e))
                    if e.code()
                        .is_some_and(|c| c.starts_with("22") || c.starts_with("23")) =>
                {
                    failed += 1
                }
                Err(_) => {
                    return Err(bullmq::Error::ProcessingError(
                        "catalogue storage unavailable".into(),
                    ));
                }
            }
        }
    }
    Ok(json!({"saved":saved,"unchanged":unchanged,"failed":failed}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_allowlist_and_utf16_bound() {
        let v = facts(
            &json!({"id":25,"title":format!(" {}😀","a".repeat(499)),"authors":[" A ",1,"",null],
            "pageCount":12.5,"privateNotes":"secret","userId":"someone"}),
        )
        .unwrap();
        assert_eq!(v["title"], "a".repeat(499));
        assert_eq!(v["authors"], json!(["A"]));
        assert!(v["pageCount"].is_null());
        assert!(v.get("privateNotes").is_none() && v.get("userId").is_none());
        assert!(facts(&json!({"id":1,"title":" "})).is_none());
    }
}
