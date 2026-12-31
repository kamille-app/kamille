//! Fill the archive, one page of rows and one photo at a time.
use super::{
    Ticket,
    archive::{Archive, Chunk, Stop, cell},
    tables::{PHOTOS, Photos, TABLES, Table},
};
use crate::public::{Writer, files};
use crate::{ApiError, database::PREPARE};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{io, time::Duration};
use tokio::sync::mpsc::Sender;
use uuid::Uuid;

/// Raise this when a file or column is renamed or removed, or its meaning
/// changes. New files and columns keep the number.
pub(super) const VERSION: u32 = 1;
const PAGE: i64 = 500;
/// Uploads are smaller. Older files can be larger.
const MAX_PHOTO: usize = 32 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(60 * 60);

const LEFT_OUT: &[(&str, &str)] = &[
    (
        "Strava activities",
        "Kamille may keep them only while Strava is connected and shows them only to you. Download them from Strava, under Settings, My Account.",
    ),
    (
        "Spotify data",
        "Kamille keeps it for a short time only. Download it from Spotify, under Account privacy.",
    ),
    (
        "Google Calendar events",
        "They are a copy of a few weeks from your Google account. Download them from Google Takeout.",
    ),
    (
        "Passwords, sessions, access keys and connector tokens",
        "They protect your account and have no use elsewhere.",
    ),
    (
        "What other people wrote or shared",
        "Such as comments on your posts. It belongs to them.",
    ),
    (
        "Items you deleted",
        "Kamille may still hold them until your account is deleted.",
    ),
    (
        "Books, films, recipes, WHOOP, GitHub, friends and your own comments",
        "This version does not include them yet.",
    ),
];

type Row = (String, String, Value);

async fn page(
    pool: &PgPool,
    sql: &str,
    user: &str,
    after: Option<&(String, String)>,
) -> Result<Vec<Row>, sqlx::Error> {
    let sql = format!(
        r#"SELECT sort,id,row FROM ({sql}) t
           WHERE $2::text IS NULL OR (sort COLLATE "C",id COLLATE "C")>($2,$3)
           ORDER BY sort COLLATE "C",id COLLATE "C" LIMIT {PAGE}"#
    );
    sqlx::query_as(&sql)
        .bind(user)
        .bind(after.map(|(sort, _)| sort))
        .bind(after.map(|(_, id)| id))
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
}

/// All rows of a query, without holding a connection between the pages.
struct Rows<'a> {
    pool: &'a PgPool,
    user: &'a str,
    sql: &'a str,
    after: Option<(String, String)>,
    done: bool,
}
impl<'a> Rows<'a> {
    fn new(pool: &'a PgPool, user: &'a str, sql: &'a str) -> Self {
        Self {
            pool,
            user,
            sql,
            after: None,
            done: false,
        }
    }
    async fn next(&mut self) -> Result<Option<Vec<Value>>, Stop> {
        if self.done {
            return Ok(None);
        }
        let rows = page(self.pool, self.sql, self.user, self.after.as_ref())
            .await
            .map_err(|e| {
                ApiError::log_database_error(e);
                Stop::Database
            })?;
        self.done = (rows.len() as i64) < PAGE;
        if let Some((sort, id, _)) = rows.last() {
            self.after = Some((sort.clone(), id.clone()));
        }
        Ok(Some(rows.into_iter().map(|(_, _, row)| row).collect()))
    }
}

pub(super) async fn photo_bytes(pool: &PgPool, user: &str) -> Result<i64, sqlx::Error> {
    let mut total = 0;
    for photos in PHOTOS {
        let sql = format!(
            "SELECT coalesce(sum((row->>'bytes')::bigint),0)::bigint FROM ({}) t",
            photos.sql
        );
        total += sqlx::query_scalar::<_, i64>(&sql)
            .bind(user)
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await?;
    }
    Ok(total)
}

fn line(cells: impl Iterator<Item = String>) -> String {
    let mut line = cells.collect::<Vec<_>>().join(",");
    line.push_str("\r\n");
    line
}

fn csv_row(columns: &[&str], row: &Value) -> String {
    line(columns.iter().map(|column| cell(&row[*column])))
}

/// `serde_json` sorts the keys. Keep the order of the columns instead.
fn object(columns: &[&str], row: &Value) -> String {
    let fields = columns
        .iter()
        .map(|column| format!("{}: {}", json!(column), row[*column]))
        .collect::<Vec<_>>();
    format!("  {{{}}}", fields.join(", "))
}

struct Contents(Vec<Value>);
impl Contents {
    fn add(&mut self, path: &str, about: &str, rows: usize) {
        self.0
            .push(json!({"path": path, "about": about, "rows": rows}));
    }
}

async fn table(
    archive: &mut Archive,
    contents: &mut Contents,
    pool: &PgPool,
    user: &str,
    table: &Table,
) -> Result<(), Stop> {
    let csv = table.path.ends_with(".csv");
    let mut rows = Rows::new(pool, user, table.sql);
    let mut count = 0;
    archive.text(table.path)?;
    let head = if csv {
        line(table.columns.iter().map(|column| (*column).to_owned()))
    } else {
        "[".to_owned()
    };
    archive.write(head.as_bytes()).await?;
    while let Some(page) = rows.next().await? {
        let mut text = String::new();
        for row in &page {
            if csv {
                text.push_str(&csv_row(table.columns, row));
            } else {
                text.push_str(if count == 0 { "\n" } else { ",\n" });
                text.push_str(&object(table.columns, row));
            }
            count += 1;
        }
        archive.write(text.as_bytes()).await?;
    }
    if !csv {
        archive.write(b"\n]\n").await?;
    }
    contents.add(table.path, table.about, count);
    Ok(())
}

fn extension(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/heic" => "heic",
        "image/heif" => "heif",
        _ => "bin",
    }
}

/// The path of a photo in the archive and its bytes. A short storage failure
/// must not cost the person the whole download.
async fn fetch(
    writer: &Writer,
    user: &str,
    folder: &str,
    row: &Value,
) -> Option<(String, Vec<u8>)> {
    let id = row["file_id"].as_str()?.parse::<Uuid>().ok()?;
    let (key, mime) = files::own(writer, user, id).await?;
    let mut bytes = files::download(&key, MAX_PHOTO).await;
    if bytes.is_err() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        bytes = files::download(&key, MAX_PHOTO).await;
    }
    let name = format!(
        "{folder}/{}_{id}.{}",
        row["day"].as_str()?,
        extension(&mime)
    );
    Some((name, bytes.ok()?))
}

/// Returns how many photos could not be read.
async fn photos(
    archive: &mut Archive,
    contents: &mut Contents,
    pool: &PgPool,
    writer: &Writer,
    user: &str,
    photos: &Photos,
) -> Result<usize, Stop> {
    let mut rows = Rows::new(pool, user, photos.sql);
    let (mut list, mut count, mut missing) = (String::new(), 0, 0);
    list.push_str(&line(photos.columns.iter().map(|c| (*c).to_owned())));
    while let Some(page) = rows.next().await? {
        for mut row in page {
            count += 1;
            if let Some((path, bytes)) = fetch(writer, user, photos.folder, &row).await {
                archive.photo(&path, &bytes).await?;
                let name = path.rsplit('/').next().unwrap_or_default();
                row["file"] = json!(name);
            } else {
                missing += 1;
                row["file"] = json!("");
            }
            list.push_str(&csv_row(photos.columns, &row));
        }
    }
    archive.text(photos.list)?;
    archive.write(list.as_bytes()).await?;
    contents.add(photos.list, photos.about, count);
    Ok(missing)
}

fn read_me(contents: &Contents, made: &str, photos: bool, missing: usize) -> String {
    let mut text = format!(
        "Your data from Kamille\n======================\n\nMade: {made}\nServer: {}\nFormat version: {VERSION}\n\n\
         Files that end in .csv open in a spreadsheet. If special characters look\n\
         wrong, import the file and choose UTF-8. Files that end in .json are for\n\
         programs, and open in any text editor.\n\n\
         - Times are in UTC, dates and food times are in your own time zone.\n\
         - Weights are in kilograms and distances in meters, whatever you see in Kamille.\n\
         - In a .csv file, a text that starts with = + - @ or ' has an extra ' in front.\n\
         \x20 This stops a spreadsheet from running it. Take one ' away for the exact text.\n\n\
         What is inside\n--------------\n\n",
        kamille_api::origin::public()
    );
    for file in &contents.0 {
        text.push_str(&format!(
            "{} ({} {})\n    {}\n",
            file["path"].as_str().unwrap_or_default(),
            file["rows"],
            if file["rows"] == 1 { "row" } else { "rows" },
            file["about"].as_str().unwrap_or_default(),
        ));
    }
    if !photos {
        text.push_str("\nYou chose to leave out your photos.\n");
    }
    if missing > 0 {
        text.push_str(&format!(
            "\n{missing} photos could not be read. They have no file name in photos.csv.\n\
             Download your data again later.\n"
        ));
    }
    text.push_str("\nWhat is left out\n----------------\n\n");
    for (what, why) in LEFT_OUT {
        text.push_str(&format!("{what}\n    {why}\n"));
    }
    text
}

async fn fill(
    mut archive: Archive,
    pool: &PgPool,
    writer: &Writer,
    ticket: &Ticket,
) -> Result<u64, Stop> {
    let user = ticket.user.as_str();
    let made = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let mut contents = Contents(Vec::new());
    let mut missing = 0;

    let known = ["name", "username", "email"];
    let account: Map<String, Value> = known
        .iter()
        .map(|key| ((*key).to_owned(), ticket.account[*key].clone()))
        .collect();
    archive.text("account/account.json")?;
    let account = serde_json::to_vec_pretty(&account).map_err(|_| Stop::Write)?;
    archive.write(&account).await?;
    contents.add(
        "account/account.json",
        "Your name, username and email address.",
        1,
    );

    for entry in TABLES {
        table(&mut archive, &mut contents, pool, user, entry).await?;
    }
    if ticket.photos {
        for area in PHOTOS {
            missing += photos(&mut archive, &mut contents, pool, writer, user, area).await?;
        }
    }

    let left_out = LEFT_OUT
        .iter()
        .map(|(what, why)| json!({"what": what, "why": why}))
        .collect::<Vec<_>>();
    let manifest = json!({
        "format": "kamille-export", "version": VERSION, "made": made,
        "server": kamille_api::origin::public(), "photos": ticket.photos, "missingPhotos": missing,
        "files": contents.0, "leftOut": left_out,
    });
    archive.text("manifest.json")?;
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(|_| Stop::Write)?;
    archive.write(&manifest).await?;
    archive.text("README.txt")?;
    let text = read_me(&contents, &made, ticket.photos, missing);
    archive.write(text.as_bytes()).await?;
    archive.finish().await
}

pub(super) async fn run(pool: PgPool, writer: Writer, ticket: Ticket, out: Sender<Chunk>) {
    let started = std::time::Instant::now();
    let work = fill(Archive::new(out.clone()), &pool, &writer, &ticket);
    let result = tokio::time::timeout(TIME_LIMIT, work).await;
    let seconds = started.elapsed().as_secs();
    match result {
        Ok(Ok(bytes)) => tracing::info!(bytes, seconds, "data export finished"),
        stopped => {
            let reason = match stopped {
                Ok(Err(Stop::Gone)) => "the browser stopped",
                Ok(Err(Stop::TooLarge)) => "too large",
                Ok(Err(Stop::Database)) => "database",
                Ok(_) => "archive",
                Err(_) => "too slow",
            };
            tracing::warn!(reason, seconds, "data export stopped");
            // Break the connection. A download that just ends looks complete.
            let _ = out.try_send(Err(io::Error::other("data export stopped")));
        }
    }
}
