use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::PathBuf;

use memchr::memchr;

use crate::logs::scan::{CHUNK, FileStats, stat_file};

/// Reads the complete lines a log gained since the previous call.
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    seen: Option<FileStats>,
    /// Bytes read but not handed out yet; between reads, only an unfinished last line.
    pending: Vec<u8>,
    grew_at: Option<f64>,
}

impl LogTail {
    pub fn new(path: PathBuf) -> LogTail {
        LogTail {
            path,
            offset: 0,
            seen: None,
            pending: Vec::new(),
            grew_at: None,
        }
    }

    /// Modification time in ms of the last read that returned lines.
    pub fn grew_at(&self) -> Option<f64> {
        self.grew_at
    }

    /// The lines added since the last read, read from the file as the iterator is drained. Lines
    /// it isn't asked for are handed out by the next read.
    pub fn read_lines(&mut self) -> io::Result<NewLines<'_>> {
        let stats = path_stats(&self.path)?;
        let changed = self.seen != Some(stats);
        let restarted = changed
            && (self.seen.is_some_and(|seen| seen.ino != stats.ino) || stats.size < self.offset);
        if restarted {
            self.offset = 0;
            self.pending.clear();
        }
        let file = if changed {
            let mut file = File::open(&self.path)?;
            file.seek(SeekFrom::Start(self.offset))?;
            Some(file)
        } else {
            None
        };
        Ok(NewLines {
            tail: self,
            file,
            stats,
            restarted,
            handed_out: 0,
            searched: 0,
        })
    }
}

pub struct NewLines<'a> {
    tail: &'a mut LogTail,
    file: Option<File>,
    stats: FileStats,
    restarted: bool,
    handed_out: usize,
    /// How much of `pending` is known to hold no newline after `handed_out`.
    searched: usize,
}

impl NewLines<'_> {
    /// Whether the log shrank or was replaced, so these lines start again from its beginning.
    pub fn restarted(&self) -> bool {
        self.restarted
    }

    /// Reads up to `CHUNK` more bytes into `pending`, stopping at the size `stat` gave; false once
    /// there is nothing left.
    fn read_more(&mut self) -> bool {
        let Some(file) = &mut self.file else {
            return false;
        };
        let pending = &mut self.tail.pending;
        pending.drain(..self.handed_out);
        self.searched -= self.handed_out;
        self.handed_out = 0;
        let unread = self.stats.size.saturating_sub(self.tail.offset);
        let want = usize::try_from(unread).map_or(CHUNK, |unread| unread.min(CHUNK));
        let kept = pending.len();
        pending.reserve_exact(want);
        pending.resize(kept + want, 0);
        match read_some(file, &mut pending[kept..]) {
            Ok(got) if got > 0 => {
                pending.truncate(kept + got);
                self.tail.offset += got as u64;
                true
            }
            read => {
                pending.truncate(kept);
                if read.is_ok() {
                    self.tail.seen = Some(self.stats);
                }
                self.file = None;
                false
            }
        }
    }

    #[cfg(test)]
    fn buffered(&self) -> usize {
        self.tail.pending.capacity()
    }
}

impl Iterator for NewLines<'_> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        loop {
            let from = self.handed_out.max(self.searched);
            let pending = &self.tail.pending;
            if let Some(found) = memchr(b'\n', &pending[from..]) {
                let end = from + found;
                let line = &pending[self.handed_out..end];
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                let line = String::from_utf8_lossy(line).into_owned();
                self.handed_out = end + 1;
                self.tail.grew_at = Some(self.stats.mtime_ms);
                return Some(line);
            }
            self.searched = pending.len();
            if !self.read_more() {
                return None;
            }
        }
    }
}

impl Drop for NewLines<'_> {
    fn drop(&mut self) {
        self.tail.pending.drain(..self.handed_out);
        self.tail.pending.shrink_to_fit();
    }
}

fn read_some(file: &mut File, into: &mut [u8]) -> io::Result<usize> {
    loop {
        match file.read(into) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            result => return result,
        }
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

    fn tail_of(tag: &str, contents: &[u8]) -> (LogTail, PathBuf) {
        let path = crate::core::test_dir(tag).join("session.jsonl");
        fs::write(&path, contents).unwrap();
        (LogTail::new(path.clone()), path)
    }

    fn read(tail: &mut LogTail) -> Vec<String> {
        tail.read_lines().unwrap().collect()
    }

    fn restarted(tail: &mut LogTail) -> (bool, Vec<String>) {
        let lines = tail.read_lines().unwrap();
        (lines.restarted(), lines.collect())
    }

    fn append(path: &PathBuf, bytes: &[u8]) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(bytes).unwrap();
    }

    #[test]
    fn first_read_returns_every_complete_line() {
        let (mut tail, _) = tail_of("tail-first", b"one\ntwo\r\nthree\n");
        assert_eq!(read(&mut tail), ["one", "two", "three"]);
        assert!(tail.grew_at().is_some());
    }

    #[test]
    fn a_partial_last_line_waits_for_its_newline() {
        let (mut tail, path) = tail_of("tail-partial", b"one\ntw");
        assert_eq!(read(&mut tail), ["one"]);
        append(&path, b"o\n");
        assert_eq!(read(&mut tail), ["two"]);
    }

    #[test]
    fn appended_lines_only_are_returned() {
        let (mut tail, path) = tail_of("tail-append", b"one\n");
        read(&mut tail);
        append(&path, b"two\nthree\n");
        assert_eq!(
            restarted(&mut tail),
            (false, vec!["two".into(), "three".into()])
        );
    }

    #[test]
    fn a_shrunk_file_is_read_again_from_the_start() {
        let (mut tail, path) = tail_of("tail-shrink", b"one\ntwo\nthree\n");
        read(&mut tail);
        fs::write(&path, b"new\n").unwrap();
        assert_eq!(restarted(&mut tail), (true, vec!["new".into()]));
    }

    #[test]
    fn a_replaced_file_is_read_again_from_the_start() {
        let (mut tail, path) = tail_of("tail-replace", b"a\n");
        read(&mut tail);
        let replacement = path.with_file_name("next.jsonl");
        fs::write(&replacement, b"b\nc\nd\n").unwrap();
        fs::rename(&replacement, &path).unwrap();
        assert_eq!(
            restarted(&mut tail),
            (true, vec!["b".into(), "c".into(), "d".into()])
        );
    }

    #[test]
    fn bad_lines_are_skipped_and_reading_goes_on() {
        let (mut tail, _) = tail_of("tail-bad", b"{\"a\":1}\n\xff\xfe\n{\"b\":2}\n");
        let lines = read(&mut tail);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "{\"a\":1}");
        assert_eq!(lines[2], "{\"b\":2}");
    }

    #[cfg(unix)]
    #[test]
    fn an_unchanged_file_is_not_reopened() {
        use std::os::unix::fs::PermissionsExt;
        let (mut tail, path) = tail_of("tail-unchanged", b"one\n");
        read(&mut tail);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(read(&mut tail), Vec::<String>::new());
    }

    #[test]
    fn a_large_log_is_read_a_chunk_at_a_time() {
        let line = format!("{}\n", "x".repeat(99));
        let count = 5 * CHUNK / line.len();
        let (mut tail, _) = tail_of("tail-chunked", line.repeat(count).as_bytes());
        let mut lines = tail.read_lines().unwrap();
        let (mut seen, mut peak) = (0, 0);
        while lines.next().is_some() {
            seen += 1;
            peak = peak.max(lines.buffered());
        }
        assert_eq!(seen, count);
        assert!(peak <= CHUNK + line.len(), "held {peak} bytes");
    }

    #[test]
    fn a_line_longer_than_a_chunk_comes_whole() {
        let long = "y".repeat(CHUNK + CHUNK / 2);
        let (mut tail, _) = tail_of("tail-long-line", format!("a\n{long}\nb\n").as_bytes());
        assert_eq!(read(&mut tail), ["a", long.as_str(), "b"]);
    }

    #[test]
    fn lines_left_unread_come_with_the_next_read() {
        let (mut tail, _) = tail_of("tail-left", b"one\ntwo\nthree\n");
        assert_eq!(tail.read_lines().unwrap().next().as_deref(), Some("one"));
        assert_eq!(read(&mut tail), ["two", "three"]);
        assert_eq!(read(&mut tail), Vec::<String>::new());
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        #[derive(Clone, Debug)]
        enum Step {
            Append(Vec<u8>),
            Read(Option<usize>),
        }

        fn steps() -> impl Strategy<Value = Vec<Step>> {
            let small =
                prop::collection::vec(prop::sample::select(b"ab\r\n\xc3\xa9\xff".to_vec()), 0..12);
            let large = (any::<bool>()).prop_map(|newline| {
                let mut bytes = vec![b'x'; CHUNK + 100];
                if newline {
                    bytes.push(b'\n');
                }
                bytes
            });
            let step = prop_oneof![
                8 => small.prop_map(Step::Append),
                1 => large.prop_map(Step::Append),
                6 => prop::option::of(0usize..4).prop_map(Step::Read),
            ];
            prop::collection::vec(step, 0..12)
        }

        /// The complete lines in `bytes`, each without its `\r\n` or `\n`.
        fn complete_lines(bytes: &[u8]) -> Vec<String> {
            let mut lines: Vec<String> = bytes
                .split(|&byte| byte == b'\n')
                .map(|line| {
                    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
                })
                .collect();
            lines.pop();
            lines
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(48))]

            #[test]
            fn every_complete_line_is_handed_out_once_in_order_however_reads_and_writes_interleave(steps in steps()) {
                let (mut tail, path) = tail_of("tail-prop", b"");
                let mut written = Vec::new();
                let mut handed = Vec::new();
                for step in steps.into_iter().chain([Step::Read(None)]) {
                    match step {
                        Step::Append(bytes) => {
                            append(&path, &bytes);
                            written.extend(bytes);
                        }
                        Step::Read(limit) => {
                            let lines = tail.read_lines().unwrap();
                            prop_assert!(!lines.restarted());
                            handed.extend(lines.take(limit.unwrap_or(usize::MAX)));
                        }
                    }
                }
                let _ = fs::remove_dir_all(path.parent().unwrap());
                prop_assert_eq!(handed, complete_lines(&written));
            }
        }
    }
}
