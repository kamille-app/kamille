//! What a request gets, what the services are asked for it, and which rows it leaves: one
//! text for a whole test. What a new run changes gets a name.
use crate::site::{KEY, Site};
use chrono::{NaiveDateTime, Utc};
use kamille_api::integration_key::Key;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, fmt::Write};
use uuid::Uuid;

pub struct Notes {
    /// The tables whose rows it tells.
    tables: &'static [&'static str],
    /// Whether a row of the fixture can be some days old, which then gets a name too.
    days: bool,
    pub text: String,
    ids: HashMap<Uuid, usize>,
    id: Regex,
    time: Regex,
    rows: HashMap<(String, String), Value>,
}
impl Notes {
    pub async fn new(site: &Site, tables: &'static [&'static str], days: bool) -> Self {
        let mut notes = Self {
            tables,
            days,
            text: String::new(),
            ids: HashMap::new(),
            id: Regex::new("[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}").unwrap(),
            time: Regex::new(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?Z?").unwrap(),
            rows: HashMap::new(),
        };
        notes.changes(site).await;
        notes.text.clear();
        notes.ids.clear();
        notes
    }
    fn name(&mut self, text: &str) -> String {
        let now = Utc::now().naive_utc();
        let text = self.time.replace_all(text, |found: &Captures| {
            let plain = found[0].trim_end_matches('Z').replace(' ', "T");
            let hours = (plain.parse::<NaiveDateTime>().unwrap() - now).num_minutes() as f64 / 60.0;
            match hours.round() {
                0.0 => "<now>".into(),
                near if near.abs() < 24.0 => format!("<now {near:+} h>"),
                near if self.days => format!("<now {:+} d>", (near / 24.0).round()),
                _ => found[0].to_owned(),
            }
        });
        let text = text.replace(&now.date().to_string(), "<today>");
        let text = self.id.replace_all(&text, |found: &Captures| {
            // Those of both files say what they are.
            if found[0][1..].starts_with("0000000-") || found[0][2..].starts_with("000000-") {
                return found[0].to_owned();
            }
            let next = self.ids.len() + 1;
            format!(
                "<id {}>",
                self.ids.entry(found[0].parse().unwrap()).or_insert(next)
            )
        });
        text.into_owned()
    }
    /// The rows that are new or other than before.
    pub async fn changes(&mut self, site: &Site) {
        let key = Key::parse(KEY).unwrap();
        let mut rows = site.rows().await;
        rows.retain(|(table, _)| self.tables.contains(&table.as_str()));
        // Each kind of row has some of these.
        rows.sort_by_key(|(table, row)| {
            let numbers = [
                "hardcover_book_id",
                "tmdb_id",
                "person_id",
                "position",
                "season_number",
                "episode_number",
            ];
            (
                table.clone(),
                numbers.map(|name| row[name].as_i64()),
                row["user_id"].to_string(),
                row["role"].to_string(),
            )
        });
        let mut all = HashMap::new();
        for (table, mut row) in rows {
            let id = match table.as_str() {
                "screen_people" => row["tmdb_id"].to_string(),
                "screen_movie_credits" => ["title_id", "person_id", "source", "role"]
                    .map(|name| row[name].to_string())
                    .join(" "),
                _ => format!("{} {}", row["id"], row["activity_id"]),
            };
            for kind in ["access_token", "refresh_token"] {
                if let (Some(text), Some(iv)) = (
                    row[format!("{kind}_enc")].as_str(),
                    row[format!("{kind}_iv")].as_str(),
                ) {
                    let open = json!(key.open(text, iv).unwrap());
                    let fields = row.as_object_mut().unwrap();
                    fields.remove(&format!("{kind}_iv"));
                    fields.insert(format!("{kind}_enc"), open);
                }
            }
            let line = match self.rows.get(&(table.clone(), id.clone())) {
                Some(old) if *old == row => None,
                Some(old) => {
                    let changed: Map<_, _> = row
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(name, value)| old[*name] != **value)
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect();
                    Some(format!("  ~ {table} {id} {}", Value::Object(changed)))
                }
                None => {
                    let mut set = row.clone();
                    set.as_object_mut()
                        .unwrap()
                        .retain(|_, value| !value.is_null());
                    Some(format!("  + {table} {set}"))
                }
            };
            if let Some(line) = line {
                let line = self.name(&line);
                writeln!(self.text, "{line}").unwrap();
            }
            all.insert((table, id), row);
        }
        let mut lost: Vec<_> = self
            .rows
            .keys()
            .filter(|key| !all.contains_key(*key))
            .collect();
        lost.sort();
        for (table, id) in lost {
            writeln!(self.text, "  - {table} {id}").unwrap();
        }
        self.rows = all;
    }
    pub async fn ask(&mut self, site: &Site, who: &str, route: &str, body: Value) -> u16 {
        self.ask_and(site, who, route, body, async |_| {}).await
    }
    /// The same for a request that starts something beside its answer. `later` waits until that
    /// is done, and gets what the services were asked.
    pub async fn ask_and(
        &mut self,
        site: &Site,
        who: &str,
        route: &str,
        body: Value,
        later: impl AsyncFnOnce(&mut Vec<String>),
    ) -> u16 {
        let mut request = site.request(who, route);
        if !body.is_null() {
            request = request.json(&body);
        }
        // The same request has the same key.
        let key = Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            format!("{who} {route} {body}").as_bytes(),
        );
        if who == "app" {
            request = request.header("idempotency-key", key.to_string());
        }
        let reply = request.send().await.unwrap();
        let (status, headers) = (reply.status().as_u16(), reply.headers().clone());
        let answer = reply.text().await.unwrap();
        let sent = if body.is_null() {
            String::new()
        } else {
            format!(" {body}")
        };
        writeln!(self.text, "{who}: {route}{sent}").unwrap();
        let mut asked = site.outside.take();
        later(&mut asked).await;
        for request in asked {
            writeln!(self.text, "  asked {request}").unwrap();
        }
        let answer = match serde_json::from_str::<Value>(&answer) {
            Ok(value) => value.to_string(),
            Err(_) => format!("{answer:?}"),
        };
        let mut line = format!("  {status} {answer}");
        for name in ["retry-after", "idempotency-replayed"] {
            if let Some(value) = headers.get(name) {
                write!(line, " {name}: {}", value.to_str().unwrap()).unwrap();
            }
        }
        let line = self.name(&line);
        writeln!(self.text, "{line}").unwrap();
        self.changes(site).await;
        status
    }

    /// Compare with `NAME.txt`.
    pub fn compare(name: &str, found: &str, stored: &str) {
        if found != stored {
            let file = format!("{}/connections-{name}.txt", env!("CARGO_TARGET_TMPDIR"));
            std::fs::write(&file, found).unwrap();
            panic!(
                "A service is used differently. Compare {file} with {name}.txt.\n{}",
                kamille_platform::stored::difference(stored, found)
            );
        }
    }
}
