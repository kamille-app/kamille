//! What the two readers make of a file, whole. `stored.txt` holds it for one file after
//! another, so a move of the code shows any difference.
use super::{csv, letterboxd};
use serde_json::{Value, json};
use std::{fmt::Write as _, io::Write as _};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const GR: &str = "Book Id,Title,Author,ISBN,ISBN13,My Rating,Date Read,Date Added,Exclusive Shelf,My Review,Spoiler,Private Notes,Owned Copies";
const SG: &str = "Title,Authors,ISBN/UID,Read Status,Star Rating,Dates Read,Last Date Read,Date Added,Review,Owned?";
const FILMS: &str = "Date,Name,Year,Letterboxd URI";
const DIARY: &str = "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date";
const REVIEWS: &str = "Date,Name,Year,Letterboxd URI,Rating,Rewatch,Review,Tags,Watched Date";

/// Rows of the library of Goodreads that differ from a good one in one cell.
fn goodreads() -> String {
    let good = [
        "7", "Title", "Author", "", "", "0", "", "", "read", "", "", "", "0",
    ];
    let mut text = GR.to_owned();
    for (column, cells) in [
        (0, &["", "x7", "123456789012345678901"][..]),
        (1, &["", "  Spaces  ", "\"Quote \"\"one\"\", two\""]),
        (3, &["\"=\"\"012345678X\"\"\"", "0-1234-5678 9", "12345678"]),
        (
            4,
            &[
                "\"=\"\"9780000000019\"\"\"",
                "978-0000000019",
                "X780000000019",
            ],
        ),
        (5, &["5", "3.0", "3.5", "6", "-1", "x", "1."]),
        (
            6,
            &[
                "2024/02/29",
                "2023/02/29",
                "2024-02-29",
                "0099/01/01",
                "2024/2/1",
            ],
        ),
        (7, &["2024/02/29", "soon"]),
        (8, &["", "currently-reading", "to-read", "Gothic shelf"]),
        (
            9,
            &[
                "<b>Nice</b> <i>and</i><br/>short<p>one</p>two<br>",
                "a &amp; b &lt;c&gt; &quot;d&quot; &#39;e&#39;&nbsp;f &hellip;",
                "<!-- not seen -->seen <!-- open",
                "<a href='https://x.test'>link</a> 1 < 2 <unknown>",
                "\"first\n\n\n\n\nlast\"",
                "  <br>  ",
            ],
        ),
        (10, &["true", "1", "no"]),
        (11, &["<em>Mine</em>"]),
        (12, &["", "3", "00", "two"]),
    ] {
        for cell in cells {
            let mut row = good;
            row[column] = cell;
            write!(text, "\n{}", row.join(",")).unwrap();
        }
    }
    text
}

fn storygraph() -> String {
    let mut text = format!("\u{feff}{SG}\r\n");
    for (rating, shelf) in [
        ("", "read"),
        ("0", "Read"),
        ("0.1", "to-read"),
        ("4.25", "paused"),
        ("4.24", "did-not-finish"),
        ("5.25", "read"),
        ("4.12345", "read"),
        ("3", "borrowed"),
        ("3", ""),
    ] {
        writeln!(text, "Title,\"A, B, A,\",,{shelf},{rating},,,,,\r").unwrap();
    }
    for shelf in [
        "read",
        "currently-reading",
        "paused",
        "did-not-finish",
        "to-read",
    ] {
        for dates in [
            "2023/01/01-2023/01/30",
            "2023/01/01-2023/01/30, 2024/05/01-2024/05/09",
            "2023-01-02-",
            "2023-05-01-",
            "-2023/01/30",
            "2023/01/30",
            "2023/02/01-2023/01/30",
            "2022/11",
        ] {
            writeln!(
                text,
                "Title,A,9780000000019,{shelf},,\"{dates}\",2023/02/02,,,yes"
            )
            .unwrap();
        }
    }
    text + "Title,A,,read,,,2023/13/02,,,\nTitle,A,,read,,,,2023/13/02,,\n,A,,read,,,,,,\n"
}

/// How well a file is packed can change with the library, so most of them are not.
fn zipped(files: &[(&str, &str)], method: CompressionMethod) -> Vec<u8> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(vec![]));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, text) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    zipped(files, CompressionMethod::Stored)
}
fn packed(files: &[(&str, &str)]) -> Vec<u8> {
    zipped(files, CompressionMethod::Deflated)
}
/// With other bytes at each place where `old` is.
fn changed(mut file: Vec<u8>, old: &[u8], new: &[u8]) -> Vec<u8> {
    assert_eq!(old.len(), new.len());
    let places: Vec<_> = (0..=file.len() - old.len())
        .filter(|at| file[*at..].starts_with(old))
        .collect();
    assert!(!places.is_empty());
    for at in places {
        file[at..at + new.len()].copy_from_slice(new);
    }
    file
}
/// With a bit that says that each file has a password.
fn locked(mut file: Vec<u8>) -> Vec<u8> {
    for (start, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let at = file.windows(4).position(|part| part == start).unwrap();
        file[at + flags] |= 1;
    }
    file
}

/// A text that is as long as it may be is only counted.
fn short(value: &mut Value) {
    match value {
        Value::String(text) if text.len() > 300 => {
            *text = format!("{} letters, {} bytes", text.chars().count(), text.len());
        }
        Value::Array(items) => items.iter_mut().for_each(short),
        Value::Object(fields) => fields.values_mut().for_each(short),
        _ => {}
    }
}

/// The result on one line, and each book or film on one of its own.
fn told(out: &mut String, name: &str, result: Result<Value, String>) {
    match result {
        Err(reason) => writeln!(out, "{name}: {reason}").unwrap(),
        Ok(mut value) => {
            let mut rows = vec![];
            for list in ["rows", "films"] {
                short(&mut value);
                if let Some(Value::Array(list)) = value.as_object_mut().unwrap().remove(list) {
                    rows = list;
                }
            }
            writeln!(out, "{name}: {} of {value}", rows.len()).unwrap();
            // Only the first ones of a list that is as long as it may be.
            for row in rows.iter().take(if rows.len() > 200 { 1 } else { 200 }) {
                writeln!(out, "  {row}").unwrap();
            }
        }
    }
}

fn books(out: &mut String) {
    let long = |n: usize, cell: &str| format!("{GR}\n{}", cell.repeat(n));
    for (name, text) in [
        ("rows of Goodreads", goodreads()),
        ("rows of StoryGraph", storygraph()),
        ("nothing", String::new()),
        ("only the names of Goodreads", GR.into()),
        ("other columns", "Name,Date\na,b".into()),
        (
            "StoryGraph without titles",
            "ISBN/UID,Read Status\n,read".into(),
        ),
        (
            "Goodreads without reviews",
            "Book Id,Title,Author\n1,a,b".into(),
        ),
        ("an open quote", format!("{GR}\n1,\"Title")),
        ("text after a quote", format!("{GR}\n1,\"Title\" more,")),
        (
            "a short row, empty ones and one that is too long",
            format!("{GR}\n1,a\n\n,,\n1,a,b,,,0,,,read,,,,0,more\r"),
        ),
        ("200 columns", GR.to_owned() + &",".repeat(187)),
        ("201 columns", GR.to_owned() + &",".repeat(188)),
        ("a zero byte", format!("{GR}\n1,a\0b,c,,,0,,,read,,,,0")),
        ("20,000 books", long(20_000, "1,a,b,,,0,,,read,,,,0\n")),
        ("20,001 books", long(20_001, "1,a,b,,,0,,,read,,,,0\n")),
        (
            "20,000 letters of a review",
            format!("{GR}\n1,a,b,,,0,,,read,{},,,0", "r".repeat(20_001)),
        ),
        ("over 10 MB", "x".repeat(10 * 1024 * 1024 + 1)),
    ] {
        let name = format!("books, {name}");
        told(out, &name, csv::parse(text.as_bytes()));
    }
    let text = [GR.as_bytes(), b"\n1,Caf\xe9,b,,,0,,,read,,,,0"].concat();
    told(out, "books, another encoding", csv::parse(&text));
}

fn films(out: &mut String) {
    let diary = format!(
        "{DIARY}\n,A,1990,u:1,,,fun,2020-05-31\n,A,1990,u:2,4.5,Yes,\"a, b,a,,{}\",2020-05-31\n,A,1990,u:2,1,,,2020-06-01\n,B,90,u:3,0.5,no,,\n,C,2001,u:4,5.0,yes,,2020/01/01\n,D,2001,u:5,5.5,,,\n,E,,,3,,,\n,,2001,u:6,3,,,\n,F,3001,u:7,,,,2023-02-29\n,G,,u:8,,,,2023-02-28",
        "t".repeat(41)
    );
    let reviews = format!(
        "{REVIEWS}\n,A,1990,u:9,3,,Second,,2020-05-31\n,A,1990,u:1,4,,First,new,2020-05-31\n,A,1990,u:1,4,,Another,,2020-05-31\n,Z,2000,u:z,5,,Alone,,2020-05-31\n,Y,2000,u:y,,,,,\n,G,,u:8,,,{},,",
        "r".repeat(20_001)
    );
    let watched = format!("{FILMS}\n,A,1990,u:a\n,W,2000,u:w\n,W,2000,u:w");
    let ratings = format!("{FILMS},Rating\n,A,1990,u:a,4\n,R,2000,u:r,\n,W,2000,u:w,2.5");
    let likes = format!("{FILMS}\n,A,1990,u:a");
    let list = format!("{FILMS}\n,L,2000,u:l\n,A,1990,u:a");
    let profile =
        "Date Joined,Favorite Films\n2020-01-01,\"https://x.test/l, https://x.test/none\"";
    let linked = list.replace("u:l", "https://x.test/l");
    let many = |n: usize, columns: &str| {
        let mut text = columns.to_owned();
        (0..n).for_each(|n| write!(text, "\n,F{n},2000,u:{n}").unwrap());
        text
    };
    let only = |name: &str, text: &str| zip(&[(name, text)]);
    let big = "x".repeat(8 * 1024 * 1024);
    let number = |n: usize| format!("{n}.txt");
    let names: Vec<_> = (0..501).map(number).collect();
    let all: Vec<_> = names.iter().map(|name| (&name[..], "")).collect();
    let good = only("watched.csv", &watched);
    for (name, file) in [
        (
            "every table",
            zip(&[
                ("profile.csv", profile),
                ("watchlist.csv", &linked),
                ("likes/films.csv", &likes),
                ("ratings.csv", &ratings),
                ("watched.csv", &watched),
                ("reviews.csv", &reviews),
                ("diary.csv", &diary),
                ("lists/mine.csv", "not read"),
                ("comments.csv", "not read"),
            ]),
        ),
        (
            "in a folder",
            zip(&[
                ("me/", ""),
                ("me/watched.csv", &watched),
                ("__MACOSX/me/watched.csv", "not read"),
                ("me/.DS_Store", "not read"),
            ]),
        ),
        (
            "in two folders",
            zip(&[("me/watched.csv", &watched), ("you/watched.csv", &watched)]),
        ),
        (
            "in a folder that Letterboxd has",
            only("likes/films.csv", &likes),
        ),
        ("no table", only("other.csv", "")),
        ("no file", zip(&[])),
        ("no zip", b"Date,Name".to_vec()),
        ("only the beginning", b"PK\x03\x04".to_vec()),
        ("the end is cut", good[..good.len() - 1].to_vec()),
        (
            "a large index",
            [&b"PK\x06\x07"[..], &[0; 16], &good[good.len() - 22..]].concat(),
        ),
        (
            "two of one name",
            changed(
                zip(&[("watched.csv", &watched), ("watchex.csv", &watched)]),
                b"watchex",
                b"watched",
            ),
        ),
        ("a name out of the folder", only("../watched.csv", &watched)),
        ("a name from the root", only("/watched.csv", &watched)),
        ("a name of Windows", only("me\\watched.csv", &watched)),
        ("a password", locked(good.clone())),
        (
            "other bytes",
            changed(good.clone(), b"watched.csv", b"watchet.csv"),
        ),
        ("500 files", zip(&all[..500])),
        ("501 files", zip(&all)),
        (
            "a file of over 8 MB",
            packed(&[("big.txt", &format!("{big}x"))]),
        ),
        (
            "over 32 MB",
            packed(&[
                ("1", &big),
                ("2", &big),
                ("3", &big),
                ("4", &big),
                ("5", "x"),
            ]),
        ),
        ("over 10 MB", vec![b'P'; 10 * 1024 * 1024 + 1]),
        ("an empty table", only("watched.csv", "")),
        ("other columns", only("reviews.csv", "Name,Year\nA,1990")),
        (
            "an open quote",
            only("watched.csv", &format!("{FILMS}\n,\"A")),
        ),
        ("10,000 films", only("watched.csv", &many(10_000, FILMS))),
        ("10,001 films", only("watched.csv", &many(10_001, FILMS))),
        (
            "100,001 rows",
            only(
                "watched.csv",
                &(FILMS.to_owned() + &"\n,A,1,u".repeat(100_001)),
            ),
        ),
    ] {
        told(
            out,
            &format!("films, {name}"),
            letterboxd::parse(&file, "export.zip"),
        );
    }
    // The data of one file does not fit what the index says of it.
    let mut broken = good.clone();
    let at = broken
        .windows(11)
        .position(|part| part == b"watched.csv")
        .unwrap()
        + 11;
    broken[at..at + 8].fill(0xff);
    told(
        out,
        "films, damaged",
        letterboxd::parse(&broken, "export.zip"),
    );
    let mut whole = letterboxd::parse(&packed(&[("watched.csv", &watched)]), "export.zip");
    if let Ok(whole) = &mut whole {
        whole["fileBytes"] = Value::Null;
    }
    told(out, "films, packed", whole);
    let (long, families) = ("é".repeat(181), "👩‍👩‍👧".repeat(30));
    for name in ["", "  ", "a/b\\c.zip ", "/", &long, &families] {
        let found = letterboxd::parse(&good, name).unwrap();
        let (name, found) = (json!(name), &found["fileName"]);
        writeln!(out, "films, {name} is called {found}").unwrap();
    }
}

#[test]
fn files_are_read_the_same() {
    let mut out = String::new();
    books(&mut out);
    films(&mut out);
    let stored = include_str!("stored.txt");
    if out != stored {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/imports_stored.txt");
        std::fs::write(file, &out).unwrap();
        let (mut old, mut new) = (stored.lines(), out.lines());
        let (mut line, mut pair) = (1, (old.next(), new.next()));
        while pair.0.is_some() && pair.0 == pair.1 {
            (line, pair) = (line + 1, (old.next(), new.next()));
        }
        assert_eq!(pair.0, pair.1, "line {line} of stored.txt, see {file}");
        panic!("only the ends of the lines differ");
    }
}
