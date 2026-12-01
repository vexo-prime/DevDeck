use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;

const HEAD: u64 = 256 * 1024;
const TAIL: u64 = 1024 * 1024;
const WIDE_TAIL: u64 = 16 * TAIL;
const DEPTH: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub modified: u64,
    pub length: u64,
}

pub fn recent(root: &Path, since: u64, limit: usize) -> Vec<(PathBuf, Stamp)> {
    let mut found = Vec::new();
    walk(root, 0, since, &mut found);
    found.sort_by_key(|(_, stamp)| std::cmp::Reverse(stamp.modified));
    found.truncate(limit);
    found
}

fn walk(directory: &Path, depth: usize, since: u64, found: &mut Vec<(PathBuf, Stamp)>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };

    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();

        if kind.is_dir() {
            if depth < DEPTH && entry.file_name() != "subagents" {
                walk(&path, depth + 1, since, found);
            }
        } else if kind.is_file()
            && path.extension().is_some_and(|extension| extension == "jsonl")
            && let Ok(metadata) = fs::metadata(&path)
        {
            let modified = modified_ms(&metadata).max(subagent_activity(&path));

            if modified >= since {
                found.push((path, Stamp { modified, length: metadata.len() }));
            }
        }
    }
}

pub fn head(path: &Path) -> Vec<Value> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };

    parse(BufReader::new(file.take(HEAD)), false)
}

pub fn tail(path: &Path, length: u64, relevant: fn(&Value) -> bool) -> Vec<Value> {
    let records = window(path, length, TAIL);

    if length > TAIL && !records.iter().any(relevant) { window(path, length, WIDE_TAIL) } else { records }
}

fn window(path: &Path, length: u64, size: u64) -> Vec<Value> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let start = length.saturating_sub(size);

    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }

    parse(BufReader::new(file.take(size)), start > 0)
}

fn modified_ms(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn subagent_activity(transcript: &Path) -> u64 {
    fs::read_dir(transcript.with_extension("").join("subagents"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| modified_ms(&metadata))
        .max()
        .unwrap_or(0)
}

fn parse(mut reader: impl BufRead, skip_first: bool) -> Vec<Value> {
    let mut records = Vec::new();
    let mut line = Vec::new();
    let mut first = true;

    loop {
        line.clear();

        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }

        if !(std::mem::take(&mut first) && skip_first)
            && let Ok(record) = serde_json::from_slice::<Value>(&line)
        {
            records.push(record);
        }
    }

    records
}

pub fn timestamp(value: &Value) -> Option<u64> {
    let text = value.as_str()?;
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let millis = if text.get(19..20) == Some(".") { number(20..23).unwrap_or(0) } else { 0 };

    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let total = ((days * 86_400 + hour * 3600 + minute * 60 + second) * 1000) + millis;

    u64::try_from(total).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_utc_timestamps() {
        assert_eq!(timestamp(&json!("1970-01-01T00:00:01.500Z")), Some(1_500));
        assert_eq!(timestamp(&json!("2026-11-27T12:43:36.377Z")), Some(1_795_783_416_377));
        assert_eq!(timestamp(&json!("yesterday")), None);
    }

    #[test]
    fn the_tail_widens_until_it_holds_something_meaningful() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let filler = "x".repeat(TAIL as usize);
        fs::write(&path, format!("{{\"keep\":1}}\n{{\"a\":\"{filler}\"}}\n{{\"noise\":1}}\n")).unwrap();

        let records = tail(&path, fs::metadata(&path).unwrap().len(), |record| record["keep"] == 1);

        assert_eq!(records.first(), Some(&json!({"keep": 1})));
    }

    #[test]
    fn tail_drops_the_cut_line_and_skips_broken_json() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let filler = "x".repeat(TAIL as usize);
        fs::write(&path, format!("{{\"a\":\"{filler}\"}}\nnot json\n{{\"b\":1}}\n")).unwrap();

        let records = tail(&path, fs::metadata(&path).unwrap().len(), |_| true);

        assert_eq!(records, vec![json!({"b": 1})]);
    }
}
