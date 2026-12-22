//! The scan index kept between runs: the shape of 0.1.0's `index-v1.json`, saved as `index-v2.json`
//! with `version: 2`.

use super::rollup::Rollup;
use crate::core::json::parse_json;
use crate::core::num::js_number_string;
use crate::core::types::{Limits, RollupEntry, TokenCounts, ToolId};
use crate::state::LogLimits;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "index-v2.json";
const VERSION: f64 = 2.0;
/// 0.1.0's index has the same shape. It is read when there is no `index-v2.json` yet, so an upgrade carries the
/// index over instead of rescanning, and it is never written, so 0.1.0 keeps its own after a downgrade.
const V1_FILE_NAME: &str = "index-v1.json";
const V1_VERSION: f64 = 1.0;

/// Where a log file was read up to. Fields are JS numbers: one missing from a hand-edited index is NaN, which
/// compares the way `undefined` does.
#[derive(Clone, Debug, PartialEq)]
pub struct FileCursor {
    pub size: f64,
    pub mtime_ms: f64,
    pub ino: f64,
    pub offset: f64,
    /// The Codex model a rollout's later lines inherit.
    pub model: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexCache {
    pub files: IndexMap<String, FileCursor>,
    /// Each database's `time_updated` cursor.
    pub sqlite: IndexMap<String, f64>,
    /// `seen`, `entries` and `lastActivity`.
    pub rollup: Rollup,
    pub codex_limits: Option<LogLimits>,
}

/// The saved index, or an empty one when it is missing, unreadable, another version or the wrong shape.
pub fn load_cache(dir: &Path) -> IndexCache {
    let read = |name: &str, version: f64| {
        fs::read(dir.join(name))
            .map(|bytes| parse_cache(&String::from_utf8_lossy(&bytes), version).unwrap_or_default())
    };
    match read(FILE_NAME, VERSION) {
        Ok(cache) => cache,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            read(V1_FILE_NAME, V1_VERSION).unwrap_or_default()
        }
        Err(_) => IndexCache::default(),
    }
}

/// A missing field is empty, but one of the wrong kind (`files: null`) drops the whole index.
fn parse_cache(text: &str, version: f64) -> Option<IndexCache> {
    let parsed = parse_json(text)?;
    let object = parsed.as_object()?;
    if object.get("version").and_then(Value::as_f64) != Some(version) {
        return None;
    }
    let none = Map::new();
    let record = |key: &str| match object.get(key) {
        None => Some(&none),
        Some(Value::Object(fields)) => Some(fields),
        Some(_) => None,
    };
    let list = |key: &str| match object.get(key) {
        None => Some(&[][..]),
        Some(Value::Array(items)) => Some(items.as_slice()),
        Some(_) => None,
    };
    let (files, sqlite, seen, entries, last_activity) = (
        record("files")?,
        record("sqlite")?,
        list("seen")?,
        list("entries")?,
        record("lastActivity")?,
    );
    Some(IndexCache {
        files: files
            .iter()
            .map(|(path, cursor)| (path.clone(), read_cursor(cursor)))
            .collect(),
        sqlite: sqlite
            .iter()
            .map(|(path, next)| (path.clone(), read_sqlite_cursor(next)))
            .collect(),
        rollup: Rollup::restore(
            seen.iter()
                .filter_map(|key| key.as_str().map(str::to_string))
                .collect(),
            entries.iter().filter_map(read_entry).collect(),
            last_activity
                .iter()
                .filter_map(|(tool, at)| Some((ToolId::from_name(tool)?, read_activity(at))))
                .collect(),
        ),
        codex_limits: object.get("codexLimits").and_then(read_limits),
    })
}

fn number_or_nan(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn read_cursor(cursor: &Value) -> FileCursor {
    let field = |key: &str| cursor.get(key);
    FileCursor {
        size: number_or_nan(field("size")),
        mtime_ms: number_or_nan(field("mtimeMs")),
        ino: number_or_nan(field("ino")),
        offset: number_or_nan(field("offset")),
        model: field("model").and_then(Value::as_str).map(str::to_string),
    }
}

/// Read as `cache.sqlite[path] ?? 0`.
fn read_sqlite_cursor(next: &Value) -> f64 {
    if next.is_null() {
        0.0
    } else {
        number_or_nan(Some(next))
    }
}

fn read_activity(at: &Value) -> Option<f64> {
    (!at.is_null()).then(|| number_or_nan(Some(at)))
}

fn read_entry(entry: &Value) -> Option<RollupEntry> {
    let count = |key: &str| number_or_nan(entry.get(key));
    Some(RollupEntry {
        counts: TokenCounts {
            input: count("input"),
            output: count("output"),
            cache_write: count("cacheWrite"),
            cache_read: count("cacheRead"),
            reasoning: count("reasoning"),
        },
        day: entry.get("day")?.as_str()?.to_string(),
        tool: ToolId::from_name(entry.get("tool")?.as_str()?)?,
        model: entry.get("model")?.as_str()?.to_string(),
    })
}

/// A NaN `at` was saved as `null`; it reads back as NaN so it is saved as `null` again, and any later limits still
/// replace it.
fn read_limits(value: &Value) -> Option<LogLimits> {
    Some(LogLimits {
        at: number_or_nan(value.get("at")),
        limits: Limits::deserialize(value.get("limits")?).ok()?,
    })
}

/// Writes `JSON.stringify(cache)` through a temporary file, so a crash never leaves half an index.
pub fn save_cache(dir: &Path, cache: &IndexCache) -> Result<(), String> {
    write_atomically(dir, FILE_NAME, |out| write_cache(out, cache))
}

/// Writes `dir/name` through a temporary file in the same directory, which is removed again if
/// the write or the rename fails. Errors read like Node's.
pub(crate) fn write_atomically(
    dir: &Path,
    name: &str,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|error| node_error(&mkdir_error(error, dir), "mkdir", &[dir]))?;
    let path = dir.join(name);
    let mut temporary = path.clone().into_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let file =
        File::create(&temporary).map_err(|error| node_error(&error, "open", &[&temporary]))?;
    let mut out = BufWriter::new(file);
    let written = write(&mut out).and_then(|()| out.flush());
    drop(out);
    let saved = match written {
        Ok(()) => fs::rename(&temporary, &path)
            .map_err(|error| node_error(&error, "rename", &[&temporary, &path])),
        Err(error) => Err(node_error(&error, "write", &[])),
    };
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved
}

#[cfg(unix)]
fn mkdir_error(error: io::Error, _dir: &Path) -> io::Error {
    error
}

/// Node's recursive mkdir says ENOTDIR when an ancestor is a file, which Windows reports as
/// already existing.
#[cfg(windows)]
fn mkdir_error(error: io::Error, dir: &Path) -> io::Error {
    if error.kind() == io::ErrorKind::AlreadyExists && !dir.exists() {
        io::Error::from_raw_os_error(win32::ERROR_DIRECTORY.cast_signed())
    } else {
        error
    }
}

/// Node's `${code}: ${description}, ${syscall} '${path}'` (and ` -> '${dest}'`), with libuv's descriptions.
pub(crate) fn node_error(error: &io::Error, syscall: &str, paths: &[&Path]) -> String {
    let Some((code, description)) = error.raw_os_error().and_then(uv_error) else {
        return error.to_string();
    };
    let quoted: Vec<String> = paths
        .iter()
        .map(|path| format!("'{}'", path.display()))
        .collect();
    let mut message = format!("{code}: {description}, {syscall}");
    if !quoted.is_empty() {
        message.push(' ');
        message.push_str(&quoted.join(" -> "));
    }
    message
}

#[cfg(windows)]
pub(crate) fn uv_error(code: i32) -> Option<(&'static str, &'static str)> {
    uv_error_windows(code.cast_unsigned())
}

/// The Win32 error codes libuv gives a name.
#[cfg(any(windows, test))]
mod win32 {
    pub const ERROR_FILE_NOT_FOUND: u32 = 2;
    pub const ERROR_PATH_NOT_FOUND: u32 = 3;
    pub const ERROR_TOO_MANY_OPEN_FILES: u32 = 4;
    pub const ERROR_ACCESS_DENIED: u32 = 5;
    pub const ERROR_WRITE_PROTECT: u32 = 19;
    pub const ERROR_SHARING_VIOLATION: u32 = 32;
    pub const ERROR_LOCK_VIOLATION: u32 = 33;
    pub const ERROR_HANDLE_DISK_FULL: u32 = 39;
    pub const ERROR_FILE_EXISTS: u32 = 80;
    pub const ERROR_DISK_FULL: u32 = 112;
    pub const ERROR_ALREADY_EXISTS: u32 = 183;
    pub const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
    pub const ERROR_DIRECTORY: u32 = 267;
}

/// The libuv name and description for the Win32 error codes libuv maps to one.
#[cfg(any(windows, test))]
fn uv_error_windows(code: u32) -> Option<(&'static str, &'static str)> {
    use win32::*;
    Some(match code {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => ("ENOENT", "no such file or directory"),
        ERROR_ACCESS_DENIED => ("EPERM", "operation not permitted"),
        ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS => ("EEXIST", "file already exists"),
        ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL => ("ENOSPC", "no space left on device"),
        ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION => ("EBUSY", "resource busy or locked"),
        ERROR_WRITE_PROTECT => ("EROFS", "read-only file system"),
        ERROR_TOO_MANY_OPEN_FILES => ("EMFILE", "too many open files"),
        ERROR_FILENAME_EXCED_RANGE => ("ENAMETOOLONG", "name too long"),
        ERROR_DIRECTORY => ("ENOTDIR", "not a directory"),
        _ => return None,
    })
}

#[cfg(unix)]
pub(crate) fn uv_error(errno: i32) -> Option<(&'static str, &'static str)> {
    Some(match errno {
        libc::EACCES => ("EACCES", "permission denied"),
        libc::EBUSY => ("EBUSY", "resource busy or locked"),
        libc::EDQUOT => ("EDQUOT", "disk quota exceeded"),
        libc::EEXIST => ("EEXIST", "file already exists"),
        libc::EIO => ("EIO", "i/o error"),
        libc::EISDIR => ("EISDIR", "illegal operation on a directory"),
        libc::ELOOP => ("ELOOP", "too many symbolic links encountered"),
        libc::EMFILE => ("EMFILE", "too many open files"),
        libc::ENAMETOOLONG => ("ENAMETOOLONG", "name too long"),
        libc::ENOENT => ("ENOENT", "no such file or directory"),
        libc::ENOSPC => ("ENOSPC", "no space left on device"),
        libc::ENOTDIR => ("ENOTDIR", "not a directory"),
        libc::EPERM => ("EPERM", "operation not permitted"),
        libc::EROFS => ("EROFS", "read-only file system"),
        _ => return None,
    })
}

/// `JSON.stringify(cache)`, streamed: numbers as JS prints them, NaN and infinities as `null`, keys in `index-v1.json`'s order.
fn write_cache(out: &mut impl Write, cache: &IndexCache) -> io::Result<()> {
    out.write_all(b"{\"version\":")?;
    number(out, VERSION)?;
    out.write_all(b",\"files\":{")?;
    for (index, (path, cursor)) in cache.files.iter().enumerate() {
        separate(out, index)?;
        string(out, path)?;
        out.write_all(b":")?;
        let model = cursor.model.as_deref().filter(|model| !model.is_empty());
        let numbers = [
            ("size", cursor.size),
            ("mtimeMs", cursor.mtime_ms),
            ("ino", cursor.ino),
            ("offset", cursor.offset),
        ];
        fields(out, &numbers, model.map(|model| ("model", model)))?;
    }
    out.write_all(b"},\"sqlite\":{")?;
    for (index, (path, next)) in cache.sqlite.iter().enumerate() {
        separate(out, index)?;
        string(out, path)?;
        out.write_all(b":")?;
        number(out, *next)?;
    }
    out.write_all(b"},\"seen\":[")?;
    for (index, key) in cache.rollup.seen().enumerate() {
        separate(out, index)?;
        string(out, key)?;
    }
    out.write_all(b"],\"entries\":[")?;
    for (index, entry) in cache.rollup.entries().iter().enumerate() {
        separate(out, index)?;
        write_entry(out, entry)?;
    }
    out.write_all(b"],\"lastActivity\":{")?;
    for (index, (tool, at)) in cache.rollup.saved_activity().enumerate() {
        separate(out, index)?;
        string(out, tool.as_str())?;
        out.write_all(b":")?;
        number(out, at.unwrap_or(f64::NAN))?;
    }
    out.write_all(b"},\"codexLimits\":")?;
    match &cache.codex_limits {
        Some(limits) => write_limits(out, limits)?,
        None => out.write_all(b"null")?,
    }
    out.write_all(b"}")
}

fn write_entry(out: &mut impl Write, entry: &RollupEntry) -> io::Result<()> {
    out.write_all(b"{\"day\":")?;
    string(out, &entry.day)?;
    out.write_all(b",\"tool\":")?;
    string(out, entry.tool.as_str())?;
    out.write_all(b",\"model\":")?;
    string(out, &entry.model)?;
    for (key, value) in [
        ("input", entry.counts.input),
        ("output", entry.counts.output),
        ("cacheWrite", entry.counts.cache_write),
        ("cacheRead", entry.counts.cache_read),
        ("reasoning", entry.counts.reasoning),
    ] {
        write!(out, ",\"{key}\":")?;
        number(out, value)?;
    }
    out.write_all(b"}")
}

fn write_limits(out: &mut impl Write, logged: &LogLimits) -> io::Result<()> {
    out.write_all(b"{\"at\":")?;
    number(out, logged.at)?;
    out.write_all(b",\"limits\":{\"plan\":")?;
    match &logged.limits.plan {
        Some(plan) => string(out, plan)?,
        None => out.write_all(b"null")?,
    }
    out.write_all(b",\"windows\":[")?;
    for (index, window) in logged.limits.windows.iter().enumerate() {
        separate(out, index)?;
        out.write_all(b"{\"id\":")?;
        string(out, &window.id)?;
        out.write_all(b",\"label\":")?;
        string(out, &window.label)?;
        out.write_all(b",\"usedPercent\":")?;
        number(out, window.used_percent)?;
        out.write_all(b",\"resetsAt\":")?;
        number(out, window.resets_at.unwrap_or(f64::NAN))?;
        out.write_all(b"}")?;
    }
    out.write_all(b"],\"notes\":[")?;
    for (index, note) in logged.limits.notes.iter().enumerate() {
        separate(out, index)?;
        string(out, note)?;
    }
    out.write_all(b"]}}")
}

fn fields(
    out: &mut impl Write,
    numbers: &[(&str, f64)],
    text: Option<(&str, &str)>,
) -> io::Result<()> {
    out.write_all(b"{")?;
    for (index, (key, value)) in numbers.iter().enumerate() {
        separate(out, index)?;
        write!(out, "\"{key}\":")?;
        number(out, *value)?;
    }
    if let Some((key, value)) = text {
        write!(out, ",\"{key}\":")?;
        string(out, value)?;
    }
    out.write_all(b"}")
}

fn separate(out: &mut impl Write, index: usize) -> io::Result<()> {
    if index > 0 {
        out.write_all(b",")?;
    }
    Ok(())
}

fn number(out: &mut impl Write, value: f64) -> io::Result<()> {
    if value.is_finite() {
        out.write_all(js_number_string(value).as_bytes())
    } else {
        out.write_all(b"null")
    }
}

/// serde_json escapes exactly what `JSON.stringify` does for a well-formed string.
fn string(out: &mut impl Write, text: &str) -> io::Result<()> {
    serde_json::to_writer(out, text).map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::{LimitWindow, Limits, RollupEntry, TokenCounts, ToolId};
    use serde_json::Value;

    fn temp_dir() -> std::path::PathBuf {
        crate::core::test_dir("cache")
    }

    #[test]
    fn uv_error_windows_names_win32_codes_as_libuv_does() {
        assert_eq!(
            uv_error_windows(2),
            Some(("ENOENT", "no such file or directory"))
        );
        assert_eq!(
            uv_error_windows(5),
            Some(("EPERM", "operation not permitted"))
        );
        assert_eq!(
            uv_error_windows(32),
            Some(("EBUSY", "resource busy or locked"))
        );
        assert_eq!(uv_error_windows(9999), None);
    }

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).expect("write index");
    }

    fn cursor(size: f64, mtime_ms: f64, ino: f64, offset: f64, model: Option<&str>) -> FileCursor {
        FileCursor {
            size,
            mtime_ms,
            ino,
            offset,
            model: model.map(str::to_string),
        }
    }

    #[test]
    fn load_cache_returns_an_empty_cache_for_unusable_files_and_keeps_seen_keys_without_files() {
        assert_eq!(
            load_cache(&temp_dir().join("missing")),
            IndexCache::default()
        );
        for text in [
            r#"{"version":0}"#,
            r#"{"version":1}"#,
            "{not json",
            "null",
            "2",
            "[]",
            r#"{"version":2,"seen":{},"entries":"x","files":[],"sqlite":null}"#,
            r#"{"version":2,"files":null,"seen":["k"]}"#,
        ] {
            let dir = temp_dir();
            write(&dir, FILE_NAME, text);
            assert_eq!(load_cache(&dir), IndexCache::default(), "{text}");
        }
        let dir = temp_dir();
        write(&dir, FILE_NAME, r#"{"version":2.0,"seen":["k"]}"#);
        let cache = load_cache(&dir);
        assert_eq!(cache.rollup.seen().collect::<Vec<_>>(), ["k"]);
        assert!(cache.files.is_empty());
    }

    #[test]
    fn save_cache_round_trips_atomically() {
        let dir = temp_dir().join("nested");
        let cache = IndexCache {
            files: IndexMap::from([(
                "/a.jsonl".to_string(),
                cursor(10.0, 5.0, 7.0, 10.0, Some("m")),
            )]),
            sqlite: IndexMap::from([("/oc.db".to_string(), 42.0)]),
            rollup: Rollup::restore(
                vec!["k".to_string()],
                Vec::new(),
                vec![(ToolId::Claude, Some(1.0))],
            ),
            codex_limits: None,
        };
        save_cache(&dir, &cache).expect("save");
        assert_eq!(load_cache(&dir), cache);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names, [FILE_NAME]);
    }

    #[test]
    fn odd_values_read_back_as_js_would_use_them() {
        let dir = temp_dir();
        write(
            &dir,
            FILE_NAME,
            r#"{"version":2,"files":{"/a":{"size":3},"/b":null},"sqlite":{"/oc.db":null},
               "lastActivity":{"claude":null,"codex":5,"nobody":1},"codexLimits":"x"}"#,
        );
        let cache = load_cache(&dir);
        let a = &cache.files["/a"];
        assert_eq!(a.size, 3.0);
        assert!(a.mtime_ms.is_nan() && a.ino.is_nan() && a.offset.is_nan());
        assert!(cache.files["/b"].ino.is_nan());
        assert_eq!(cache.sqlite["/oc.db"], 0.0);
        assert_eq!(
            cache.rollup.saved_activity().collect::<Vec<_>>(),
            [(ToolId::Claude, None), (ToolId::Codex, Some(5.0))]
        );
        assert_eq!(cache.codex_limits, None);
    }

    /// The string Node's `JSON.stringify` gives for the same index.
    #[test]
    fn saved_cache_is_json_stringify_of_the_index() {
        let dir = temp_dir();
        let entry = RollupEntry {
            counts: TokenCounts {
                input: 1e21,
                output: 0.1 + 0.2,
                cache_write: 1e-7,
                cache_read: -0.0,
                reasoning: 123456789012.0,
            },
            day: "2026-12-09".to_string(),
            tool: ToolId::Claude,
            model: "m".to_string(),
        };
        let cache = IndexCache {
            files: IndexMap::from([
                (
                    "/a.jsonl".to_string(),
                    cursor(10.0, 1796841500000.0078, 7.0, 10.0, Some("m")),
                ),
                ("/b.json".to_string(), cursor(3.0, 5.0, 8.0, 3.0, None)),
            ]),
            sqlite: IndexMap::from([("/oc.db".to_string(), f64::NAN)]),
            rollup: Rollup::restore(
                vec!["k".to_string(), "é\n\u{1}\"\\".to_string()],
                vec![entry],
                vec![(ToolId::Claude, Some(f64::NAN)), (ToolId::Codex, Some(5.0))],
            ),
            codex_limits: Some(LogLimits {
                at: 1.0,
                limits: Limits {
                    plan: None,
                    windows: vec![LimitWindow {
                        id: "5h".to_string(),
                        label: "5h".to_string(),
                        used_percent: 4.0,
                        resets_at: None,
                    }],
                    notes: vec!["x".to_string()],
                },
            }),
        };
        save_cache(&dir, &cache).expect("save");
        let node = r#"{"version":2,"files":{"/a.jsonl":{"size":10,"mtimeMs":1796841500000.0078,"ino":7,"offset":10,"model":"m"},"/b.json":{"size":3,"mtimeMs":5,"ino":8,"offset":3}},"sqlite":{"/oc.db":null},"seen":["k","é\n\u0001\"\\"],"entries":[{"day":"2026-12-09","tool":"claude","model":"m","input":1e+21,"output":0.30000000000000004,"cacheWrite":1e-7,"cacheRead":0,"reasoning":123456789012}],"lastActivity":{"claude":null,"codex":5},"codexLimits":{"at":1,"limits":{"plan":null,"windows":[{"id":"5h","label":"5h","usedPercent":4,"resetsAt":null}],"notes":["x"]}}}"#;
        assert_eq!(
            std::fs::read_to_string(dir.join(FILE_NAME)).expect("read"),
            node
        );
    }

    fn golden_index(home: &str) -> String {
        include_str!("../../tests/golden/logs-cache.json").replace("$HOME", home)
    }

    #[test]
    fn an_upgrade_reads_the_0_1_0_index_and_leaves_it_alone() {
        let dir = temp_dir();
        let v1 = golden_index("/h");
        write(&dir, V1_FILE_NAME, &v1);
        let cache = load_cache(&dir);
        assert_eq!(cache.files.len(), 8);
        assert_eq!(
            cache.files["/h/.codex/sessions/2026/12/03/rollout-2026-12-03T03-14-10-abc.jsonl"]
                .model
                .as_deref(),
            Some("gpt-6.2-sol")
        );
        save_cache(&dir, &cache).expect("save");
        let mut expected: Value = serde_json::from_str(&v1).expect("golden");
        expected["version"] = Value::from(2);
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(FILE_NAME)).expect("read"))
                .expect("saved");
        assert_eq!(saved, expected);
        assert_eq!(
            std::fs::read_to_string(dir.join(V1_FILE_NAME)).expect("v1"),
            v1
        );

        write(&dir, FILE_NAME, r#"{"version":2}"#);
        assert_eq!(load_cache(&dir), IndexCache::default());
    }

    #[test]
    fn a_failed_rename_leaves_no_temporary_file() {
        let dir = temp_dir();
        std::fs::create_dir_all(dir.join(FILE_NAME).join("taken")).expect("block the index path");
        let error = save_cache(&dir, &IndexCache::default()).expect_err("rename onto a folder");
        assert!(error.contains("rename"), "{error}");
        assert_eq!(
            crate::core::leftover_temporaries(&dir),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_unwritable_directory_reports_like_node() {
        let file = temp_dir().join("not-a-dir");
        std::fs::write(&file, "").expect("write");
        let dir = file.join("hometop");
        assert_eq!(
            save_cache(&dir, &IndexCache::default()),
            Err(format!(
                "ENOTDIR: not a directory, mkdir '{}'",
                dir.display()
            ))
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn finite() -> BoxedStrategy<f64> {
            prop_oneof![
                any::<i64>().prop_map(|n| n as f64),
                -1e300..1e300f64,
                Just(-0.0),
                Just(1e21),
                Just(5e-324)
            ]
            .boxed()
        }

        fn any_number() -> BoxedStrategy<f64> {
            prop_oneof![
                finite(),
                Just(f64::NAN),
                Just(f64::INFINITY),
                Just(f64::NEG_INFINITY)
            ]
            .boxed()
        }

        fn text() -> &'static str {
            "[a-z/ \"\\\\é😀\u{2028}\u{1}]{0,6}"
        }

        fn cache(number: fn() -> BoxedStrategy<f64>) -> impl Strategy<Value = IndexCache> {
            let cursor = (
                [number(), number(), number(), number()],
                prop::option::of("[a-z]{1,4}"),
            )
                .prop_map(|([size, mtime_ms, ino, offset], model)| FileCursor {
                    size,
                    mtime_ms,
                    ino,
                    offset,
                    model,
                });
            let entry = (
                text(),
                prop::sample::select(ToolId::ALL.to_vec()),
                text(),
                [number(), number(), number(), number(), number()],
            )
                .prop_map(
                    |(day, tool, model, [input, output, cache_write, cache_read, reasoning])| {
                        RollupEntry {
                            counts: TokenCounts {
                                input,
                                output,
                                cache_write,
                                cache_read,
                                reasoning,
                            },
                            day,
                            tool,
                            model,
                        }
                    },
                );
            let window = (text(), text(), finite(), prop::option::of(finite())).prop_map(
                |(id, label, used_percent, resets_at)| LimitWindow {
                    id,
                    label,
                    used_percent,
                    resets_at,
                },
            );
            let limits = (
                number(),
                prop::option::of(text()),
                prop::collection::vec(window, 0..3),
                prop::collection::vec(text(), 0..3),
            )
                .prop_map(|(at, plan, windows, notes)| LogLimits {
                    at,
                    limits: Limits {
                        plan,
                        windows,
                        notes,
                    },
                });
            (
                prop::collection::vec((text(), cursor), 0..4),
                prop::collection::vec((text(), number()), 0..3),
                prop::collection::vec(text(), 0..4),
                prop::collection::vec(entry, 0..4),
                prop::collection::btree_map(
                    prop::sample::select(ToolId::ALL.to_vec()),
                    prop::option::of(number()),
                    0..3,
                ),
                prop::option::of(limits),
            )
                .prop_map(|(files, sqlite, seen, entries, activity, codex_limits)| {
                    IndexCache {
                        files: files.into_iter().collect(),
                        sqlite: sqlite.into_iter().collect(),
                        rollup: Rollup::restore(seen, entries, activity.into_iter().collect()),
                        codex_limits,
                    }
                })
        }

        fn written(cache: &IndexCache) -> String {
            let mut out = Vec::new();
            write_cache(&mut out, cache).expect("a write to memory");
            String::from_utf8(out).expect("JSON.stringify writes UTF-8")
        }

        proptest! {
            #[test]
            fn an_index_of_finite_numbers_reads_back_as_it_was_saved(cache in cache(finite)) {
                prop_assert_eq!(parse_cache(&written(&cache), VERSION), Some(cache));
            }

            #[test]
            fn an_index_saved_again_after_a_read_is_saved_the_same(cache in cache(any_number)) {
                let read = parse_cache(&written(&cache), VERSION).expect("a saved index reads");
                let again = parse_cache(&written(&read), VERSION).expect("a resaved index reads");
                prop_assert_eq!(written(&again), written(&read));
            }
        }
    }
}
