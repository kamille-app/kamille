//! Read only the known CSV tables, in a fixed order independent of the ZIP.
//! A diary row is a watch, even when multiple rows share a film and date.
use super::csv;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Cursor, Read},
    sync::LazyLock,
};
use unicode_segmentation::UnicodeSegmentation;
use zip::ZipArchive;

const INVALID: &str = "This zip is not a Letterboxd export.";
const BROKEN: &str = "That zip is damaged.";
const ZIP: &str = "That file is not a zip.";
const LARGE: &str = "That zip contains a file that is too large.";
const FILES: [&str; 7] = [
    "diary.csv",
    "reviews.csv",
    "watched.csv",
    "ratings.csv",
    "likes/films.csv",
    "watchlist.csv",
    "profile.csv",
];

fn cut(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (i, part) in text.grapheme_indices(true) {
        let n = part.encode_utf16().count();
        if units + n > max {
            if max - units <= 64 {
                return &text[..i];
            }
            for (j, c) in part.char_indices() {
                units += c.len_utf16();
                if units > max {
                    return &text[..i + j];
                }
            }
        }
        units += n;
    }
    text
}

pub(super) fn parse(bytes: &[u8], name: &str) -> Result<Value, String> {
    if bytes.len() > 10 * 1024 * 1024 {
        return Err("That file is larger than 10 MB.".into());
    }
    if !bytes.starts_with(b"PK") {
        return Err(ZIP.into());
    }
    // Bound the central directory before the library allocates its index.
    let end = bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or(ZIP)?;
    let footer = bytes.get(end..end + 22).ok_or(ZIP)?;
    if end >= 20 && &bytes[end - 20..end - 16] == b"PK\x06\x07" {
        return Err("Kamille can't read this kind of zip. Choose the zip as Letterboxd sent it, or zip the folder again on your computer.".into());
    }
    let count = u16::from_le_bytes([footer[10], footer[11]]) as usize;
    if count > 500 {
        return Err("That zip has too many files.".into());
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ZIP)?;
    if archive.len() != count || archive.has_overlapping_entries().map_err(|_| ZIP)? {
        return Err(ZIP.into());
    }
    let mut total = 0;
    let mut entries = vec![];
    for i in 0..count {
        let file = archive.by_index_data(i).map_err(|_| ZIP)?;
        let path = file.name().map_err(|_| ZIP)?.into_owned();
        if path.starts_with('/')
            || path.contains(['\\', '\0'])
            || path.split('/').any(|s| s == "..")
        {
            return Err("That zip contains an unsafe file name.".into());
        }
        if file.size() > 8 * 1024 * 1024 {
            return Err(LARGE.into());
        }
        total += file.size();
        if total > 32 * 1024 * 1024 {
            return Err("That zip is larger than 32 MB uncompressed.".into());
        }
        if path.is_empty()
            || path.ends_with('/')
            || path.starts_with("__MACOSX/")
            || path.rsplit('/').next() == Some(".DS_Store")
        {
            continue;
        }
        entries.push((i, path));
    }
    let root = entries
        .first()
        .and_then(|(_, s)| s.split_once('/'))
        .map(|(top, _)| top)
        .filter(|t| !matches!(*t, "likes" | "lists" | "deleted" | "orphaned"))
        .filter(|t| {
            entries
                .iter()
                .all(|(_, p)| p.split_once('/').is_some_and(|(k, _)| k == *t))
        })
        .is_some();
    let mut imports = Library::default();
    let mut wanted = HashMap::new();
    for (i, path) in &entries {
        let key = if root {
            path.split_once('/').ok_or(INVALID)?.1
        } else {
            path.as_str()
        };
        if !FILES.contains(&key) {
            imports.counts.ignored_files += 1;
        } else if wanted.insert(key, *i).is_some() {
            return Err(INVALID.into());
        }
    }
    if wanted.is_empty() {
        return Err(INVALID.into());
    }
    for table in FILES {
        let Some(&i) = wanted.get(table) else {
            continue;
        };
        if archive.by_index_data(i).map_err(|_| BROKEN)?.encrypted() {
            return Err("That zip has a password. Choose the zip as Letterboxd sent it, or make one without a password.".into());
        }
        let file = archive.by_index(i).map_err(|_| BROKEN)?;
        let size = file.size();
        let mut out = vec![];
        file.take(size + 1)
            .read_to_end(&mut out)
            .map_err(|_| BROKEN)?;
        if out.len() as u64 != size {
            return Err(BROKEN.into());
        }
        imports.table(table, &String::from_utf8_lossy(&out))?;
    }
    let name = cut(name.rsplit(['/', '\\']).next().unwrap_or("").trim(), 180);
    let name = if name.is_empty() {
        "letterboxd.zip"
    } else {
        name
    };
    Ok(
        json!({"fileName":name,"fileBytes":bytes.len(),"films":imports.films,"counts":imports.counts}),
    )
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    watches: usize,
    watched_without_date: usize,
    ratings: usize,
    reviews: usize,
    unused_reviews: usize,
    likes: usize,
    watchlist: usize,
    favourites: usize,
    ignored_files: usize,
    unreadable_rows: usize,
    truncated_reviews: usize,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Film {
    key: String,
    name: String,
    year: Option<u16>,
    film_uri: Option<String>,
    logs: Vec<Log>,
    watched_only: bool,
    shelf_rating: Option<u8>,
    liked: bool,
    watchlist: bool,
    favourite_position: Option<u8>,
    #[serde(skip)]
    diary: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Log {
    external_id: String,
    watched_on: Option<String>,
    rating: Option<u8>,
    rewatch: bool,
    tags: Vec<String>,
    review: Option<String>,
    source: &'static str,
}

struct Row {
    key: String,
    name: String,
    year: Option<u16>,
    log: Log,
}
impl Row {
    fn parse(
        record: Vec<String>,
        columns: &HashMap<String, usize>,
        counts: &mut Counts,
    ) -> Option<Self> {
        let cell = |name: &str| {
            columns
                .get(name)
                .and_then(|i| record.get(*i))
                .map_or("", String::as_str)
                .replace('\0', "")
                .trim()
                .to_owned()
        };
        let name = cell("Name");
        let external_id = cell("Letterboxd URI");
        if [&name, &external_id]
            .iter()
            .any(|s| s.is_empty() || s.encode_utf16().count() > 500)
        {
            return None;
        }
        let y = cell("Year");
        let year = y.parse::<u16>().ok().filter(|n| {
            y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()) && (1..=3000).contains(n)
        });
        let key = format!(
            "{name}\x1f{}",
            year.map(|n| n.to_string()).unwrap_or_default()
        );
        let raw = cell("Rating");
        let rating = if raw.is_empty() {
            None
        } else {
            static VALID: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^(?:[1-4](?:\.0|\.5)?|0\.5|5(?:\.0)?)$").unwrap());
            if !VALID.is_match(&raw) {
                return None;
            }
            Some((raw.parse::<f64>().ok()? * 2.) as u8)
        };
        let raw = cell("Watched Date");
        let watched_on = if raw.is_empty() {
            None
        } else {
            if raw.contains('/') {
                return None;
            }
            Some(csv::day(&raw, true)?)
        };
        let raw = cell("Review");
        let text = cut(&raw, 20000);
        if raw.len() > text.len() {
            counts.truncated_reviews += 1;
        }
        let review = (!text.is_empty()).then(|| text.to_owned());
        let raw = cell("Tags");
        let mut kept = cut(&raw, 20000);
        if !raw[kept.len()..].is_empty() && !raw[kept.len()..].starts_with(',') {
            kept = kept.rsplit_once(',').map_or("", |(s, _)| s);
        }
        let mut tags = vec![];
        for tag in kept.split(',').map(str::trim) {
            if (1..=40).contains(&tag.encode_utf16().count()) && !tags.iter().any(|v| v == tag) {
                tags.push(tag.to_owned());
            }
            if tags.len() == 20 {
                break;
            }
        }
        Some(Self {
            key,
            name,
            year,
            log: Log {
                external_id,
                rating,
                watched_on,
                rewatch: cell("Rewatch").eq_ignore_ascii_case("yes"),
                tags,
                review,
                source: "diary",
            },
        })
    }
}

type Position = (usize, usize);
#[derive(Default)]
struct Library {
    counts: Counts,
    films: Vec<Film>,
    keys: HashMap<String, usize>,
    links: HashMap<String, usize>,
    by_uri: HashMap<String, Position>,
    by_day: HashMap<(String, Option<String>), VecDeque<Position>>,
    reviewed: HashSet<Position>,
}

impl Library {
    fn table(&mut self, table: &str, text: &str) -> Result<(), String> {
        let mut required = vec!["Date", "Name", "Year", "Letterboxd URI"];
        match table {
            "diary.csv" | "reviews.csv" => {
                required.extend(["Rating", "Rewatch"]);
                if table == "reviews.csv" {
                    required.push("Review");
                }
                required.extend(["Tags", "Watched Date"]);
            }
            "ratings.csv" => required.push("Rating"),
            "profile.csv" => required = vec!["Favorite Films"],
            _ => {}
        }
        let mut columns = HashMap::new();
        let mut n = 0;
        let mut unplaced = vec![];
        let missing =
            |keys: Vec<&str>| format!("{INVALID} {table} is missing {}.", keys.join(", "));
        csv::records(text, |fields| {
            n += 1;
            if n == 1 {
                columns = fields
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| (s.trim().to_owned(), i))
                    .collect();
                let absent = required
                    .iter()
                    .copied()
                    .filter(|k| !columns.contains_key(*k))
                    .collect::<Vec<_>>();
                if !absent.is_empty() {
                    return Err(missing(absent));
                }
                return Ok(());
            }
            if n > 100001 {
                return Err("That export has more than 100,000 rows in one file.".into());
            }
            if table == "profile.csv" {
                if n == 2
                    && let Some(cell) = fields.get(columns["Favorite Films"])
                {
                    self.favourites(cell);
                }
                return Ok(());
            }
            let Some(row) = Row::parse(fields, &columns, &mut self.counts) else {
                self.counts.unreadable_rows += 1;
                return Ok(());
            };
            if table == "reviews.csv" {
                if !self
                    .by_uri
                    .get(&row.log.external_id)
                    .copied()
                    .is_some_and(|pos| self.attach(pos, &row.log))
                {
                    unplaced.push(row);
                }
            } else {
                self.record(table, row)?;
            }
            Ok(())
        })
        .map_err(|e| if e == csv::INVALID { INVALID.into() } else { e })?;
        if n == 0 {
            return Err(missing(required));
        }
        // Match exact URIs across the entire file first, then pair by
        // film and day in diary order, never replacing another review.
        for row in unplaced {
            let group = self
                .by_day
                .get_mut(&(row.key.clone(), row.log.watched_on.clone()));
            let next = group.and_then(|queue| {
                while let Some(pos) = queue.pop_front() {
                    if !self.reviewed.contains(&pos) {
                        return Some(pos);
                    }
                }
                None
            });
            if let Some(pos) = next.or_else(|| self.by_uri.get(&row.log.external_id).copied()) {
                if !self.attach(pos, &row.log) {
                    self.counts.unused_reviews += 1;
                }
            } else {
                self.record(table, row)?;
            }
        }
        Ok(())
    }

    fn record(&mut self, table: &str, mut row: Row) -> Result<(), String> {
        if table == "ratings.csv" && row.log.rating.is_none() {
            return Ok(());
        }
        let index = if let Some(i) = self.keys.get(&row.key) {
            *i
        } else {
            if self.films.len() >= 10000 {
                return Err("A Letterboxd import can include up to 10,000 films.".into());
            }
            let index = self.films.len();
            self.keys.insert(row.key.clone(), index);
            self.films.push(Film {
                key: row.key.clone(),
                name: row.name,
                year: row.year,
                ..Film::default()
            });
            index
        };
        let film = &mut self.films[index];
        let uri = row.log.external_id.clone();
        self.links.entry(uri.clone()).or_insert(index);
        if !matches!(table, "diary.csv" | "reviews.csv") {
            film.film_uri.get_or_insert(uri.clone());
        }
        match table {
            "diary.csv" => {
                film.diary = true;
                self.counts.watches += 1;
                if let std::collections::hash_map::Entry::Vacant(e) = self.by_uri.entry(uri) {
                    let pos = (index, film.logs.len());
                    e.insert(pos);
                    self.by_day
                        .entry((row.key, row.log.watched_on.clone()))
                        .or_default()
                        .push_back(pos);
                }
                row.log.review = None;
                film.logs.push(row.log);
            }
            "reviews.csv" => {
                self.counts.reviews += 1;
                self.by_uri.insert(uri, (index, film.logs.len()));
                row.log.source = "review";
                row.log.watched_on = None;
                film.logs.push(row.log);
            }
            "ratings.csv" => {
                self.counts.ratings += 1;
                film.shelf_rating = row.log.rating;
            }
            "watched.csv" if !film.diary && !film.watched_only => {
                self.counts.watched_without_date += 1;
                film.watched_only = true;
            }
            "likes/films.csv" => {
                self.counts.likes += 1;
                film.liked = true;
            }
            "watchlist.csv" => {
                self.counts.watchlist += 1;
                film.watchlist = true;
            }
            _ => {}
        }
        Ok(())
    }
    fn attach(&mut self, pos: Position, row: &Log) -> bool {
        let log = &mut self.films[pos.0].logs[pos.1];
        if log.review.is_some() && row.review.is_some() && log.review != row.review {
            return false;
        }
        let changed = log.review.is_none() && row.review.is_some()
            || log.rating.is_none() && row.rating.is_some()
            || log.tags.is_empty() && !row.tags.is_empty();
        if log.review.is_none() {
            log.review.clone_from(&row.review);
        }
        if log.tags.is_empty() {
            log.tags.clone_from(&row.tags);
        }
        log.rating = log.rating.or(row.rating);
        if changed {
            self.counts.reviews += 1;
        }
        self.reviewed.insert(pos);
        true
    }
    fn favourites(&mut self, cell: &str) {
        static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s,]+").unwrap());
        for (pos, (uri, &index)) in URL
            .find_iter(cell)
            .filter_map(|m| Some((m.as_str(), self.links.get(m.as_str())?)))
            .take(4)
            .enumerate()
        {
            let film = &mut self.films[index];
            film.film_uri.get_or_insert_with(|| uri.to_owned());
            if film.favourite_position.is_none() {
                film.favourite_position = Some((pos + 1) as u8);
                self.counts.favourites += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn export(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = ZipWriter::new(Cursor::new(vec![]));
        for (name, data) in files {
            out.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            out.write_all(data.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }
    fn example() -> Vec<u8> {
        export(&[
            (
                "data/reviews.csv",
                "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Review,Tags,Watched Date\n,A,1990,http://other,3,,Second,,2020-05-31\n,A,1990,http://1,4.5,,First,,2020-05-31\n,B,2000,http://b,5,,Text,,",
            ),
            (
                "data/diary.csv",
                "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n,A,1990,http://1,,,fun,2020-05-31\n,A,1990,http://2,,Yes,,2020-05-31\n,B,2023,http://3,7,,,2023-02-29",
            ),
            (
                "data/likes/films.csv",
                "Date,Name,Year,Letterboxd URI\n,A,1990,http://a",
            ),
            (
                "data/watched.csv",
                "Date,Name,Year,Letterboxd URI\n,A,1990,http://a\n,B,2000,http://b",
            ),
            ("data/profile.csv", "Favorite Films\n\"http://a,http://b\""),
            ("data/lists/skip.csv", "omit"),
        ])
    }
    #[test]
    fn repeated_watch_uses_uri_first() {
        let value = parse(&example(), "dir/export.zip").unwrap();
        assert_eq!(value["fileName"], "export.zip");
        assert_eq!(value["films"][0]["logs"][0]["review"], "First");
        assert_eq!(value["films"][0]["logs"][1]["review"], "Second");
        assert_eq!(value["counts"]["unreadableRows"], 1);
        assert_eq!(value["counts"]["watchedWithoutDate"], 1);
        assert!(parse(&export(&[("../diary.csv", "bad")]), "").is_err());
        assert!(parse(&export(&[("diary.csv", "bad")]), "").is_err());
        assert!(parse(b"PK", "").is_err());
    }
    #[test]
    #[ignore = "compares against Bun"]
    fn letterboxd_matches_spa() {
        use std::process::{Command, Stdio};
        let mut child=Command::new("bun").current_dir(concat!(env!("CARGO_MANIFEST_DIR"),"/../../web"))
        .args(["--no-env-file","-e",r#"import {parseLetterboxdZip} from './src/lib/watching/letterboxd-export.ts';console.log(JSON.stringify(parseLetterboxdZip(new Uint8Array(await Bun.stdin.arrayBuffer()))))"#])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let bytes = example();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let expected: Value = serde_json::from_slice(&out.stdout).unwrap();
        let actual = parse(&bytes, "").unwrap();
        assert_eq!(actual["counts"], expected["counts"]);
        assert_eq!(actual["films"], expected["films"]);
    }
}
