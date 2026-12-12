use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::logs::scan::{FileStats, stat_file};

/// Reads the complete lines a log gained since the previous call.
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    seen: Option<FileStats>,
    partial: Vec<u8>,
    grew_at: Option<f64>,
    /// Whether the latest `read_lines` started over because the file shrank or was replaced.
    pub restarted: bool,
}

impl LogTail {
    pub fn new(path: PathBuf) -> LogTail {
        LogTail {
            path,
            offset: 0,
            seen: None,
            partial: Vec::new(),
            grew_at: None,
            restarted: false,
        }
    }

    /// Modification time in ms of the last read that returned lines.
    pub fn grew_at(&self) -> Option<f64> {
        self.grew_at
    }

    pub fn read_lines(&mut self) -> io::Result<Vec<String>> {
        self.restarted = false;
        let stats = path_stats(&self.path)?;
        if self.seen == Some(stats) {
            return Ok(Vec::new());
        }
        let replaced =
            self.seen.is_some_and(|seen| seen.ino != stats.ino) || stats.size < self.offset;
        if replaced {
            self.offset = 0;
            self.partial.clear();
            self.restarted = true;
        }

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut fresh = Vec::new();
        file.read_to_end(&mut fresh)?;
        self.offset += fresh.len() as u64;
        self.seen = Some(stats);
        self.partial.extend_from_slice(&fresh);

        let lines = self.take_complete_lines();
        if !lines.is_empty() {
            self.grew_at = Some(stats.mtime_ms);
        }
        Ok(lines)
    }

    fn take_complete_lines(&mut self) -> Vec<String> {
        let Some(last_newline) = self.partial.iter().rposition(|&byte| byte == b'\n') else {
            return Vec::new();
        };
        let rest = self.partial.split_off(last_newline + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        complete[..last_newline]
            .split(|&byte| byte == b'\n')
            .map(|line| {
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                String::from_utf8_lossy(line).into_owned()
            })
            .collect()
    }
}

fn path_stats(path: &std::path::Path) -> io::Result<FileStats> {
    path.to_str()
        .and_then(stat_file)
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn tail_of(tag: &str, contents: &[u8]) -> (LogTail, PathBuf) {
        let path = crate::core::test_dir(tag).join("session.jsonl");
        fs::write(&path, contents).unwrap();
        (LogTail::new(path.clone()), path)
    }

    fn append(path: &PathBuf, bytes: &[u8]) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(bytes).unwrap();
    }

    #[test]
    fn first_read_returns_every_complete_line() {
        let (mut tail, _) = tail_of("tail-first", b"one\ntwo\r\nthree\n");
        assert_eq!(tail.read_lines().unwrap(), ["one", "two", "three"]);
        assert!(tail.grew_at().is_some());
    }

    #[test]
    fn a_partial_last_line_waits_for_its_newline() {
        let (mut tail, path) = tail_of("tail-partial", b"one\ntw");
        assert_eq!(tail.read_lines().unwrap(), ["one"]);
        append(&path, b"o\n");
        assert_eq!(tail.read_lines().unwrap(), ["two"]);
    }

    #[test]
    fn appended_lines_only_are_returned() {
        let (mut tail, path) = tail_of("tail-append", b"one\n");
        tail.read_lines().unwrap();
        append(&path, b"two\nthree\n");
        assert_eq!(tail.read_lines().unwrap(), ["two", "three"]);
        assert!(!tail.restarted);
    }

    #[test]
    fn a_shrunk_file_is_read_again_from_the_start() {
        let (mut tail, path) = tail_of("tail-shrink", b"one\ntwo\nthree\n");
        tail.read_lines().unwrap();
        fs::write(&path, b"new\n").unwrap();
        assert_eq!(tail.read_lines().unwrap(), ["new"]);
        assert!(tail.restarted);
    }

    #[test]
    fn a_replaced_file_is_read_again_from_the_start() {
        let (mut tail, path) = tail_of("tail-replace", b"a\n");
        tail.read_lines().unwrap();
        let replacement = path.with_file_name("next.jsonl");
        fs::write(&replacement, b"b\nc\nd\n").unwrap();
        fs::rename(&replacement, &path).unwrap();
        assert_eq!(tail.read_lines().unwrap(), ["b", "c", "d"]);
        assert!(tail.restarted);
    }

    #[test]
    fn bad_lines_are_skipped_and_reading_goes_on() {
        let (mut tail, _) = tail_of("tail-bad", b"{\"a\":1}\n\xff\xfe\n{\"b\":2}\n");
        let lines = tail.read_lines().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "{\"a\":1}");
        assert_eq!(lines[2], "{\"b\":2}");
    }

    #[test]
    fn an_unchanged_file_is_not_reopened() {
        let (mut tail, path) = tail_of("tail-unchanged", b"one\n");
        tail.read_lines().unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(tail.read_lines().unwrap(), Vec::<String>::new());
    }
}
