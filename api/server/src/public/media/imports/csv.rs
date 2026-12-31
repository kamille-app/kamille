//! Streaming CSV records, including the unquoted ="..." cells Goodreads
//! writes. Only a leading quote opens a quoted field. Reject broken quotes.
use chrono::{Datelike, NaiveDate};
use regex::{Captures, Regex};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

pub(super) const INVALID: &str = "This file is not a Goodreads or StoryGraph library export.";
const GR: &[&str] = &[
    "Book Id",
    "Title",
    "Author",
    "ISBN",
    "ISBN13",
    "My Rating",
    "Date Read",
    "Date Added",
    "Exclusive Shelf",
    "My Review",
    "Spoiler",
    "Private Notes",
    "Owned Copies",
];
const SG: &[&str] = &["Title", "Authors", "ISBN/UID", "Read Status"];

pub(super) fn records(
    mut text: &str,
    mut emit: impl FnMut(Vec<String>) -> Result<(), String>,
) -> Result<(), String> {
    text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut header = true;
    let mut row = Vec::new();
    while !text.is_empty() || !row.is_empty() {
        if row.len() >= 200 {
            return Err(INVALID.into());
        }
        let field = if let Some(rest) = text.strip_prefix('"') {
            let mut i = 0;
            loop {
                i += rest[i..].find('"').ok_or(INVALID)?;
                if rest.as_bytes().get(i + 1) != Some(&b'"') {
                    break;
                }
                i += 2;
            }
            text = &rest[i + 1..];
            rest[..i].replace("\"\"", "\"")
        } else {
            let (field, rest) = text.split_at(text.find([',', '\r', '\n']).unwrap_or(text.len()));
            text = rest;
            field.to_owned()
        };
        row.push(field);
        if let Some(next) = text.strip_prefix(',') {
            text = next;
            continue;
        }
        if !text.is_empty() {
            text = text
                .strip_prefix("\r\n")
                .or_else(|| text.strip_prefix(['\r', '\n']))
                .ok_or(INVALID)?;
        }
        if header || row.iter().any(|v| !v.is_empty()) {
            emit(std::mem::take(&mut row))?;
            header = false;
        } else {
            row.clear();
        }
    }
    Ok(())
}

fn clean(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.encode_utf16().count() > 100000 {
        return None;
    }
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<(/?)(a|b|blockquote|br|center|cite|code|del|div|em|font|h[1-6]|hr|i|img|li|ol|p|pre|s|small|span|spoiler|strike|strong|sub|sup|table|tbody|td|th|thead|tr|tt|u|ul)(/|\s[^<>]*)?>(\s*)").unwrap()
    });
    static REST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*(?:$|/|[a-z][\w:-]*\s*=)").unwrap());
    static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)&nbsp;").unwrap());
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("(?i)&(amp|lt|gt|quot|apos|#39);").unwrap());
    static BREAKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());
    let mut remaining = raw;
    let mut plain = String::new();
    while let Some(start) = remaining.find("<!--") {
        let Some(end) = remaining[start + 2..].find("-->") else {
            break;
        };
        plain.push_str(&remaining[..start]);
        remaining = &remaining[start + end + 5..];
    }
    plain.push_str(remaining);
    let text = SPACE.replace_all(&plain, " ");
    let text = TAG.replace_all(&text, |c: &Captures<'_>| {
        if !REST.is_match(c.get(3).map_or("", |m| m.as_str())) {
            return c[0].to_owned();
        }
        let marker = match c[2].to_ascii_lowercase().as_str() {
            "p" if &c[1] == "/" => return "\n\n".to_owned(),
            "br" if c[1].is_empty() => "\n",
            "i" | "em" => "*",
            "b" | "strong" => "**",
            _ => "",
        };
        format!("{marker}{}", &c[4])
    });
    let text = ENTITY.replace_all(&text, |c: &Captures<'_>| {
        match c[1].to_ascii_lowercase().as_str() {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            _ => "'",
        }
    });
    let text = BREAKS.replace_all(&text, "\n\n");
    let value = text.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub(super) fn day(v: &str, sg: bool) -> Option<String> {
    if v.len() != 10 || !v.is_ascii() {
        return None;
    }
    let fmt = match (v.as_bytes()[4], v.as_bytes()[7]) {
        (b'/', b'/') => "%Y/%m/%d",
        (b'-', b'-') if sg => "%Y-%m-%d",
        _ => return None,
    };
    let date = NaiveDate::parse_from_str(v, fmt).ok()?;
    (date.year() >= 100).then(|| date.to_string())
}
fn reads(shelf: &str, v: &str, last: Option<String>) -> (Option<String>, Option<String>) {
    static RANGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9/-]{10})?\s*-\s*([0-9/-]{10})?$").unwrap());
    let mut begun = None;
    let mut latest = None;
    let mut done = None;
    for part in v.split(',').map(str::trim) {
        let (start, finish) = if let Some(c) = RANGE.captures(part) {
            (
                c.get(1).and_then(|v| day(v.as_str(), true)),
                c.get(2).and_then(|v| day(v.as_str(), true)),
            )
        } else {
            (None, day(part, true))
        };
        let start = start.filter(|s| finish.as_ref().is_none_or(|end| s <= end));
        latest = latest.max(start.clone());
        if let Some(f) = finish {
            done = done.max(Some((f, start)));
        } else {
            begun = begun.max(start);
        }
    }
    match shelf {
        "read" => {
            if let Some((finish, start)) = done {
                (start, Some(finish))
            } else {
                (
                    begun.filter(|b| last.as_ref().is_some_and(|l| b <= l)),
                    last,
                )
            }
        }
        "currently-reading" => (begun, None),
        "paused" | "did-not-finish" => (begun.or(latest), None),
        _ => (None, None),
    }
}

fn isbn(v: &str, n: usize) -> Option<String> {
    let v = v
        .strip_prefix("=\"")
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(v);
    let raw = v
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    (raw.len() == n
        && raw
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_digit() || (n == 10 && i == 9 && b == b'X')))
    .then_some(raw)
}

fn rating(v: &str, sg: bool) -> Result<Option<f64>, ()> {
    if v.is_empty() {
        return Ok(None);
    }
    let (first, part) = v.split_once('.').map_or((v, None), |(a, b)| (a, Some(b)));
    if first.len() != 1
        || !first.as_bytes()[0].is_ascii_digit()
        || part.is_some_and(|s| {
            s.is_empty()
                || if sg {
                    s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit())
                } else {
                    !s.bytes().all(|b| b == b'0')
                }
        })
    {
        return Err(());
    }
    let number = v.parse::<f64>().map_err(|_| ())?;
    if number > 5.0 {
        return Err(());
    }
    Ok((number > 0.0).then(|| (number * 2.0).round().max(1.0) / 2.0))
}

fn parse_row(cols: &HashMap<String, usize>, row: &[String], sg: bool, n: usize) -> Value {
    let cell = |k: &str| {
        cols.get(k)
            .and_then(|&i| row.get(i))
            .map(String::as_str)
            .unwrap_or("")
    };
    let book = if sg { "" } else { cell("Book Id") };
    let title = cell("Title");
    let author = if sg {
        let mut seen = HashSet::new();
        cell("Authors")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && seen.insert(*s))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        cell("Author").to_owned()
    };
    let shelf = if sg {
        cell("Read Status").to_lowercase()
    } else {
        cell("Exclusive Shelf").to_owned()
    };
    let stars = rating(cell(if sg { "Star Rating" } else { "My Rating" }), sg);
    let added = day(cell("Date Added"), sg);
    let finished = cell(if sg { "Last Date Read" } else { "Date Read" });
    let last = day(finished, sg);
    let raw = cell(if sg { "Review" } else { "My Review" });
    let notes = if sg { "" } else { cell("Private Notes") };
    let review = clean(raw);
    let private = clean(notes);
    let long = |s: &str, v: &Option<String>| {
        s.encode_utf16().count() > 100000
            || v.as_ref().is_some_and(|t| t.encode_utf16().count() > 20000)
    };
    let copies = cell("Owned Copies");
    let reason = match () {
        _ if !sg
            && (!(1..=20).contains(&book.len()) || !book.bytes().all(|b| b.is_ascii_digit())) =>
        {
            "Book Id is missing"
        }
        _ if title.is_empty() => "Title is missing",
        _ if shelf.is_empty() => {
            if sg {
                "Read Status is missing"
            } else {
                "Exclusive shelf is missing"
            }
        }
        _ if sg
            && !matches!(
                shelf.as_str(),
                "read" | "currently-reading" | "paused" | "to-read" | "did-not-finish"
            ) =>
        {
            "Read Status is not one Kamille knows"
        }
        _ if stars.is_err() => {
            if sg {
                "Star Rating is not a number from 0 to 5"
            } else {
                "My Rating is not a number from 0 to 5"
            }
        }
        _ if !sg && !finished.is_empty() && last.is_none() => "Date Read is not a YYYY/MM/DD date",
        _ if !cell("Date Added").is_empty() && added.is_none() => {
            "Date Added is not a YYYY/MM/DD date"
        }
        _ if sg && !finished.is_empty() && last.is_none() => {
            "Last Date Read is not a YYYY/MM/DD date"
        }
        _ if !sg && !copies.bytes().all(|b| b.is_ascii_digit()) => "Owned Copies is not a number",
        _ if long(raw, &review) => {
            if sg {
                "Review is longer than 20,000 characters"
            } else {
                "My Review is longer than 20,000 characters"
            }
        }
        _ if long(notes, &private) => "Private Notes are longer than 20,000 characters",
        _ => "",
    };
    let (start, finish) = if sg {
        reads(&shelf, cell("Dates Read"), last)
    } else {
        (None, last)
    };
    let yes = |s: &str| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes");
    let owned = if sg {
        yes(cell("Owned?"))
    } else {
        copies.bytes().all(|b| b.is_ascii_digit()) && copies.bytes().any(|b| b != b'0')
    };
    let mut obj = json!({"rowNumber":n,"bookId":book,"title":title,"author":author,
       "isbn10":isbn(cell(if sg{"ISBN/UID"}else{"ISBN"}),10),"isbn13":isbn(cell(if sg{"ISBN/UID"}else{"ISBN13"}),13),
       "rating":stars.unwrap_or_default().map(|v| if v.fract()==0.0{json!(v as u8)}else{json!(v)}),"dateRead":finish,"dateAdded":added,"exclusiveShelf":shelf,
       "review":review,"spoiler":!sg&&yes(cell("Spoiler")),"privateNotes":private,"owned":owned,
       "invalidReason":(!reason.is_empty()).then_some(reason)});
    if let Some(start) = start {
        obj["dateStarted"] = json!(start);
    }
    obj
}
pub(super) fn parse(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > 10 * 1024 * 1024 {
        return Err(
            "That file is larger than 10 MB. Export your library again, or split it.".into(),
        );
    }
    let text = String::from_utf8_lossy(bytes);
    let mut columns = HashMap::new();
    let mut rows = vec![];
    let mut sg = false;
    records(&text, |mut row| {
        if columns.is_empty() {
            columns = row
                .into_iter()
                .enumerate()
                .map(|(i, k)| (k.trim().to_owned(), i))
                .collect();
            let has = |keys: &[&str]| keys.iter().all(|k| columns.contains_key(*k));
            sg = if has(GR) || (has(&["Book Id"]) && !has(SG)) {
                false
            } else if has(SG) || has(&["ISBN/UID", "Read Status"]) {
                true
            } else {
                return Err(INVALID.into());
            };
            let required = if sg { SG } else { GR };
            let missing: Vec<_> = required
                .iter()
                .copied()
                .filter(|k| !columns.contains_key(*k))
                .collect();
            if !missing.is_empty() {
                return Err(format!(
                    "This file is not a {} library export. Missing {}.",
                    if sg { "StoryGraph" } else { "Goodreads" },
                    missing.join(", ")
                ));
            }
        } else {
            if rows.len() >= 20000 {
                return Err("That export has more than 20,000 books.".into());
            }
            for s in &mut row {
                *s = s.replace('\0', "").trim().to_owned();
            }
            rows.push(parse_row(&columns, &row, sg, rows.len() + 2));
        }
        Ok(())
    })?;
    if columns.is_empty() {
        return Err(INVALID.into());
    }
    let mut out = json!({"fileBytes":bytes.len()});
    out["rows"] = Value::Array(rows);
    if sg {
        out["source"] = json!("storygraph");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> [String; 2] {
        [format!("{}\r\n23,Book,Author,=\"123456789X\",,4,2024/02/29,2023/01/01,read,\"<b>Nice</b>, really\nliked it\",true,private,1\r\n24,More,Other,,,0,2023/02/29,,to-read,,,,0",GR.join(",")),
        "\u{feff}Title,Authors,ISBN/UID,Read Status,Star Rating,Dates Read,Last Date Read,Review,Owned?\nTitle,\"A, B, A\",9780123456789,read,4.25,2023/01/01-2023/01/30,2023/01/30,Excellent,yes\nBook,C,,paused,,2023-01-02-,,<i>text</i>,No\nBook,D,,read,3.5,2022/11,2022/12,,\n".into()]
    }
    #[test]
    fn library_exports() {
        let [gr, sg] = samples().map(|s| parse(s.as_bytes()).unwrap());
        assert_eq!(gr["rows"][0]["review"], "**Nice**, really\nliked it");
        assert_eq!(gr["rows"][0]["isbn10"], "123456789X");
        assert!(gr["rows"][1]["invalidReason"].is_string());
        assert_eq!(sg["rows"][0]["rating"], 4.5);
        assert!(parse(b"Title,Authors,ISBN/UID,Read Status\n\"broken").is_err());
    }
    #[test]
    #[ignore = "compares against the Bun parser"]
    fn library_csv_matches_spa() {
        for sample in samples() {
            let out=std::process::Command::new("bun").current_dir(concat!(env!("CARGO_MANIFEST_DIR"),"/../../web"))
            .args(["--no-env-file","-e",r#"import {parseLibraryCsv} from './src/lib/reading/library-csv.ts';console.log(JSON.stringify(parseLibraryCsv(process.env.CSV)))"#]).env("CSV",&sample).output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let mut actual = parse(sample.as_bytes()).unwrap();
            if actual["source"].is_null() {
                actual["source"] = json!("goodreads");
            }
            actual.as_object_mut().unwrap().remove("fileBytes");
            let expected: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(actual["source"], expected["source"]);
            for (a, b) in actual["rows"]
                .as_array()
                .unwrap()
                .iter()
                .zip(expected["rows"].as_array().unwrap())
            {
                for k in a
                    .as_object()
                    .unwrap()
                    .keys()
                    .chain(b.as_object().unwrap().keys())
                {
                    assert_eq!(a.get(k), b.get(k), "{k}");
                }
            }
            assert_eq!(actual, expected);
        }
    }
}
