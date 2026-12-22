//! Walks the AI tools' logs and reads only what changed since the last scan.

use super::cache::{FileCursor, IndexCache};
use crate::core::paths::Env;
use crate::core::types::UsageRecord;
use crate::providers::{FileState, SqliteRead, UsageSource, opencode, usage_sources};
use crate::state::LogLimits;
use memchr::memmem;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How much of a log is read at once; a longer line grows the buffer until it fits.
pub const CHUNK: usize = 1 << 20;

/// What `stat` gave for a log file, as Node's `Stats` holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FileStats {
    pub size: u64,
    /// `sec * 1e3 + nsec / 1e6` in doubles, exactly as Node computes `mtimeMs`.
    pub mtime_ms: f64,
    /// A double, as Node's `ino` is.
    pub ino: f64,
}

/// A regular file's stats, following symlinks.
#[cfg(unix)]
pub fn stat_file(path: &str) -> Option<FileStats> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).ok()?;
    metadata.is_file().then(|| FileStats {
        size: metadata.size(),
        mtime_ms: metadata.mtime() as f64 * 1e3 + metadata.mtime_nsec() as f64 / 1e6,
        ino: metadata.ino() as f64,
    })
}

/// A regular file's stats, following symlinks. `ino` is the file index, as libuv reports it.
#[cfg(windows)]
pub fn stat_file(path: &str) -> Option<FileStats> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let since_epoch = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default();
    Some(FileStats {
        size: metadata.len(),
        mtime_ms: since_epoch.as_secs() as f64 * 1e3 + f64::from(since_epoch.subsec_nanos()) / 1e6,
        ino: file_index(&file)? as f64,
    })
}

/// `nFileIndexHigh:nFileIndexLow`; std's own accessor for it is unstable.
#[cfg(windows)]
fn file_index(file: &File) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    // SAFETY: `info` is plain data the call fills in; the handle stays open for the call.
    let (filled, info) = unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        let filled = GetFileInformationByHandle(file.as_raw_handle(), &mut info);
        (filled, info)
    };
    (filled != 0).then(|| (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buffer, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buffer, offset)
}

struct Listed {
    name: OsString,
    is_dir: bool,
}

/// One directory's entries sorted by bytes, as libuv's `scandir` returns them. Directories are found through
/// symlinks, as Node's stat of each entry does; a name that isn't UTF-8 is never a directory, because Node looks it
/// up by its decoded name.
fn list_dir(dir: &Path) -> Option<Vec<Listed>> {
    let mut entries: Vec<Listed> = Vec::new();
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let file_type = entry.file_type().ok()?;
        let is_dir = name.to_str().is_some()
            && (file_type.is_dir()
                || (!file_type.is_file() && fs::metadata(entry.path()).is_ok_and(|m| m.is_dir())));
        entries.push(Listed { name, is_dir });
    }
    entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Some(entries)
}

/// Node 24's `readdir(root, { recursive: true })`, joined onto `root`: each directory's entries in byte order, the
/// directories found kept on a stack and walked last-found first. Empty if any directory can't be read.
pub fn walk(root: &Path) -> Vec<String> {
    let Some(entries) = list_dir(root) else {
        return Vec::new();
    };
    let mut stack: Vec<(PathBuf, Vec<Listed>)> = vec![(root.to_path_buf(), entries)];
    let mut found = Vec::new();
    while let Some((dir, entries)) = stack.pop() {
        for entry in entries {
            let path = dir.join(&entry.name);
            found.push(path.to_string_lossy().into_owned());
            if entry.is_dir {
                let Some(inner) = list_dir(&path) else {
                    return Vec::new();
                };
                stack.push((path, inner));
            }
        }
    }
    found
}

/// Where reading resumes: from the start when the file is new, replaced (another inode) or shorter than before.
fn start_offset(cursor: Option<&FileCursor>, stats: &FileStats) -> f64 {
    match cursor {
        None => 0.0,
        Some(cursor) if cursor.ino != stats.ino || (stats.size as f64) < cursor.offset => 0.0,
        Some(cursor) => cursor.offset,
    }
}

/// NaN (a cursor without an offset) and 0 both mean nothing to read.
fn bytes_to_read(source: &UsageSource, cursor: Option<&FileCursor>, stats: &FileStats) -> f64 {
    let size = stats.size as f64;
    if let UsageSource::Jsonl { .. } = source {
        return size - start_offset(cursor, stats);
    }
    let unchanged = cursor.is_some_and(|cursor| {
        cursor.size == size && cursor.mtime_ms == stats.mtime_ms && cursor.ino == stats.ino
    });
    if unchanged { 0.0 } else { size }
}

struct PendingFile {
    path: String,
    stats: FileStats,
    source: UsageSource,
    bytes: f64,
}

/// Why a file's read ended early: skip it (it can't be read) or stop the whole scan.
enum Halt {
    Skip,
    Stop,
}

impl From<std::io::Error> for Halt {
    fn from(_: std::io::Error) -> Halt {
        Halt::Skip
    }
}

/// A JSONL source's line handling.
#[derive(Clone, Copy)]
struct JsonlParts {
    prefilter: &'static str,
    parse_line: fn(&str, &mut FileState) -> Option<UsageRecord>,
    limits_from_line: Option<fn(&str) -> Option<LogLimits>>,
}

struct Scan<'a> {
    cache: &'a mut IndexCache,
    /// One read buffer for every file of a scan.
    buffer: Vec<u8>,
    stop: &'a AtomicBool,
    on_progress: &'a mut dyn FnMut(u64, u64),
    changed: bool,
    done: u64,
    total: u64,
}

impl Scan<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn add(&mut self, record: Option<UsageRecord>) {
        if let Some(record) = record
            && self.cache.rollup.add(record)
        {
            self.changed = true;
        }
    }

    /// The latest limits win; a tie keeps the first seen.
    fn note_limits(&mut self, limits: Option<LogLimits>) {
        let Some(limits) = limits else {
            return;
        };
        let current = self
            .cache
            .codex_limits
            .as_ref()
            .map_or(0.0, |logged| logged.at);
        if limits.at <= current {
            return;
        }
        self.cache.codex_limits = Some(limits);
        self.changed = true;
    }

    fn advance(&mut self, bytes: u64) {
        self.done += bytes;
        (self.on_progress)(self.done, self.total);
    }

    /// Reads whole lines from where the last scan stopped up to the size the listing saw; a last line without its
    /// newline is left for the next scan.
    fn read_jsonl(&mut self, pending: &PendingFile, source: JsonlParts) -> Result<(), Halt> {
        let mut buffer = std::mem::take(&mut self.buffer);
        let result = self.read_lines(pending, source, &mut buffer);
        self.buffer = buffer;
        result
    }

    fn read_lines(
        &mut self,
        pending: &PendingFile,
        JsonlParts {
            prefilter,
            parse_line,
            limits_from_line,
        }: JsonlParts,
        buffer: &mut Vec<u8>,
    ) -> Result<(), Halt> {
        let previous = self.cache.files.get(&pending.path);
        let start = start_offset(previous, &pending.stats) as u64;
        let mut state = FileState {
            path: pending.path.clone(),
            model: previous
                .filter(|_| start > 0)
                .and_then(|cursor| cursor.model.clone()),
        };
        let finder = memmem::Finder::new(prefilter.as_bytes());
        let file = File::open(&pending.path)?;
        let size = pending.stats.size;
        let mut carried = 0;
        let mut offset = start;
        let mut position = start;
        while position < size {
            if self.stopped() {
                return Err(Halt::Stop);
            }
            let want = CHUNK.min((size - position) as usize);
            if buffer.len() < carried + want {
                buffer.resize(carried + want, 0);
            }
            let read = read_at(&file, &mut buffer[carried..carried + want], position)?;
            if read == 0 {
                break;
            }
            position += read as u64;
            let filled = carried + read;
            let mut line_start = 0;
            for end in memchr::memchr_iter(b'\n', &buffer[carried..filled]) {
                let line = &buffer[line_start..carried + end];
                if prefilter.is_empty() || finder.find(line).is_some() {
                    let text = String::from_utf8_lossy(line);
                    self.add(parse_line(&text, &mut state));
                    if let Some(limits_from_line) = limits_from_line {
                        self.note_limits(limits_from_line(&text));
                    }
                }
                line_start = carried + end + 1;
            }
            offset += line_start as u64;
            buffer.copy_within(line_start..filled, 0);
            carried = filled - line_start;
            self.advance(read as u64);
        }
        self.cache.files.insert(
            pending.path.clone(),
            FileCursor {
                size: size as f64,
                mtime_ms: pending.stats.mtime_ms,
                ino: pending.stats.ino,
                offset: offset as f64,
                model: state.model.filter(|model| !model.is_empty()),
            },
        );
        Ok(())
    }

    fn read_json(
        &mut self,
        pending: &PendingFile,
        parse_document: fn(&str, &FileState) -> Vec<UsageRecord>,
    ) -> Result<(), Halt> {
        let bytes = fs::read(&pending.path)?;
        let records = parse_document(
            &String::from_utf8_lossy(&bytes),
            &FileState::new(&pending.path),
        );
        for record in records {
            self.add(Some(record));
        }
        let FileStats {
            size,
            mtime_ms,
            ino,
        } = pending.stats;
        self.cache.files.insert(
            pending.path.clone(),
            FileCursor {
                size: size as f64,
                mtime_ms,
                ino,
                offset: size as f64,
                model: None,
            },
        );
        self.advance(pending.bytes as u64);
        Ok(())
    }

    /// One read of the database from its cursor; a database that can't be opened is left for the next scan.
    fn read_sqlite(&mut self, path: &Path, read: fn(&opencode::ReadOnlyDb, f64) -> SqliteRead) {
        let Ok(db) = opencode::open_read_only(path) else {
            return;
        };
        let key = path.to_string_lossy().into_owned();
        let since = self.cache.sqlite.get(&key).copied().unwrap_or(0.0);
        let SqliteRead { records, next } = read(&db, since);
        drop(db);
        for record in records {
            self.add(Some(record));
        }
        self.cache.sqlite.insert(key, next);
    }

    fn read_pending(&mut self, pending: &PendingFile) -> Result<(), Halt> {
        match pending.source {
            UsageSource::Jsonl {
                prefilter,
                parse_line,
                limits_from_line,
                ..
            } => self.read_jsonl(
                pending,
                JsonlParts {
                    prefilter,
                    parse_line,
                    limits_from_line,
                },
            ),
            UsageSource::Json { parse_document, .. } => self.read_json(pending, parse_document),
            UsageSource::Sqlite { .. } => Ok(()),
        }
    }
}

/// The files each source's roots hold that match it, with what each has left to read.
fn pending_files(
    env: &Env,
    cache: &IndexCache,
    sources: &[UsageSource],
    stop: &AtomicBool,
) -> Option<(Vec<PendingFile>, HashSet<String>)> {
    let mut pending = Vec::new();
    let mut present = HashSet::new();
    for source in sources {
        let (roots, matches) = match source {
            UsageSource::Jsonl { roots, matches, .. }
            | UsageSource::Json { roots, matches, .. } => (roots, matches),
            UsageSource::Sqlite { .. } => continue,
        };
        for root in roots(env) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            for path in walk(&root) {
                if !matches(&path) {
                    continue;
                }
                let Some(stats) = stat_file(&path) else {
                    continue;
                };
                present.insert(path.clone());
                let bytes = bytes_to_read(source, cache.files.get(&path), &stats);
                if bytes > 0.0 {
                    pending.push(PendingFile {
                        path,
                        stats,
                        source: *source,
                        bytes,
                    });
                }
            }
        }
    }
    Some((pending, present))
}

/// Reads every log source into `cache` and reports bytes read out of bytes to read. `None` when `stop` was set
/// before it finished, leaving `cache` part-way; `Some(changed)` otherwise.
pub fn scan_all(
    env: &Env,
    cache: &mut IndexCache,
    stop: &AtomicBool,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Option<bool> {
    let sources: Vec<UsageSource> = usage_sources()
        .into_iter()
        .map(|(_, source)| source)
        .collect();
    let (pending, present) = pending_files(env, cache, &sources, stop)?;
    let total = pending.iter().map(|file| file.bytes).sum::<f64>() as u64;
    let mut scan = Scan {
        cache,
        buffer: Vec::new(),
        stop,
        on_progress,
        changed: false,
        done: 0,
        total,
    };
    for file in &pending {
        if scan.stopped() {
            return None;
        }
        if let Err(Halt::Stop) = scan.read_pending(file) {
            return None;
        }
    }
    for source in &sources {
        if let UsageSource::Sqlite { path, read } = source {
            if scan.stopped() {
                return None;
            }
            scan.read_sqlite(&path(env), *read);
        }
    }
    scan.cache.files.retain(|path, _| present.contains(path));
    (scan.on_progress)(total, total);
    Some(scan.changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::ToolId;
    #[cfg(unix)]
    use crate::logs::cache::{FILE_NAME, save_cache};
    use crate::logs::testing::*;
    #[cfg(unix)]
    use serde_json::Value;
    #[cfg(unix)]
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::atomic::Ordering;

    struct Fresh {
        env: Env,
        cache: IndexCache,
        progress: Vec<(u64, u64)>,
        changed: Option<bool>,
    }

    fn scan(env: &Env, cache: &mut IndexCache) -> Option<bool> {
        scan_all(env, cache, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn fresh_scan() -> Fresh {
        let env = fixture_home();
        let mut cache = IndexCache::default();
        let mut progress = Vec::new();
        let changed = scan_all(
            &env,
            &mut cache,
            &AtomicBool::new(false),
            &mut |done, total| {
                progress.push((done, total));
            },
        );
        Fresh {
            env,
            cache,
            progress,
            changed,
        }
    }

    fn claude_input(cache: &IndexCache) -> f64 {
        totals_by_tool(&cache.rollup.entries())[&ToolId::Claude][0]
    }

    fn key(path: &Path) -> String {
        path.display().to_string()
    }

    #[test]
    fn the_first_scan_counts_every_fixture_record_once() {
        let fresh = fresh_scan();
        assert_eq!(fresh.changed, Some(true));
        assert_eq!(
            totals_by_tool(&fresh.cache.rollup.entries()),
            fixture_totals()
        );
        let last = *fresh.progress.last().expect("progress");
        assert!(last.0 == last.1 && last.1 > 0, "{last:?}");
    }

    #[test]
    fn a_rescan_without_changes_reads_nothing_new() {
        let mut fresh = fresh_scan();
        let mut progress = Vec::new();
        let changed = scan_all(
            &fresh.env,
            &mut fresh.cache,
            &AtomicBool::new(false),
            &mut |done, total| {
                progress.push((done, total));
            },
        );
        assert_eq!(changed, Some(false));
        assert_eq!(progress, [(0, 0)]);
    }

    #[test]
    fn appended_lines_are_read_from_the_stored_offset() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = claude_file(&env);
        let before = cache.files[&key(&path)].offset;
        let line = extra_claude_line("msg_new", 1000, None);
        append(&path, line.as_bytes());
        assert_eq!(scan(&env, &mut cache), Some(true));
        assert_eq!(cache.files[&key(&path)].offset, before + line.len() as f64);
        assert_eq!(
            claude_input(&cache),
            fixture_totals()[&ToolId::Claude][0] + 1000.0
        );
    }

    #[test]
    fn partial_last_line_waits() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = claude_file(&env);
        let line = extra_claude_line("msg_partial", 7, None);
        append(&path, &line.as_bytes()[..40]);
        assert_eq!(scan(&env, &mut cache), Some(false));
        append(&path, &line.as_bytes()[40..]);
        scan(&env, &mut cache);
        scan(&env, &mut cache);
        assert_eq!(
            claude_input(&cache),
            fixture_totals()[&ToolId::Claude][0] + 7.0
        );
    }

    #[test]
    fn truncated_file_rescans_from_start() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = claude_file(&env);
        std::fs::write(&path, extra_claude_line("msg_1", 3, Some("req_1"))).expect("truncate");
        scan(&env, &mut cache);
        let size = std::fs::metadata(&path).expect("stat").len();
        assert_eq!(cache.files[&key(&path)].offset, size as f64);
        assert_eq!(
            totals_by_tool(&cache.rollup.entries())[&ToolId::Claude],
            fixture_totals()[&ToolId::Claude]
        );
    }

    #[test]
    fn replaced_file_rescans_from_start() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = claude_file(&env);
        let old_size = std::fs::metadata(&path).expect("stat").len();
        let mut text = String::new();
        let mut added = 0;
        for index in 0..=old_size / 100 {
            text += &extra_claude_line(&format!("msg_r{index}"), 1 + index, None);
            added += 1 + index;
            if text.len() as u64 > old_size {
                break;
            }
        }
        let replacement = path.with_extension("new");
        std::fs::write(&replacement, &text).expect("write replacement");
        std::fs::rename(&replacement, &path).expect("replace");
        assert_eq!(scan(&env, &mut cache), Some(true));
        assert_eq!(cache.files[&key(&path)].offset, text.len() as f64);
        assert_eq!(
            claude_input(&cache),
            fixture_totals()[&ToolId::Claude][0] + added as f64
        );
    }

    #[test]
    fn a_malformed_line_is_skipped_and_the_next_line_counts() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = claude_file(&env);
        let text = format!(
            "{{\"type\":\"assistant\",\"usage\":garbage\n{}",
            extra_claude_line("msg_after", 5, None)
        );
        append(&path, text.as_bytes());
        scan(&env, &mut cache);
        assert_eq!(
            claude_input(&cache),
            fixture_totals()[&ToolId::Claude][0] + 5.0
        );
    }

    #[test]
    fn invalid_utf8_line_still_counts() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let line = extra_claude_line("msg_bytes", 9, None).replace("opus-5-5", "\u{1}");
        let bytes: Vec<u8> = line
            .bytes()
            .map(|byte| if byte == 1 { 0xff } else { byte })
            .collect();
        append(&claude_file(&env), &bytes);
        assert_eq!(scan(&env, &mut cache), Some(true));
        let entries = cache.rollup.entries();
        let replaced = entries
            .iter()
            .find(|entry| entry.model == "claude-\u{FFFD}")
            .expect("lossy model");
        assert_eq!(replaced.counts.input, 9.0);
    }

    #[test]
    fn mtime_ms_matches_node_formula() {
        let path = crate::core::test_dir("mtime").join("f.jsonl");
        let file = std::fs::File::create(&path).expect("create");
        let modified = std::time::UNIX_EPOCH + std::time::Duration::new(1796841500, 7920);
        file.set_modified(modified).expect("set mtime");
        let stats = stat_file(&key(&path)).expect("stat");
        // Node 24's `statSync(path).mtimeMs` for this file; whole nanoseconds over 1e6 would give …000.008.
        assert_eq!(stats.mtime_ms, 1796841500000.0078);
        assert!(stat_file(&key(path.parent().expect("dir"))).is_none());
    }

    #[test]
    fn a_file_replaced_by_a_rename_has_another_ino_and_a_written_one_keeps_its_own() {
        let dir = crate::core::test_dir("ino");
        let path = dir.join("f.jsonl");
        std::fs::write(&path, "a\n").expect("write");
        let first = stat_file(&key(&path)).expect("stat").ino;
        std::fs::write(&path, "a\nb\n").expect("rewrite");
        assert_eq!(stat_file(&key(&path)).expect("stat").ino, first);
        let replacement = dir.join("f.new");
        std::fs::write(&replacement, "c\n").expect("write replacement");
        std::fs::rename(&replacement, &path).expect("replace");
        assert_ne!(stat_file(&key(&path)).expect("stat").ino, first);
    }

    /// The order Node 24 listed this tree in (`readdir(root, { recursive: true })`).
    #[cfg(unix)]
    #[test]
    fn walk_order_matches_node() {
        let root = crate::core::test_dir("walk");
        for file in [
            "b/x.jsonl",
            "a/y.jsonl",
            "a/c/z.jsonl",
            "b/w.jsonl",
            "a.jsonl",
            "a/c/d/q.jsonl",
            "é/e.jsonl",
            "_/u.jsonl",
            "z/1.jsonl",
            "z/2/3.jsonl",
            "real/inner/r.jsonl",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, "").expect("write");
        }
        symlink(root.join("real"), root.join("link")).expect("symlink");
        let node = [
            "_",
            "a",
            "a.jsonl",
            "b",
            "link",
            "real",
            "z",
            "é",
            "é/e.jsonl",
            "z/1.jsonl",
            "z/2",
            "z/2/3.jsonl",
            "real/inner",
            "real/inner/r.jsonl",
            "link/inner",
            "link/inner/r.jsonl",
            "b/w.jsonl",
            "b/x.jsonl",
            "a/c",
            "a/y.jsonl",
            "a/c/d",
            "a/c/z.jsonl",
            "a/c/d/q.jsonl",
            "_/u.jsonl",
        ];
        let expected: Vec<String> = node.iter().map(|name| key(&root.join(name))).collect();
        assert_eq!(walk(&root), expected);
        assert!(walk(&root.join("missing")).is_empty());
        assert!(walk(&root.join("a.jsonl")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_subdir_empties_root() {
        let root = crate::core::test_dir("walk-locked");
        std::fs::create_dir_all(root.join("open")).expect("mkdir");
        std::fs::write(root.join("open/a.jsonl"), "").expect("write");
        std::fs::create_dir_all(root.join("locked")).expect("mkdir");
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000))
            .expect("chmod");
        let listed = walk(&root);
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        assert!(listed.is_empty(), "{listed:?}");
        assert_eq!(walk(&root).len(), 3);
    }

    #[test]
    fn a_file_that_disappears_loses_its_cursor() {
        let Fresh { env, mut cache, .. } = fresh_scan();
        let path = env
            .home
            .join(".claude")
            .join("projects")
            .join("p2")
            .join("b.jsonl");
        assert!(cache.files.contains_key(&key(&path)));
        std::fs::remove_file(&path).expect("remove");
        assert_eq!(scan(&env, &mut cache), Some(false));
        assert!(!cache.files.contains_key(&key(&path)));
    }

    #[test]
    fn a_set_stop_flag_abandons_the_scan() {
        let env = fixture_home();
        let mut cache = IndexCache::default();
        assert_eq!(
            scan_all(&env, &mut cache, &AtomicBool::new(true), &mut |_, _| {}),
            None
        );
        let stop = AtomicBool::new(false);
        let mut calls = 0;
        let result = scan_all(&env, &mut cache, &stop, &mut |_, _| {
            calls += 1;
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(result, None);
        assert_eq!(calls, 1);
    }

    /// The home the logs golden was recorded from: the scan tests' fixture home plus
    /// `tests/fixtures/logs` (see tests/golden/README.md).
    #[cfg(unix)]
    fn golden_home() -> Env {
        fn copy_tree(from: &Path, to: &Path) {
            for entry in std::fs::read_dir(from).expect("read fixture dir") {
                let entry = entry.expect("entry");
                let target = to.join(entry.file_name());
                if entry.file_type().expect("type").is_dir() {
                    std::fs::create_dir_all(&target).expect("mkdir");
                    copy_tree(&entry.path(), &target);
                } else {
                    std::fs::copy(entry.path(), target).expect("copy");
                }
            }
        }
        let env = fixture_home();
        copy_tree(&fixture("logs/home"), &env.home);
        symlink("p1", env.home.join(".claude/projects/z-link")).expect("symlink");
        let db_dir = env.data_home.join("opencode");
        std::fs::create_dir_all(&db_dir).expect("mkdir");
        let db = rusqlite::Connection::open(db_dir.join("opencode.db")).expect("create db");
        let sql = std::fs::read_to_string(fixture("logs/opencode.sql")).expect("sql");
        db.execute_batch(&sql).expect("schema");
        env
    }

    /// The index 0.1.0 saved after scanning the same home: walk order, dedup, NaN days, lossy lines, partial lines,
    /// symlinked projects, tied Codex limits and the OpenCode cursor all show in it.
    #[cfg(unix)]
    #[test]
    fn scan_matches_0_1_0() {
        let env = golden_home();
        let mut cache = IndexCache::default();
        assert_eq!(scan(&env, &mut cache), Some(true));
        let dir = crate::core::test_dir("golden-cache");
        save_cache(&dir, &cache).expect("save");
        let text = std::fs::read_to_string(dir.join(FILE_NAME)).expect("read");
        let mut saved: Value =
            serde_json::from_str(&text.replace(&key(&env.home), "$HOME")).expect("parse");
        for cursor in saved["files"].as_object_mut().expect("files").values_mut() {
            cursor["mtimeMs"] = Value::from(0);
            cursor["ino"] = Value::from(0);
        }
        let mut golden: Value =
            serde_json::from_str(include_str!("../../tests/golden/logs-cache.json"))
                .expect("golden");
        golden["version"] = Value::from(2);
        assert_eq!(saved, golden);
        let golden_order: Vec<String> = include_str!("../../tests/golden/logs-cache.json")
            .lines()
            .filter_map(|line| line.strip_prefix("    \"$HOME"))
            .filter_map(|line| line.strip_suffix("\": {"))
            .map(|path| format!("{}{path}", key(&env.home)))
            .collect();
        assert_eq!(
            cache.files.keys().cloned().collect::<Vec<_>>(),
            golden_order
        );
        assert_eq!(scan(&env, &mut cache), Some(false));
    }
}
