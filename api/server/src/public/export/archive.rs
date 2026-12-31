//! A zip file that leaves in small pieces while it is being written.
use axum::body::Bytes;
use chrono::{Datelike, Timelike, Utc};
use serde_json::Value;
use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc::Sender;
use zip::{
    CompressionMethod, DateTime, ZipWriter,
    write::{SimpleFileOptions, StreamWriter},
};

pub(super) type Chunk = Result<Bytes, io::Error>;

/// Send at least this much at a time.
const PIECE: usize = 64 * 1024;
/// Give up on someone who takes nothing for this long.
const PATIENCE: Duration = Duration::from_secs(60);
/// An end for an archive that keeps growing.
const MAX_BYTES: u64 = 6 * 1024 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum Stop {
    /// The browser went away or stopped reading.
    Gone,
    TooLarge,
    Database,
    Write,
}

/// What the zip writer has produced and nobody has sent yet.
#[derive(Clone, Default)]
struct Pending(Arc<Mutex<Vec<u8>>>);
impl Write for Pending {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) struct Archive {
    zip: ZipWriter<StreamWriter<Pending>>,
    pending: Pending,
    out: Sender<Chunk>,
    sent: u64,
    made: DateTime,
}

impl Archive {
    pub(super) fn new(out: Sender<Chunk>) -> Self {
        let pending = Pending::default();
        let now = Utc::now();
        let made = DateTime::from_date_and_time(
            now.year() as u16,
            now.month() as u8,
            now.day() as u8,
            now.hour() as u8,
            now.minute() as u8,
            now.second().min(59) as u8,
        )
        .unwrap_or_default();
        Self {
            zip: ZipWriter::new_stream(pending.clone()),
            pending,
            out,
            sent: 0,
            made,
        }
    }

    fn entry(&mut self, path: &str, method: CompressionMethod) -> Result<(), Stop> {
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .last_modified_time(self.made);
        self.zip.start_file(path, options).map_err(|_| Stop::Write)
    }

    /// Start a text file. What follows goes into it until the next file starts.
    pub(super) fn text(&mut self, path: &str) -> Result<(), Stop> {
        self.entry(path, CompressionMethod::Deflated)
    }

    pub(super) async fn write(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        for piece in bytes.chunks(PIECE) {
            self.zip.write_all(piece).map_err(|_| Stop::Write)?;
            self.send(PIECE).await?;
        }
        Ok(())
    }

    /// Photos are compressed already.
    pub(super) async fn photo(&mut self, path: &str, bytes: &[u8]) -> Result<(), Stop> {
        self.entry(path, CompressionMethod::Stored)?;
        self.write(bytes).await
    }

    async fn send(&mut self, least: usize) -> Result<(), Stop> {
        let bytes = {
            let mut pending = self.pending.0.lock().unwrap();
            if pending.is_empty() || pending.len() < least {
                return Ok(());
            }
            std::mem::take(&mut *pending)
        };
        self.sent += bytes.len() as u64;
        if self.sent > MAX_BYTES {
            return Err(Stop::TooLarge);
        }
        match tokio::time::timeout(PATIENCE, self.out.send(Ok(bytes.into()))).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Stop::Gone),
        }
    }

    /// The list of contents at the end makes the file complete. Without it, no
    /// program opens the archive.
    pub(super) async fn finish(mut self) -> Result<u64, Stop> {
        let zip = std::mem::replace(&mut self.zip, ZipWriter::new_stream(Pending::default()));
        zip.finish().map_err(|_| Stop::Write)?;
        self.send(0).await?;
        Ok(self.sent)
    }
}

/// A cell of a CSV file. A spreadsheet runs a text that starts like a formula,
/// so such a text gets an apostrophe in front, and so does one that starts with
/// an apostrophe. Taking one away gives the exact text back.
pub(super) fn cell(value: &Value) -> String {
    let text = match value {
        Value::Null => return String::new(),
        Value::String(text) => {
            let risky = text.starts_with(['=', '+', '-', '@', '\t', '\r', '\'']);
            format!("{}{text}", if risky { "'" } else { "" })
        }
        other => other.to_string(),
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Cursor, Read};

    #[test]
    fn cells_are_exact_and_never_formulas() {
        for (value, expected) in [
            (json!(null), ""),
            (json!(82.5), "82.5"),
            (json!(-3), "-3"),
            (json!(true), "true"),
            (json!("Oats"), "Oats"),
            (json!("a, \"b\"\nc"), "\"a, \"\"b\"\"\nc\""),
            (json!("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\""),
            (json!("-5 kg, slowly"), "\"'-5 kg, slowly\""),
            (json!("@home"), "'@home"),
            (json!("'quoted'"), "''quoted'"),
            (json!(["a", 1]), "\"[\"\"a\"\",1]\""),
        ] {
            assert_eq!(cell(&value), expected);
        }
    }

    #[tokio::test]
    async fn an_archive_is_sent_in_pieces_and_opens() {
        let (out, mut chunks) = tokio::sync::mpsc::channel(1);
        // Bytes that do not compress, more than memory may hold at once.
        let photo: Vec<u8> = (0..3_000_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let expected = photo.clone();
        let writer = tokio::spawn(async move {
            let mut archive = Archive::new(out);
            archive.text("a/räksmörgås.csv").unwrap();
            archive.write("id\r\n1\r\n".as_bytes()).await.unwrap();
            archive.photo("b.webp", &photo).await.unwrap();
            archive.finish().await.unwrap()
        });
        let (mut all, mut largest) = (Vec::new(), 0);
        while let Some(chunk) = chunks.recv().await {
            let chunk = chunk.unwrap();
            largest = largest.max(chunk.len());
            all.extend_from_slice(&chunk);
        }
        assert_eq!(writer.await.unwrap(), all.len() as u64);
        assert!(largest < 2 * PIECE, "{largest}");
        let mut zip = zip::ZipArchive::new(Cursor::new(all)).unwrap();
        let mut text = String::new();
        zip.by_name("a/räksmörgås.csv")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "id\r\n1\r\n");
        let mut bytes = Vec::new();
        zip.by_name("b.webp")
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert!(bytes == expected);
    }

    #[tokio::test(start_paused = true)]
    async fn an_absent_reader_stops_the_work() {
        let (out, chunks) = tokio::sync::mpsc::channel(1);
        let mut archive = Archive::new(out);
        // Nobody reads. The channel takes one piece, then patience runs out.
        let noise: Vec<u8> = (0..1_000_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        assert_eq!(archive.photo("a", &noise).await, Err(Stop::Gone));
        drop(chunks);
        assert_eq!(archive.photo("b", &noise).await, Err(Stop::Gone));
    }
}
