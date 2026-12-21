use super::{Provider, SqliteRead, UsageSource};
use crate::core::json::{as_number, as_object, as_string, js_truthy, parse_json_object};
use crate::core::num::{js_max, js_number_string, js_to_number};
use crate::core::paths::{Env, exists};
use crate::core::types::{TokenCounts, ToolId, UsageRecord};
use rusqlite::types::{Value as Column, ValueRef};
use rusqlite::{Connection, OpenFlags, Row};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Every statement run against OpenCode's database is a `pub const` here, and each reads its `message` table,
/// nothing else.
pub const MESSAGES_SINCE: &str =
    "SELECT id, time_updated, data FROM message WHERE time_updated > ? ORDER BY time_updated";

pub const SESSION_MESSAGES_SINCE: &str = "SELECT id, session_id, time_updated, data FROM message WHERE time_updated > ? ORDER BY time_updated";

/// A `file:` URI for `path` with `mode=ro`; `?`, `#` and `%` are escaped so SQLite reads them as part of the name.
/// An absolute path gets an empty authority (`file://`), or a path starting `//` would be read as a host name.
#[cfg(unix)]
fn read_only_uri(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let mut uri = if path.is_absolute() {
        b"file://".to_vec()
    } else {
        b"file:".to_vec()
    };
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'?' | b'#' | b'%' => uri.extend(format!("%{byte:02X}").bytes()),
            _ => uri.push(byte),
        }
    }
    uri.extend(b"?mode=ro");
    PathBuf::from(OsString::from_vec(uri))
}

/// The same URI for SQLite on Windows, which wants `/` separators and `file:///C:/…` for a drive.
#[cfg(windows)]
fn read_only_uri(path: &Path) -> PathBuf {
    let mut uri = String::from(if path.is_absolute() {
        "file:///"
    } else {
        "file:"
    });
    for character in path.to_string_lossy().chars() {
        match character {
            '?' | '#' | '%' => uri.push_str(&format!("%{:02X}", u32::from(character))),
            '\\' => uri.push('/'),
            _ => uri.push(character),
        }
    }
    uri.push_str("?mode=ro");
    PathBuf::from(uri)
}

/// A connection [`open_read_only`] made; nothing else can build one, so a writable connection can't be read from.
pub struct ReadOnlyDb(Connection);

/// Opens the database read-only (`mode=ro` and `query_only`), so hometop can never change it. Like node:sqlite,
/// it does not wait on a busy database.
pub fn open_read_only(path: &Path) -> rusqlite::Result<ReadOnlyDb> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(read_only_uri(path), flags)?;
    db.busy_timeout(Duration::ZERO)?;
    db.pragma_update(None, "query_only", true)?;
    Ok(ReadOnlyDb(db))
}

/// node:sqlite refuses integers a JS number can't hold exactly, failing the whole query.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// `String(value)` of what node:sqlite returns for a column (a BLOB is a `Uint8Array`).
fn js_string(value: &Column) -> String {
    match value {
        Column::Null => "null".to_string(),
        Column::Integer(n) => js_number_string(*n as f64),
        Column::Real(n) => js_number_string(*n),
        Column::Text(text) => text.clone(),
        Column::Blob(bytes) => bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(","),
    }
}

/// `Number(value)`, as `Math.max` applies it.
fn js_number(value: &Column) -> f64 {
    match value {
        Column::Null => 0.0,
        Column::Integer(n) => *n as f64,
        Column::Real(n) => *n,
        Column::Text(_) | Column::Blob(_) => js_to_number(&js_string(value)),
    }
}

/// A column as node:sqlite reads it, invalid UTF-8 in TEXT replaced rather than refused.
fn column(row: &Row, index: usize) -> rusqlite::Result<Column> {
    Ok(match row.get_ref(index)? {
        ValueRef::Null => Column::Null,
        ValueRef::Integer(n) => Column::Integer(n),
        ValueRef::Real(n) => Column::Real(n),
        ValueRef::Text(bytes) => Column::Text(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => Column::Blob(bytes.to_vec()),
    })
}

fn fits_a_js_number(value: ValueRef) -> bool {
    match value {
        ValueRef::Integer(n) => n.unsigned_abs() <= MAX_SAFE_INTEGER,
        _ => true,
    }
}

/// The usage a completed assistant message's `data` records, under `dedup_key`.
pub(crate) fn to_record(data: &str, dedup_key: String) -> Option<UsageRecord> {
    let data = parse_json_object(data)?;
    let time = as_object(data.get("time"))?;
    let tokens = as_object(data.get("tokens"))?;
    if as_string(data.get("role")) != Some("assistant") || !js_truthy(time.get("completed")) {
        return None;
    }
    let cache = as_object(tokens.get("cache"));
    let cached = |key: &str| as_number(cache.and_then(|cache| cache.get(key)));
    Some(UsageRecord {
        counts: TokenCounts {
            input: as_number(tokens.get("input")),
            output: as_number(tokens.get("output")),
            cache_write: cached("write"),
            cache_read: cached("read"),
            reasoning: as_number(tokens.get("reasoning")),
        },
        tool: ToolId::Opencode,
        model: as_string(data.get("modelID"))
            .unwrap_or("unknown")
            .to_string(),
        time: as_number(time.get("created")),
        dedup_key: Some(dedup_key),
    })
}

/// node:sqlite's `.all()` then a map and a reduce, worked out row by row so a large table's messages are never all
/// held at once; any failing row still fails the whole read.
fn records_since(db: &Connection, since: f64) -> Option<SqliteRead> {
    let mut statement = db.prepare(MESSAGES_SINCE).ok()?;
    let mut rows = statement.query([since]).ok()?;
    let mut read = SqliteRead {
        records: Vec::new(),
        next: since,
    };
    while let Some(row) = rows.next().ok()? {
        let columns = [
            row.get_ref(0).ok()?,
            row.get_ref(1).ok()?,
            row.get_ref(2).ok()?,
        ];
        if !columns.into_iter().all(fits_a_js_number) {
            return None;
        }
        let id = column(row, 0).ok()?;
        let data = match columns[2] {
            ValueRef::Text(bytes) => String::from_utf8_lossy(bytes),
            _ => Cow::Owned(js_string(&column(row, 2).ok()?)),
        };
        read.records
            .extend(to_record(&data, format!("opencode:{}", js_string(&id))));
        read.next = js_max(read.next, js_number(&column(row, 1).ok()?));
    }
    Some(read)
}

/// Completed assistant messages updated after `since`; a database it can't query reads as nothing new.
pub fn read_opencode(db: &ReadOnlyDb, since: f64) -> SqliteRead {
    records_since(&db.0, since).unwrap_or(SqliteRead {
        records: Vec::new(),
        next: since,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionMessage {
    pub id: String,
    pub session_id: String,
    pub updated: f64,
    pub data: String,
}

/// The message rows a read found, and the `time_updated` cursor for the next read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SessionMessages {
    pub rows: Vec<SessionMessage>,
    pub next: f64,
}

/// Messages updated after `since`, oldest update first; a database it can't query reads as nothing new.
pub(crate) fn read_session_messages(db: &ReadOnlyDb, since: f64) -> SessionMessages {
    session_messages_since(&db.0, since).unwrap_or(SessionMessages {
        rows: Vec::new(),
        next: since,
    })
}

fn session_messages_since(db: &Connection, since: f64) -> Option<SessionMessages> {
    let mut statement = db.prepare(SESSION_MESSAGES_SINCE).ok()?;
    let mut rows = statement.query([since]).ok()?;
    let mut read = SessionMessages {
        rows: Vec::new(),
        next: since,
    };
    while let Some(row) = rows.next().ok()? {
        let text = |index| column(row, index).map(|value| js_string(&value));
        let updated = js_number(&column(row, 2).ok()?);
        if updated.is_finite() {
            read.next = read.next.max(updated);
        }
        read.rows.push(SessionMessage {
            id: text(0).ok()?,
            session_id: text(1).ok()?,
            updated,
            data: text(3).ok()?,
        });
    }
    Some(read)
}

pub(crate) fn database_path(env: &Env) -> PathBuf {
    env.data_home.join("opencode").join("opencode.db")
}

#[cfg(test)]
use std::sync::{Arc, Mutex};

#[cfg(test)]
impl ReadOnlyDb {
    /// The tables the connection's statements read from now on, as SQLite's authorizer reports them.
    pub(crate) fn watch_reads(&mut self) -> Arc<Mutex<Vec<String>>> {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        let tables = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&tables);
        self.0
            .authorizer(Some(move |context: AuthContext<'_>| {
                if let AuthAction::Read { table_name, .. } = context.action {
                    seen.lock().expect("tables").push(table_name.to_string());
                }
                Authorization::Allow
            }))
            .expect("authorizer");
        tables
    }
}

pub const PROVIDER: Provider = Provider {
    id: ToolId::Opencode,
    name: "OpenCode",
    detect: |env| exists(&database_path(env)),
    limits: None,
    usage: Some(UsageSource::Sqlite {
        path: database_path,
        read: read_opencode,
    }),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::{TokenCounts, UsageRecord};
    use rusqlite::params;
    use serde_json::{Value, json};

    fn completed() -> Value {
        json!({
            "role": "assistant",
            "modelID": "gpt-5.3-codex",
            "providerID": "openai",
            "tokens": { "total": 14133, "input": 1767, "output": 78, "reasoning": 22, "cache": { "read": 12288, "write": 0 } },
            "time": { "created": 1772782703469_i64, "completed": 1772782709478_i64 },
        })
    }

    /// A database like OpenCode's, with a credential table beside `message` that must never be read.
    fn make_db(tag: &str) -> PathBuf {
        let path = crate::core::test_dir(tag).join("opencode.db");
        let db = Connection::open(&path).expect("create db");
        db.execute_batch(
            "CREATE TABLE message (id text, session_id text, time_created integer, time_updated integer, data text);
             CREATE TABLE credential (id text, secret text);
             INSERT INTO credential VALUES ('c1', 'top-secret');",
        )
        .expect("schema");
        let mut insert = db
            .prepare("INSERT INTO message VALUES (?, 's1', ?, ?, ?)")
            .expect("insert");
        insert
            .execute(params![
                "msg_a",
                1772782703469_i64,
                1772782709478_i64,
                completed().to_string()
            ])
            .expect("msg_a");
        let mut pending = completed();
        pending["time"] = json!({ "created": 1772782710000_i64 });
        insert
            .execute(params![
                "msg_b",
                1772782710000_i64,
                1772782710000_i64,
                pending.to_string()
            ])
            .expect("msg_b");
        let user = json!({ "role": "user", "time": { "created": 1772782700000_i64 } });
        insert
            .execute(params![
                "msg_c",
                1772782700000_i64,
                1772782700000_i64,
                user.to_string()
            ])
            .expect("msg_c");
        path
    }

    fn open(tag: &str) -> ReadOnlyDb {
        open_read_only(&make_db(tag)).expect("open")
    }

    #[test]
    fn read_opencode_counts_completed_assistant_messages() {
        assert_eq!(
            read_opencode(&open("oc-counts"), 0.0),
            SqliteRead {
                records: vec![UsageRecord {
                    counts: TokenCounts {
                        input: 1767.0,
                        output: 78.0,
                        cache_write: 0.0,
                        cache_read: 12288.0,
                        reasoning: 22.0,
                    },
                    tool: ToolId::Opencode,
                    model: "gpt-5.3-codex".to_string(),
                    time: 1772782703469.0,
                    dedup_key: Some("opencode:msg_a".to_string()),
                }],
                next: 1772782710000.0,
            }
        );
    }

    #[test]
    fn read_opencode_only_reads_rows_updated_after_the_cursor() {
        assert_eq!(
            read_opencode(&open("oc-cursor"), 1772782710000.0),
            SqliteRead {
                records: vec![],
                next: 1772782710000.0,
            }
        );
    }

    #[test]
    fn read_opencode_without_a_message_table_returns_nothing() {
        let path = crate::core::test_dir("oc-empty").join("opencode.db");
        Connection::open(&path).expect("create db");
        assert_eq!(
            read_opencode(&open_read_only(&path).expect("open"), 42.0),
            SqliteRead {
                records: vec![],
                next: 42.0,
            }
        );
    }

    #[test]
    fn read_opencode_never_queries_credentials() {
        assert!(!MESSAGES_SINCE.to_lowercase().contains("credential"));
        assert!(!MESSAGES_SINCE.to_lowercase().contains("account"));
        assert!(!MESSAGES_SINCE.to_lowercase().contains("auth"));
        let mut db = open("oc-tables");
        let tables = db.watch_reads();
        assert_eq!(read_opencode(&db, 0.0).records.len(), 1);
        let tables = tables.lock().expect("tables");
        assert!(!tables.is_empty());
        assert!(tables.iter().all(|table| table == "message"), "{tables:?}");
    }

    /// Braces spelled so this module's own braces stay balanced for [`production_source`].
    const OPEN: char = '\u{7b}';
    const CLOSE: char = '\u{7d}';

    /// This file without its `#[cfg(test)]` items.
    fn production_source() -> String {
        let mut source = include_str!("opencode.rs");
        let mut kept = String::new();
        while let Some(at) = source.find("#[cfg(test)]") {
            kept.push_str(&source[..at]);
            let item = &source[at + "#[cfg(test)]".len()..];
            let end = match (item.find(';'), item.find(OPEN)) {
                (Some(semicolon), Some(brace)) if semicolon < brace => semicolon + 1,
                (_, Some(brace)) => {
                    let mut depth = 0;
                    brace
                        + item[brace..]
                            .char_indices()
                            .find_map(|(index, c)| {
                                depth += match c {
                                    OPEN => 1,
                                    CLOSE => -1,
                                    _ => 0,
                                };
                                (depth == 0).then_some(index + 1)
                            })
                            .expect("balanced test item")
                }
                (Some(semicolon), None) => semicolon + 1,
                (None, None) => item.len(),
            };
            source = &item[end..];
        }
        kept + source
    }

    /// Every `const` and `static` item in `source` as `(name, type, value)`.
    fn items(source: &str) -> Vec<(String, String, String)> {
        let mut items = Vec::new();
        let mut lines = source.lines();
        while let Some(line) = lines.next() {
            let line = line.trim_start();
            let line = ["pub(crate) ", "pub(super) ", "pub "]
                .iter()
                .find_map(|visibility| line.strip_prefix(visibility))
                .unwrap_or(line);
            let Some(rest) = line
                .strip_prefix("const ")
                .or_else(|| line.strip_prefix("static "))
            else {
                continue;
            };
            if rest.starts_with("fn ") {
                continue;
            }
            let mut item = rest.to_string();
            while !item.trim_end().ends_with(';') {
                item.push(' ');
                item.push_str(lines.next().expect("item ends with ;").trim());
            }
            let (name, rest) = item.split_once(':').expect("const has a type");
            let (kind, value) = rest.split_once('=').expect("const has a value");
            items.push((
                name.trim().to_string(),
                kind.trim().to_string(),
                value.trim().trim_end_matches(';').trim_end().to_string(),
            ));
        }
        items
    }

    fn words(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    fn tables(statement: &str) -> Vec<String> {
        words(statement)
            .windows(2)
            .filter(|pair| pair[0] == "from" || pair[0] == "join")
            .map(|pair| pair[1].clone())
            .collect()
    }

    fn looks_like_sql(text: &str) -> bool {
        const KEYWORDS: [&str; 8] = [
            "select", "insert", "update", "delete", "pragma", "attach", "from", "join",
        ];
        words(text)
            .iter()
            .any(|word| KEYWORDS.contains(&word.as_str()))
    }

    /// The SQL each string item holds. Panics on a string item that isn't one plain literal, and
    /// on any other item with text in it that looks like SQL.
    fn statements(source: &str) -> Vec<(String, String)> {
        let mut statements = Vec::new();
        for (name, kind, value) in items(source) {
            if !kind.contains("str") {
                let quoted = value.split('"').skip(1).step_by(2);
                for text in quoted {
                    assert!(!looks_like_sql(text), "SQL in the const {name}: {text}");
                }
                continue;
            }
            let literal = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .filter(|literal| !literal.contains(['"', '\\']));
            match (kind.as_str(), literal) {
                ("&str" | "&'static str", Some(literal)) => {
                    statements.push((name, literal.to_string()));
                }
                _ => panic!("can't read the const {name}: {kind} = {value}"),
            }
        }
        statements
    }

    #[test]
    fn opencode_queries_read_only_the_message_table() {
        let source = production_source();
        assert!(source.contains("fn read_session_messages"));
        assert!(!source.contains("fn tables("));

        let statements = statements(&source);
        assert_eq!(
            statements,
            [
                ("MESSAGES_SINCE".to_string(), MESSAGES_SINCE.to_string()),
                (
                    "SESSION_MESSAGES_SINCE".to_string(),
                    SESSION_MESSAGES_SINCE.to_string()
                ),
            ]
        );
        for (_, statement) in &statements {
            assert_eq!(tables(statement), ["message"], "{statement}");
        }

        let allowed = [
            "MESSAGES_SINCE)",
            "SESSION_MESSAGES_SINCE)",
            r#"None, "query_only", true)"#,
        ];
        let calls = [
            ".prepare(",
            ".prepare_cached(",
            ".query_row(",
            ".execute(",
            ".execute_batch(",
            ".pragma(",
            ".pragma_update(",
            ".pragma_query(",
            ".pragma_query_value(",
        ];
        let mut checked = 0;
        for call in calls {
            for (at, _) in source.match_indices(call) {
                let argument = &source[at + call.len()..];
                assert!(
                    allowed.iter().any(|allowed| argument.starts_with(allowed)),
                    "{call}{}",
                    argument.lines().next().unwrap_or_default()
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 3);
    }

    #[test]
    fn session_messages_carry_their_session_from_the_cursor() {
        let read = read_session_messages(&open("oc-sessions"), 1772782700000.0);
        assert_eq!(
            read.rows
                .iter()
                .map(|row| (row.id.as_str(), row.session_id.as_str(), row.updated))
                .collect::<Vec<_>>(),
            [
                ("msg_a", "s1", 1772782709478.0),
                ("msg_b", "s1", 1772782710000.0)
            ]
        );
        assert_eq!(read.rows[0].data, completed().to_string());
        assert_eq!(read.next, 1772782710000.0);
    }

    /// Values node:sqlite hands over as JS values: NULL ids print as "null", TEXT cursors go through `Number`.
    #[test]
    fn null_and_zero_completed_rows_skip() {
        let path = crate::core::test_dir("oc-falsy").join("opencode.db");
        let db = Connection::open(&path).expect("create db");
        db.execute_batch("CREATE TABLE message (id, time_updated, data)")
            .expect("schema");
        let with_completed = |completed: Value| {
            json!({ "role": "assistant", "modelID": "m", "tokens": { "input": 1 },
                    "time": { "created": 1, "completed": completed } })
            .to_string()
        };
        let mut insert = db
            .prepare("INSERT INTO message VALUES (?, ?, ?)")
            .expect("insert");
        for (id, time_updated, completed) in [
            ("zero", 1, json!(0)),
            ("null", 2, Value::Null),
            ("empty", 3, json!("")),
            ("false", 4, json!(false)),
            ("text", 5, json!("done")),
        ] {
            insert
                .execute(params![id, time_updated, with_completed(completed)])
                .expect("row");
        }
        insert
            .execute(params![Option::<&str>::None, 6, with_completed(json!(1))])
            .expect("null id");
        insert
            .execute(params![7, "9", with_completed(json!(1))])
            .expect("text cursor");
        insert
            .execute(params![8, 10, b"{}".to_vec()])
            .expect("blob data");
        insert
            .execute(params!["nan", "x", with_completed(json!(1))])
            .expect("nan cursor");
        drop(insert);
        let keys = |read: &SqliteRead| -> Vec<String> {
            read.records
                .iter()
                .filter_map(|record| record.dedup_key.clone())
                .collect()
        };

        let read = read_opencode(&open_read_only(&path).expect("open"), -1.0);
        assert_eq!(
            keys(&read),
            [
                "opencode:text",
                "opencode:null",
                "opencode:7",
                "opencode:nan"
            ]
        );
        assert!(read.next.is_nan());

        db.execute("DELETE FROM message WHERE id = 'nan'", [])
            .expect("delete");
        let read = read_opencode(&open_read_only(&path).expect("open"), -1.0);
        assert_eq!(
            keys(&read),
            ["opencode:text", "opencode:null", "opencode:7"]
        );
        assert_eq!(read.next, 10.0);

        let read = read_opencode(&open_read_only(&path).expect("open"), f64::NAN);
        assert!(read.records.is_empty());
        assert!(read.next.is_nan());
    }

    #[test]
    fn integers_beyond_js_precision_fail_the_whole_read() {
        let path = make_db("oc-big");
        let db = Connection::open(&path).expect("open rw");
        db.execute(
            "UPDATE message SET time_updated = 9007199254740993 WHERE id = 'msg_c'",
            [],
        )
        .expect("update");
        assert_eq!(
            read_opencode(&open_read_only(&path).expect("open"), 7.0),
            SqliteRead {
                records: vec![],
                next: 7.0,
            }
        );
    }

    #[test]
    fn invalid_utf8_text_is_replaced_not_refused() {
        let path = make_db("oc-utf8");
        let db = Connection::open(&path).expect("open rw");
        db.execute(
            "UPDATE message SET id = CAST(x'61ff' AS TEXT) WHERE id = 'msg_a'",
            [],
        )
        .expect("update");
        let read = read_opencode(&open_read_only(&path).expect("open"), 0.0);
        assert_eq!(
            read.records[0].dedup_key.as_deref(),
            Some("opencode:a\u{FFFD}")
        );
    }

    #[test]
    fn open_read_only_refuses_writes_and_never_creates_the_file() {
        let db = open("oc-readonly");
        assert!(db.0.execute("DELETE FROM credential", []).is_err());
        assert!(db.0.execute_batch("CREATE TABLE extra (x)").is_err());
        let missing = crate::core::test_dir("oc-missing").join("opencode.db");
        assert!(open_read_only(&missing).is_err());
        assert!(!missing.exists());
    }

    #[cfg(windows)]
    #[test]
    fn open_read_only_takes_paths_with_uri_characters() {
        let dir = crate::core::test_dir("oc-uri").join("a#b%41 d");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::copy(make_db("oc-uri-source"), dir.join("opencode.db")).expect("copy");
        let db = open_read_only(&dir.join("opencode.db")).expect("open");
        assert_eq!(read_opencode(&db, 0.0).records.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn open_read_only_takes_paths_with_uri_characters_or_two_leading_slashes() {
        let dir = crate::core::test_dir("oc-uri").join("a?b#c%41 d");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::copy(make_db("oc-uri-source"), dir.join("opencode.db")).expect("copy");
        let slashes = make_db("oc-slashes");
        for (case, path) in [
            ("uri characters", dir.join("opencode.db")),
            (
                "two leading slashes",
                PathBuf::from(format!("/{}", slashes.display())),
            ),
        ] {
            assert_eq!(
                read_opencode(&open_read_only(&path).expect("open"), 0.0)
                    .records
                    .len(),
                1,
                "{case}"
            );
        }
    }
}
