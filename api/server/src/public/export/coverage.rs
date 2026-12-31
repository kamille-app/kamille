//! Every table has a decision in coverage.json, so that a new table cannot be
//! forgotten here. Account deletion works without a list, because the tables
//! refer to the account and go with it.
use super::tables::{PHOTOS, TABLES};
use regex::Regex;
use serde_json::Value;
use std::{collections::BTreeSet, fs, path::Path};

fn decided() -> Value {
    serde_json::from_str(include_str!("coverage.json")).unwrap()
}
fn names(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
}

#[test]
fn every_table_has_one_decision() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../migrations");
    let (create, drop) = (
        Regex::new(r#"(?i)CREATE TABLE (?:IF NOT EXISTS )?public\."?(\w+)"?"#).unwrap(),
        Regex::new(r#"(?i)DROP TABLE (?:IF EXISTS )?public\."?(\w+)"?"#).unwrap(),
    );
    let mut files: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let mut tables = BTreeSet::new();
    for file in files {
        let sql = fs::read_to_string(file).unwrap();
        tables.extend(create.captures_iter(&sql).map(|m| m[1].to_owned()));
        for name in drop.captures_iter(&sql) {
            tables.remove(&name[1]);
        }
    }
    assert!(tables.len() > 140);
    let decided = decided();
    let listed: Vec<_> = decided["tables"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(names)
        .map(str::to_owned)
        .collect();
    let unique: BTreeSet<_> = listed.iter().cloned().collect();
    assert_eq!(unique.len(), listed.len(), "A table is listed twice");
    assert_eq!(
        unique, tables,
        "Add each new table to api/server/src/public/export/coverage.json"
    );
}

#[test]
fn only_the_listed_tables_are_read() {
    let decided = decided();
    let read = Regex::new(r"(?:FROM|JOIN) ([a-z_]+)").unwrap();
    let sql = TABLES
        .iter()
        .map(|t| t.sql)
        .chain(PHOTOS.iter().map(|p| p.sql));
    let found: BTreeSet<_> = sql
        .flat_map(|sql| read.captures_iter(sql).map(|m| m[1].to_owned()))
        .collect();
    let mut expected: BTreeSet<_> = names(&decided["tables"]["exported"])
        .map(str::to_owned)
        .collect();
    // The session has the account's name. Strava is read only to leave it out.
    assert!(expected.remove("user"));
    assert!(expected.insert("strava_activities".into()));
    assert_eq!(found, expected);
}

#[test]
fn every_query_reads_one_account() {
    let files: Vec<_> = TABLES
        .iter()
        .map(|t| (t.path, t.sql))
        .chain(PHOTOS.iter().map(|p| (p.list, p.sql)))
        .collect();
    for (path, sql) in &files {
        assert!(sql.contains("$1"), "{path}");
        assert!(!sql.contains("$2"), "{path}");
        assert!(path.ends_with(".csv") || path.ends_with(".json"));
    }
    let unique: BTreeSet<_> = files.iter().map(|(path, _)| path).collect();
    assert_eq!(unique.len(), files.len());
}
