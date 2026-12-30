//! Memory store (M2, RFC-0006): episodic/semantic/procedural entries as
//! Markdown + front-matter under `<data_dir>/memory/`, with a rebuildable
//! SQLite FTS index. Files are the source of truth; the index is a cache.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::RequestRouter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryType {
    Episodic,
    Semantic,
    Procedural,
}

impl MemoryType {
    fn as_str(self) -> &'static str {
        match self {
            MemoryType::Episodic => "episodic",
            MemoryType::Semantic => "semantic",
            MemoryType::Procedural => "procedural",
        }
    }

    pub(crate) fn from_wire(raw: &str) -> Option<Self> {
        match raw {
            "episodic" => Some(MemoryType::Episodic),
            "semantic" => Some(MemoryType::Semantic),
            "procedural" => Some(MemoryType::Procedural),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub kind: MemoryType,
    pub created: String,
    pub source_refs: Vec<String>,
    pub tags: Vec<String>,
    pub confidence: f32,
    pub origin: String,
    /// Last time retrieval surfaced this note; resets the recency clock
    /// (Generative Agents). Derived signal — the index column is refreshed
    /// on search, files carry it when known.
    pub last_accessed: Option<String>,
    pub body: String,
}

impl MemoryEntry {
    pub fn new(kind: MemoryType, body: String) -> Self {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Self {
            id: format!("mem_{}", Ulid::from_parts((ms as u64) << 16 | 1, 0)),
            kind,
            created: iso_utc(ms),
            source_refs: Vec::new(),
            tags: Vec::new(),
            confidence: 1.0,
            origin: "auto".to_string(),
            last_accessed: None,
            body,
        }
    }

    fn to_markdown(&self) -> String {
        let mut out = String::from("---\n");
        out.push_str(&format!("id: {}\n", self.id));
        out.push_str(&format!("type: {}\n", self.kind.as_str()));
        out.push_str(&format!("created: {}\n", self.created));
        out.push_str(&format!("source_refs: [{}]\n", self.source_refs.join(", ")));
        out.push_str(&format!("tags: [{}]\n", self.tags.join(", ")));
        out.push_str(&format!("confidence: {:.2}\n", self.confidence));
        out.push_str(&format!("origin: {}\n", self.origin));
        if let Some(last) = &self.last_accessed {
            out.push_str(&format!("last_accessed: {last}\n"));
        }
        out.push_str("---\n\n");
        out.push_str(&self.body);
        out.push('\n');
        out
    }

    fn from_markdown(text: &str, path: &Path) -> Result<Self, String> {
        let rest = text
            .strip_prefix("---\n")
            .ok_or_else(|| format!("{}: missing front-matter", path.display()))?;
        let (front, body) = rest
            .split_once("\n---\n")
            .ok_or_else(|| format!("{}: unterminated front-matter", path.display()))?;
        let mut fields: HashMap<String, String> = HashMap::new();
        for line in front.lines() {
            if let Some((key, value)) = line.split_once(": ") {
                fields.insert(key.trim().to_string(), value.trim().to_string());
            }
        }
        let list = |key: &str| -> Vec<String> {
            fields
                .get(key)
                .map(|raw| {
                    // Exactly one outer bracket pair: `trim_matches` ate the
                    // brackets of a ref that is itself bracketed, so a
                    // `[deleted-capture]` ref came back as `[deleted-capture`
                    // (or bare `deleted-capture` when it was the only ref) as
                    // soon as the index was rebuilt from the file.
                    let raw = raw
                        .strip_prefix('[')
                        .and_then(|inner| inner.strip_suffix(']'))
                        .unwrap_or(raw);
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let id = fields
            .get("id")
            .cloned()
            .ok_or_else(|| format!("{}: missing id", path.display()))?;
        let kind = fields
            .get("type")
            .and_then(|t| MemoryType::from_wire(t))
            .ok_or_else(|| format!("{}: bad type", path.display()))?;
        Ok(Self {
            id,
            kind,
            created: fields
                .get("created")
                .cloned()
                .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string()),
            source_refs: list("source_refs"),
            tags: list("tags"),
            confidence: fields
                .get("confidence")
                .and_then(|c| c.parse().ok())
                .unwrap_or(1.0),
            origin: fields.get("origin").cloned().unwrap_or_else(|| "auto".to_string()),
            last_accessed: fields.get("last_accessed").cloned(),
            body: body.trim().to_string(),
        })
    }
}

/// RFC3339 UTC from epoch milliseconds (civil-from-days, chrono-free —
/// mirrors capture_store::day_string).
/// Adds columns older stores predate. SQLite has no `ADD COLUMN IF NOT
/// EXISTS`, so presence is checked through the table info.
fn migrate_index(conn: &Connection) {
    let has = |col: &str| {
        conn.prepare("PRAGMA table_info(memory)")
            .and_then(|mut stmt| {
                let names = stmt
                    .query_map([], |row| row.get::<_, String>(1))
                    .map(|rows| rows.filter_map(|r| r.ok()).collect::<Vec<_>>())?;
                Ok::<_, rusqlite::Error>(names.iter().any(|n| n == col))
            })
            .unwrap_or(false)
    };
    if !has("origin") {
        let _ = conn.execute(
            "ALTER TABLE memory ADD COLUMN origin TEXT NOT NULL DEFAULT 'auto'",
            [],
        );
    }
    if !has("last_accessed") {
        let _ = conn.execute("ALTER TABLE memory ADD COLUMN last_accessed TEXT", []);
    }
}

pub fn iso_utc(ts_ms: u64) -> String {
    let days = (ts_ms / 86_400_000) as i64;
    let date = civil_from_days(days);
    let secs = (ts_ms % 86_400_000) / 1000;
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        date,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn civil_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn age_ms_from_iso(iso: &str) -> u64 {
    // Only the date part is needed for an age estimate (day granularity).
    let days_since_epoch = |y: i64, m: i64, d: i64| {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    };
    let parts: Vec<i64> = iso
        .get(0..10)
        .unwrap_or("1970-01-01")
        .split('-')
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.len() != 3 {
        return 0;
    }
    let file_days = days_since_epoch(parts[0], parts[1], parts[2]);
    let now_days = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        / 86_400_000) as i64;
    now_days.saturating_sub(file_days) as u64 * 86_400_000
}

/// What a `source_refs` entry becomes once its capture is deleted
/// (RFC-0003 §4.7). Hyphenated on purpose: the index joins refs with spaces
/// and splits them back on whitespace, so a literal `[deleted capture]` would
/// come back as two refs, `[deleted` and `capture]`.
pub const DELETED_CAPTURE_REF: &str = "[deleted-capture]";

pub struct MemoryStore {
    conn: std::sync::Mutex<Connection>,
    root: PathBuf,
    fts: bool,
}

const INDEX_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS memory (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    created TEXT NOT NULL,
    tags TEXT NOT NULL,
    source_refs TEXT NOT NULL,
    path TEXT NOT NULL,
    body TEXT NOT NULL,
    origin TEXT NOT NULL DEFAULT 'auto',
    last_accessed TEXT
);
";

impl MemoryStore {
    pub fn open(root: &Path) -> Result<Self, String> {
        let memory_root = root.join("memory");
        for dir in ["episodic", "semantic", "procedural", "digest", "archive"] {
            std::fs::create_dir_all(memory_root.join(dir)).map_err(|e| format!("mkdir: {e}"))?;
        }
        let conn =
            Connection::open(memory_root.join("index.sqlite")).map_err(|e| e.to_string())?;
        conn.execute_batch(INDEX_SCHEMA).map_err(|e| e.to_string())?;
        migrate_index(&conn);
        let fts = conn
            .execute_batch(
                "CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(body, tags, content='memory', content_rowid='rowid');",
            )
            .is_ok();
        let store = Self {
            conn: std::sync::Mutex::new(conn),
            root: memory_root,
            fts,
        };
        store.rebuild_if_drifted().map_err(|e| e.to_string())?;
        Ok(store)
    }

    /// Opens the memory index without creating directories, files, schemas or
    /// writing anything (RFC-0020 §5). An absent index reads as an empty store
    /// from an in-memory connection; an existing index is opened read-only
    /// with a busy timeout and no migration or FTS rebuild.
    pub fn open_read_only(root: &Path) -> Result<Self, String> {
        let memory_root = root.join("memory");
        let db = memory_root.join("index.sqlite");
        let conn = if db.is_file() {
            let conn =
                Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|e| e.to_string())?;
            conn.busy_timeout(std::time::Duration::from_secs(5))
                .map_err(|e| e.to_string())?;
            conn
        } else {
            let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
            conn.busy_timeout(std::time::Duration::from_secs(5))
                .map_err(|e| e.to_string())?;
            conn.execute_batch(INDEX_SCHEMA).map_err(|e| e.to_string())?;
            conn
        };
        let fts = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'memory_fts'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|count| count > 0)
            .unwrap_or(false);
        Ok(Self {
            conn: std::sync::Mutex::new(conn),
            root: memory_root,
            fts,
        })
    }

    fn entry_path(&self, entry: &MemoryEntry) -> PathBuf {
        match entry.kind {
            MemoryType::Episodic => {
                let date = &entry.created[0..10];
                let mut parts = vec!["episodic".to_string()];
                parts.extend(date.split('-').map(str::to_string));
                self.root.join(parts.join("/")).join(format!("{}.md", entry.id))
            }
            _ => self
                .root
                .join(entry.kind.as_str())
                .join(format!("{}.md", entry.id)),
        }
    }

    /// Yesterday's digest as `refresh_digest` wrote it, or nothing when it has
    /// not been written yet. A missing file is an empty digest, not an error:
    /// a fresh profile has no day to summarise, and that is a quiet day.
    pub fn digest(&self) -> String {
        std::fs::read_to_string(self.root.join("digest").join("MEMORY.md")).unwrap_or_default()
    }

    /// Writes the entry file, inserts the index row, refreshes the digest.
    /// The index is the mirror of the file — one writer (this process), no
    /// triggers needed.
    pub fn write(&self, entry: &MemoryEntry) -> Result<(), String> {
        let path = self.entry_path(entry);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
        std::fs::write(&path, entry.to_markdown()).map_err(|e| format!("write: {e}"))?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO memory (id, kind, created, tags, source_refs, path, body, origin, last_accessed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            rusqlite::params![
                entry.id,
                entry.kind.as_str(),
                entry.created,
                entry.tags.join(" "),
                entry.source_refs.join(" "),
                path.strip_prefix(&self.root)
                    .unwrap_or(&path)
                    .display()
                    .to_string(),
                entry.body,
                entry.origin,
                entry.last_accessed,
            ],
        )
        .map_err(|e| e.to_string())?;
        drop(conn);
        self.reindex()
    }

    /// Rebuilds the FTS mirror and the digest from the index — the shared
    /// tail of every mutation (write, archive, restore).
    fn reindex(&self) -> Result<(), String> {
        {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            if self.fts {
                let _ = conn.execute("INSERT INTO memory_fts(memory_fts) VALUES('delete-all')", []);
                let _ = conn.execute(
                    "INSERT INTO memory_fts(rowid, body, tags)
                     SELECT rowid, body, tags FROM memory",
                    [],
                );
            }
        }
        self.refresh_digest()
    }

    fn refresh_digest(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT kind, body, tags FROM memory
                 WHERE kind != 'episodic' ORDER BY created DESC LIMIT 50",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect::<Vec<_>>();
        let mut digest = String::from("# Memory digest (generated — do not edit)\n\n");
        for kind in ["semantic", "procedural"] {
            let notes = rows.iter().filter(|(k, ..)| k == kind).collect::<Vec<_>>();
            if notes.is_empty() {
                continue;
            }
            digest.push_str(&format!("## {kind}\n\n"));
            for (_, body, tags) in notes {
                let title = body.lines().next().unwrap_or("(untitled)").trim_start_matches("# ").to_string();
                digest.push_str(&format!("- {title}"));
                if !tags.is_empty() {
                    digest.push_str(&format!("  [{tags}]"));
                }
                digest.push('\n');
            }
            digest.push('\n');
        }
        std::fs::write(self.root.join("digest").join("MEMORY.md"), digest)
            .map_err(|e| format!("digest: {e}"))
    }

    /// Files win: rescan when the index disagrees with the directory tree.
    fn rebuild_if_drifted(&self) -> Result<(), String> {
        let file_count = self.scan_files()?.len();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let indexed: i64 = conn
            .query_row("SELECT COUNT(*) FROM memory", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        drop(conn);
        if file_count != indexed as usize {
            self.rebuild()?;
        }
        Ok(())
    }

    fn scan_files(&self) -> Result<Vec<(PathBuf, MemoryEntry)>, String> {
        let mut found = Vec::new();
        for kind_dir in ["episodic", "semantic", "procedural"] {
            let base = self.root.join(kind_dir);
            let mut stack = vec![base];
            while let Some(dir) = stack.pop() {
                let entries = match std::fs::read_dir(&dir) {
                    Ok(e) => e,
                    Err(_) => continue,
                };
                for entry in entries.filter_map(|e| e.ok()) {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
                        let text = std::fs::read_to_string(&path)
                            .map_err(|e| format!("{}: {e}", path.display()))?;
                        if let Ok(parsed) = MemoryEntry::from_markdown(&text, &path) {
                            found.push((path, parsed));
                        }
                    }
                }
            }
        }
        Ok(found)
    }

    pub fn rebuild(&self) -> Result<usize, String> {
        let files = self.scan_files()?;
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("DELETE FROM memory;").map_err(|e| e.to_string())?;
        for (path, entry) in &files {
            conn.execute(
                "INSERT OR REPLACE INTO memory (id, kind, created, tags, source_refs, path, body, origin, last_accessed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    entry.id,
                    entry.kind.as_str(),
                    entry.created,
                    entry.tags.join(" "),
                    entry.source_refs.join(" "),
                    path.strip_prefix(&self.root)
                        .unwrap_or(path)
                        .display()
                        .to_string(),
                    entry.body,
                    entry.origin,
                    entry.last_accessed,
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        if self.fts {
            let _ = conn.execute("INSERT INTO memory_fts(memory_fts) VALUES('delete-all')", []);
            let _ = conn.execute(
                "INSERT INTO memory_fts(rowid, body, tags) SELECT rowid, body, tags FROM memory",
                [],
            );
        }
        drop(conn);
        self.refresh_digest()?;
        Ok(files.len())
    }

    /// FTS bm25 when available, token-LIKE otherwise; episodic recency boost;
    /// at most 3 of one type in the top-k (RFC-0006 §4.4).
    /// RFC-0011 D1 dedupe: an identical saved body returns the existing note
    /// so the UI can say "already saved" instead of writing a copy.
    /// RFC-0003 §4.7 / RFC-0009 §4.5: a note derived from a capture keeps its
    /// body when that capture is deleted, but its ref must stop naming a file
    /// that is gone. Each ref naming a deleted capture becomes
    /// [`DELETED_CAPTURE_REF`], and the entry goes back through `write`, so the
    /// Markdown file, the rebuilt index and the digest all carry the marker.
    /// Returns how many entries changed.
    pub fn mark_deleted_captures(&self, capture_ids: &[String]) -> Result<usize, String> {
        let gone: Vec<String> = capture_ids
            .iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        if gone.is_empty() {
            return Ok(0);
        }
        let paths: Vec<String> = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn
                .prepare("SELECT path FROM memory")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let mut marked = 0;
        for rel in paths {
            let path = self.root.join(&rel);
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(mut entry) = MemoryEntry::from_markdown(&text, &path) else {
                continue;
            };
            let mut changed = false;
            for reference in entry.source_refs.iter_mut() {
                if gone.iter().any(|id| id.as_str() == reference.as_str()) {
                    *reference = DELETED_CAPTURE_REF.to_string();
                    changed = true;
                }
            }
            if changed {
                self.write(&entry)?;
                marked += 1;
            }
        }
        Ok(marked)
    }

    pub fn find_identical(&self, body: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id FROM memory WHERE body = ?1 LIMIT 1",
            rusqlite::params![body],
            |row| row.get::<_, String>(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other.to_string()),
        })
    }

    /// Newest-first listing for the management surface (F-16); a query
    /// filters through the same FTS path as search.
    pub fn list(&self, query: Option<&str>, k: usize) -> Result<Vec<MemoryRow>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let mut stmt;
        let rows: Vec<(String, String, String, String, String)> = match query {
            Some(q) if self.fts => {
                stmt = conn
                    .prepare(
                        "SELECT m.id, m.kind, m.created, m.source_refs, m.body
                         FROM memory m JOIN memory_fts ON m.rowid = memory_fts.rowid
                         WHERE memory_fts MATCH ?1 ORDER BY bm25(memory_fts) LIMIT ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let iter = stmt
                    .query_map(rusqlite::params![fts_query(q), k as i64], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                iter.filter_map(|r| r.ok()).collect()
            }
            Some(q) => {
                let pattern = format!("%{}%", q.replace('%', ""));
                stmt = conn
                    .prepare(
                        "SELECT id, kind, created, source_refs, body FROM memory
                         WHERE body LIKE ?1 ORDER BY created DESC LIMIT ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let iter = stmt
                    .query_map(rusqlite::params![pattern, k as i64], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                iter.filter_map(|r| r.ok()).collect()
            }
            None => {
                stmt = conn
                    .prepare(
                        "SELECT id, kind, created, source_refs, body FROM memory
                         ORDER BY created DESC LIMIT ?1",
                    )
                    .map_err(|e| e.to_string())?;
                let iter = stmt
                    .query_map(rusqlite::params![k as i64], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                iter.filter_map(|r| r.ok()).collect()
            }
        };
        Ok(rows
            .into_iter()
            .map(|(id, kind, created, refs, body)| MemoryRow {
                id,
                kind,
                created,
                source_refs: refs.split_whitespace().map(str::to_string).collect(),
                snippet: snippet_of(&body, 160),
            })
            .collect())
    }

    /// RFC-0011 D4: archive-first. The note leaves retrieval but nothing is
    /// deleted — the markdown moves to `memory/archive/` and `restore` puts
    /// it back.
    pub fn archive(&self, id: &str) -> Result<(), String> {
        let rel: String = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let rel = conn
                .query_row(
                    "SELECT path FROM memory WHERE id = ?1",
                    rusqlite::params![id],
                    |row| row.get::<_, String>(0),
                )
                .map_err(|_| format!("no such memory: {id}"))?;
            conn.execute("DELETE FROM memory WHERE id = ?1", rusqlite::params![id])
                .map_err(|e| e.to_string())?;
            rel
        };
        let src = self.root.join(&rel);
        let dest = self.root.join("archive").join(format!("{id}.md"));
        std::fs::rename(&src, &dest).map_err(|e| format!("archive move: {e}"))?;
        self.reindex()
    }

    /// The archived notes, newest first — for the restore list.
    pub fn archived(&self) -> Result<Vec<MemoryRow>, String> {
        let dir = self.root.join("archive");
        let mut rows = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(parsed) = MemoryEntry::from_markdown(&text, &path) else {
                    continue;
                };
                rows.push(MemoryRow {
                    id: parsed.id,
                    kind: parsed.kind.as_str().to_string(),
                    created: parsed.created,
                    source_refs: parsed.source_refs,
                    snippet: snippet_of(&parsed.body, 160),
                });
            }
        }
        rows.sort_by(|a, b| b.created.cmp(&a.created));
        Ok(rows)
    }

    /// Yesterday's diary for the reflection pass (RFC-0011 D7): episodic
    /// entries created at or after `since_iso`, newest first.
    pub fn episodic_since(
        &self,
        since_iso: &str,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, created, body, source_refs FROM memory
                 WHERE kind = 'episodic' AND created >= ?1
                 ORDER BY created DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![since_iso, limit as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect::<Vec<_>>();
        drop(stmt);
        drop(conn);
        Ok(rows
            .into_iter()
            .map(|(id, created, body, refs)| {
                serde_json::json!({
                    "id": id,
                    "created": created,
                    "body": body,
                    "source_refs": refs.split_whitespace().map(str::to_string).collect::<Vec<_>>(),
                })
            })
            .collect())
    }

    /// Marker for "reflection already ran for this day" (RFC-0011 D7).
    pub fn reflection_marker_path(&self) -> PathBuf {
        self.root.join("digest").join(".last-reflection")
    }

    /// Where reflection queues supersession proposals for the user.
    pub fn review_queue_path(&self) -> PathBuf {
        self.root.join("digest").join("REVIEW.md")
    }

    /// Puts an archived note back into its kind shard and the index.
    pub fn restore(&self, id: &str) -> Result<(), String> {
        let path = self.root.join("archive").join(format!("{id}.md"));
        let text = std::fs::read_to_string(&path).map_err(|_| format!("no archived memory: {id}"))?;
        let entry = MemoryEntry::from_markdown(&text, &path)?;
        self.write(&entry)?;
        std::fs::remove_file(&path).map_err(|e| format!("remove archived copy: {e}"))
    }

    pub fn search(
        &self,
        query: &str,
        kinds: Option<&[MemoryType]>,
        k: usize,
    ) -> Result<Vec<MemoryHit>, String> {
        self.search_impl(query, kinds, k, true)
    }

    /// Read-only twin of [`Self::search`] for the MCP server (RFC-0020 §5):
    /// same query, ranking and diversification, without the post-query
    /// `last_accessed` UPDATE that would write the index.
    pub fn search_read_only(
        &self,
        query: &str,
        kinds: Option<&[MemoryType]>,
        k: usize,
    ) -> Result<Vec<MemoryHit>, String> {
        self.search_impl(query, kinds, k, false)
    }

    fn search_impl(
        &self,
        query: &str,
        kinds: Option<&[MemoryType]>,
        k: usize,
        record_access: bool,
    ) -> Result<Vec<MemoryHit>, String> {
        if matches!(kinds, Some(ks) if ks.is_empty()) {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let type_filter = kinds
            .map(|ks| {
                let names: Vec<String> = ks.iter().map(|k| format!("'{}'", k.as_str())).collect();
                format!("AND kind IN ({})", names.join(","))
            })
            .unwrap_or_default();

        // Time-aware queries (RFC-0011 D6): a relative-date phrase becomes a
        // `created >=` filter instead of poisoning the keyword match.
        let (since_filter, query) = relative_since(query);
        let since_clause = since_filter
            .as_ref()
            .map(|since| format!("AND created >= '{since}'"))
            .unwrap_or_default();

        // id, kind, created, origin, last_accessed, body, source_refs, fts_norm
        let scored: Vec<(String, String, String, String, Option<String>, String, String, f64)> =
            if self.fts && !query.is_empty() {
                let sql = format!(
                    "SELECT m.id, m.kind, m.created, m.origin, m.last_accessed, m.body, m.source_refs, bm25(memory_fts)
                     FROM memory m JOIN memory_fts ON m.rowid = memory_fts.rowid
                     WHERE memory_fts MATCH ?1 {type_filter} {since_clause}
                     ORDER BY bm25(memory_fts) LIMIT 50"
                );
                conn.prepare(&sql)
                    .map_err(|e| e.to_string())?
                    .query_map(rusqlite::params![fts_query(&query)], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                            row.get::<_, f64>(7)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?
                    .filter_map(|r| r.ok())
                    .map(|row| {
                        // FTS5's bm25 is more-negative-is-better, so the
                        // composite weight must grow with |bm25| — a naive
                        // 1/(1+|rank|) inverted quality and let weak stopword
                        // matches outrank real hits.
                        let mut row = row;
                        row.7 = row.7.abs() / (1.0 + row.7.abs());
                        row
                    })
                    .collect()
            } else {
                // No keyword left (a pure "what did I save last week?") or no
                // FTS: rank the date window by recency alone.
                let pattern = format!("%{}%", query.replace('%', ""));
                let sql = format!(
                    "SELECT id, kind, created, origin, last_accessed, body, source_refs, 0.5 FROM memory
                     WHERE (body LIKE ?1 OR ?1 = '%%') {type_filter} {since_clause}
                     ORDER BY created DESC LIMIT 50"
                );
                conn.prepare(&sql)
                    .map_err(|e| e.to_string())?
                    .query_map(rusqlite::params![pattern], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                            row.get::<_, f64>(7)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?
                    .filter_map(|r| r.ok())
                    .collect()
            };

        let mut hits: Vec<MemoryHit> = scored
            .into_iter()
            .map(|(id, kind, created, origin, last_accessed, body, refs, fts)| {
                let score = composite_score(&kind, &origin, &created, last_accessed.as_deref(), fts);
                let snippet = snippet_of(&body, 140);
                MemoryHit {
                    id,
                    kind,
                    created,
                    snippet,
                    score,
                    source_refs: refs
                        .split_whitespace()
                        .map(str::to_string)
                        .collect(),
                }
            })
            .collect();
        hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

        let mut diversified = Vec::new();
        let mut per_type: HashMap<String, usize> = HashMap::new();
        for hit in hits {
            let count = per_type.get(&hit.kind).copied().unwrap_or(0);
            if count < 3 {
                per_type.insert(hit.kind.clone(), count + 1);
                diversified.push(hit);
                if diversified.len() == k {
                    break;
                }
            }
        }

        if record_access {
            // Retrieval resets the recency clock on what it surfaced — the next
            // search sees these as fresher (Generative Agents).
            let now = iso_utc(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
            );
            for hit in &diversified {
                let _ = conn.execute(
                    "UPDATE memory SET last_accessed = ?1 WHERE id = ?2",
                    rusqlite::params![now, hit.id],
                );
            }
        }

        Ok(diversified)
    }

    pub fn lookup(&self, id: &str) -> Result<Option<MemoryEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, kind, created, tags, source_refs, body, origin, last_accessed FROM memory WHERE id = ?1",
            [id],
            |row| {
                Ok(MemoryEntry {
                    id: row.get(0)?,
                    kind: MemoryType::from_wire(&row.get::<_, String>(1)?)
                        .unwrap_or(MemoryType::Episodic),
                    created: row.get(2)?,
                    tags: split_ws(&row.get::<_, String>(3)?),
                    source_refs: split_ws(&row.get::<_, String>(4)?),
                    origin: row.get::<_, String>(6).unwrap_or_else(|_| "auto".to_string()),
                    last_accessed: row.get::<_, Option<String>>(7).ok().flatten(),
                    confidence: 1.0,
                    body: row.get(5)?,
                })
            },
        )
        .map(Some)
        .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e.to_string()) })
    }
}

fn split_ws(raw: &str) -> Vec<String> {
    raw.split_whitespace().map(str::to_string).collect()
}

/// Composite ranking weights (RFC-0011 D6; ScalyClaw/Generative-Agents
/// lineage): keyword match dominates, recency and importance break ties and
/// lift fresh/pinned notes over stale chatter.
const W_FTS: f64 = 0.6;
const W_REC: f64 = 0.2;
const W_IMP: f64 = 0.2;
/// Half-life of a note's recency score, in days.
const RECENCY_HALF_LIFE_DAYS: f64 = 14.0;

fn composite_score(
    kind: &str,
    origin: &str,
    created: &str,
    last_accessed: Option<&str>,
    fts: f64,
) -> f64 {
    let age_days = age_ms_from_iso(last_accessed.unwrap_or(created)) as f64 / 86_400_000.0;
    let recency = 0.5_f64.powf(age_days / RECENCY_HALF_LIFE_DAYS);
    let base: f64 = match kind {
        "semantic" => 0.8,
        "procedural" => 0.6,
        _ => 0.35,
    };
    let importance = if origin == "user-save" { (base + 0.2).min(1.0) } else { base };
    W_FTS * fts + W_REC * recency + W_IMP * importance
}

/// Extracts a relative-date phrase ("last week", "yesterday", "last 3 days")
/// from a query: returns the `created >=` floor and the query with the phrase
/// removed, so the words do not pollute the keyword match.
fn relative_since(query: &str) -> (Option<String>, String) {
    let lower = query.to_lowercase();
    let days_for = |word: &str| -> Option<u64> {
        match word {
            "today" => Some(0),
            "yesterday" => Some(1),
            "this week" | "last week" | "past week" | "recently" => Some(7),
            "this month" | "last month" | "past month" => Some(31),
            _ => None,
        }
    };
    for phrase in [
        "today",
        "yesterday",
        "this week",
        "last week",
        "past week",
        "recently",
        "this month",
        "last month",
        "past month",
    ] {
        if lower.contains(phrase) {
            let cleaned = lower.replacen(phrase, "", 1);
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let since = iso_utc(ms.saturating_sub(7 * 86_400_000));
            let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
            let cleaned = cleaned.replace(" ?", "?").replace(" ,", ",");
            return (Some(since), cleaned);
        }
    }
    // "last N days/weeks/months"
    let split: Vec<&str> = lower.split_whitespace().collect();
    for window in split.windows(3) {
        if window[0] == "last" {
            if let Ok(n) = window[1].parse::<u64>() {
                let unit = window[2].trim_end_matches('s');
                let mult = match unit {
                    "day" => Some(1),
                    "week" => Some(7),
                    "month" => Some(31),
                    _ => None,
                };
                if let Some(mult) = mult {
                    let cleaned = lower.replacen(&format!("last {} {}", window[1], window[2]), "", 1);
                    let ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let since = iso_utc(ms.saturating_sub(n * mult * 86_400_000));
                    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
            let cleaned = cleaned.replace(" ?", "?").replace(" ,", ",");
            return (Some(since), cleaned);
                }
            }
        }
    }
    let _ = days_for;
    (None, query.to_string())
}

fn snippet_of(body: &str, max: usize) -> String {
    let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    clean.chars().take(max).collect()
}

/// FTS5 prefix query: every token becomes `tok*` so short queries still hit.
fn fts_query(query: &str) -> String {
    query
        .split_whitespace()
        // Single-character tokens are stopwords with near-zero signal, but a
        // prefix match on "a"* still hits almost every document.
        .filter(|t| t.len() > 1)
        .map(|t| format!("\"{}\"*", t.trim_matches('"')))
        .collect::<Vec<_>>()
        .join(" OR ")
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryRow {
    pub id: String,
    pub kind: String,
    pub created: String,
    pub source_refs: Vec<String>,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryHit {
    pub id: String,
    pub kind: String,
    pub created: String,
    pub snippet: String,
    pub score: f64,
    pub source_refs: Vec<String>,
}

#[tauri::command]
pub fn memory_save_semantic(
    app: tauri::AppHandle,
    title: String,
    body: String,
    tags: Vec<String>,
    source_refs: Vec<String>,
) -> Result<serde_json::Value, String> {
    use tauri::Manager;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("data dir: {e}"))?;
    let store = MemoryStore::open(&dir)?;
    let body = if body.trim_start().starts_with('#') {
        body.trim().to_string()
    } else {
        format!("# {title}\n\n{body}")
    };
    // RFC-0011 D1: an identical save returns the existing note instead of a copy.
    if let Some(existing) = store.find_identical(&body)? {
        return Ok(serde_json::json!({ "id": existing, "created": false }));
    }
    let mut entry = MemoryEntry::new(MemoryType::Semantic, body);
    entry.tags = tags;
    entry.source_refs = source_refs;
    entry.origin = "user-save".to_string();
    store.write(&entry)?;
    Ok(serde_json::json!({ "id": entry.id, "created": true }))
}

fn memory_store(app: &tauri::AppHandle) -> Result<MemoryStore, String> {
    use tauri::Manager;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("data dir: {e}"))?;
    MemoryStore::open(&dir)
}

#[tauri::command]
pub fn memory_list(
    app: tauri::AppHandle,
    query: Option<String>,
) -> Result<serde_json::Value, String> {
    let store = memory_store(&app)?;
    let rows = store.list(query.as_deref(), 200)?;
    serde_json::to_value(rows).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn memory_archive(app: tauri::AppHandle, id: String) -> Result<(), String> {
    memory_store(&app)?.archive(&id)
}

#[tauri::command]
pub fn memory_archived_list(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let rows = memory_store(&app)?.archived()?;
    serde_json::to_value(rows).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn memory_restore(app: tauri::AppHandle, id: String) -> Result<(), String> {
    memory_store(&app)?.restore(&id)
}

pub struct MemoryRouter {
    store: std::sync::Arc<MemoryStore>,
}

impl MemoryRouter {
    pub fn new(store: std::sync::Arc<MemoryStore>) -> Self {
        Self { store }
    }

    fn search(&self, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        let query = params
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or("memory.search requires string query")?;
        let kinds = params
            .get("types")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|t| t.as_str().and_then(MemoryType::from_wire))
                    .collect::<Vec<_>>()
            });
        let k = params.get("k").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
        let hits = self
            .store
            .search(query, kinds.as_deref(), k.clamp(1, 10))?;
        serde_json::to_value(hits).map_err(|e| e.to_string())
    }

    fn digest(&self) -> Result<serde_json::Value, String> {
        Ok(serde_json::json!({ "digest": self.store.digest() }))
    }

    fn lookup(&self, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        let id = params
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or("memory.lookup requires string id")?;
        match self.store.lookup(id)? {
            Some(entry) => serde_json::to_value(entry).map_err(|e| e.to_string()),
            None => Err(format!("memory {id} not found")),
        }
    }

    /// RFC-0008:65 `memory.save`: a note the brain wrote, with its provenance.
    ///
    /// The research job lands its brief here (research-assistant R7): the body is
    /// the brief as streamed, `source_refs` are the pages the job actually read,
    /// and an identical note returns the existing id instead of a copy
    /// (RFC-0011 D1). Only the semantic store is writable — episodic entries are
    /// the app's own diary and never agent-written (RFC-0006).
    fn save(&self, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        let body = params
            .get("body")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .ok_or("memory.save requires a non-empty string body")?;
        let title = params
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        // A `## Findings` heading is not a title: only a top-level `# ` heading
        // makes the note already named, so a brief keeps the question above it.
        let body = if body.starts_with("# ") || title.is_empty() {
            body.to_string()
        } else {
            format!("# {title}\n\n{body}")
        };
        if let Some(existing) = self.store.find_identical(&body)? {
            return Ok(serde_json::json!({ "id": existing, "created": false }));
        }
        let origin = params
            .get("origin")
            .and_then(|v| v.as_str())
            .unwrap_or("agent");
        let mut entry = MemoryEntry::new(MemoryType::Semantic, body);
        entry.tags = string_list(params.get("tags"));
        entry.source_refs = string_list(params.get("source_refs"));
        entry.origin = origin.to_string();
        self.store.write(&entry)?;
        Ok(serde_json::json!({ "id": entry.id, "created": true }))
    }
}

/// A JSON array of strings, ignoring anything that is not one.
fn string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

impl RequestRouter for MemoryRouter {
    fn handles(&self, method: &str) -> bool {
        matches!(
            method,
            "memory.search" | "memory.lookup" | "memory.digest" | "memory.save"
        )
    }

    fn route(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        match method {
            "memory.search" => self.search(params),
            "memory.lookup" => self.lookup(params),
            "memory.digest" => self.digest(),
            "memory.save" => self.save(params),
            other => Err(format!("unknown method: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> MemoryStore {
        let dir = std::env::temp_dir().join(format!("ruoxi-mem-test-{tag}-{}", Ulid::generate()));
        MemoryStore::open(&dir).expect("open")
    }

    #[test]
    fn markdown_round_trip() {
        let mut entry = MemoryEntry::new(MemoryType::Semantic, "# Title\nBody.".to_string());
        entry.tags = vec!["study".to_string(), "bio".to_string()];
        entry.source_refs = vec!["cap_123".to_string()];
        entry.origin = "user-save".to_string();
        let parsed =
            MemoryEntry::from_markdown(&entry.to_markdown(), Path::new("x.md")).expect("parse");
        assert_eq!(entry, parsed);
    }

    #[test]
    fn save_route_keeps_its_sources_as_provenance() {
        let router = MemoryRouter::new(std::sync::Arc::new(temp_store("save-route")));
        let params = serde_json::json!({
            "title": "How did adoption change this year?",
            "body": "## Findings\n- Adoption grew 40% — https://example.org/report",
            "tags": ["research"],
            "source_refs": ["https://example.org/report"],
            "origin": "research",
        });
        let saved = router
            .route("memory.save", &params)
            .expect("a brief is saved");
        assert_eq!(saved["created"], serde_json::json!(true));
        let id = saved["id"].as_str().expect("an id");
        let entry = router
            .store
            .lookup(id)
            .expect("lookup")
            .expect("the note that was written");
        assert_eq!(entry.kind, MemoryType::Semantic);
        assert_eq!(entry.source_refs, vec!["https://example.org/report"]);
        assert_eq!(entry.origin, "research");
        assert!(
            entry.body.starts_with("# How did adoption change this year?"),
            "the question is the note's title, saw {:?}",
            entry.body
        );

        // RFC-0011 D1: the same brief is already kept, so it is not copied.
        let again = router
            .route("memory.save", &serde_json::json!({ "body": entry.body }))
            .expect("an identical save answers");
        assert_eq!(again["id"], saved["id"]);
        assert_eq!(again["created"], serde_json::json!(false));
    }

    #[test]
    fn episodic_lands_in_date_shard() {
        let store = temp_store("shard");
        let entry = MemoryEntry::new(MemoryType::Episodic, "asked about mitochondria".to_string());
        let path = store.entry_path(&entry);
        let date = &entry.created[0..10];
        assert!(path
            .to_string_lossy()
            .contains(&format!("episodic/{}/{}", &date[0..4], &date[5..7])));
        store.write(&entry).expect("write");
        assert!(path.exists());
    }

    #[test]
    fn identical_save_is_deduped() {
        let store = temp_store("dedupe");
        let body = "# Note\nSame text twice.".to_string();
        let mut entry = MemoryEntry::new(MemoryType::Semantic, body.clone());
        entry.origin = "user-save".to_string();
        store.write(&entry).expect("write");
        assert_eq!(store.find_identical(&body).expect("find"), Some(entry.id.clone()));
        assert_eq!(store.find_identical("different").expect("find"), None);
    }

    #[test]
    fn archive_leaves_search_and_restore_returns() {
        let store = temp_store("archive");
        let mut entry = MemoryEntry::new(
            MemoryType::Semantic,
            "# Keep me\nunique-needle-xyz lives here".to_string(),
        );
        entry.origin = "user-save".to_string();
        store.write(&entry).expect("write");
        assert!(!store.search("unique-needle-xyz", None, 10).expect("search").is_empty());

        store.archive(&entry.id).expect("archive");
        assert!(store.search("unique-needle-xyz", None, 10).expect("search").is_empty());
        let archived = store.archived().expect("archived");
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].id, entry.id);

        store.restore(&entry.id).expect("restore");
        assert!(!store.search("unique-needle-xyz", None, 10).expect("search").is_empty());
        assert!(store.archived().expect("archived").is_empty());
    }

    #[test]
    fn list_is_newest_first_and_query_filters() {
        let store = temp_store("list");
        let mut first = MemoryEntry::new(MemoryType::Semantic, "# A\nalpha-topic".to_string());
        first.origin = "user-save".to_string();
        first.created = "2026-01-01T00:00:00Z".to_string();
        store.write(&first).expect("write");
        let mut second = MemoryEntry::new(MemoryType::Semantic, "# B\nbeta-topic".to_string());
        second.origin = "user-save".to_string();
        second.created = "2026-01-02T00:00:00Z".to_string();
        store.write(&second).expect("write");

        let all = store.list(None, 10).expect("list");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, second.id);

        let filtered = store.list(Some("alpha-topic"), 10).expect("list");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, first.id);
    }

    #[test]
    fn relative_date_phrase_filters_without_poisoning_match() {
        let store = temp_store("time");
        let mut ancient = MemoryEntry::new(
            MemoryType::Semantic,
            "# Ancient\nkappa-fact from long ago".to_string(),
        );
        ancient.origin = "user-save".to_string();
        ancient.created = "2026-01-01T00:00:00Z".to_string();
        store.write(&ancient).expect("write");
        let mut fresh = MemoryEntry::new(
            MemoryType::Semantic,
            "# Fresh\nkappa-fact from today".to_string(),
        );
        fresh.origin = "user-save".to_string();
        fresh.created = iso_utc(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        );
        store.write(&fresh).expect("write");

        let windowed = store.search("kappa-fact last week", None, 10).expect("search");
        assert_eq!(windowed.len(), 1);
        assert_eq!(windowed[0].id, fresh.id);

        let unfiltered = store.search("kappa-fact", None, 10).expect("search");
        assert_eq!(unfiltered.len(), 2);
    }

    #[test]
    fn newer_note_wins_the_recency_tiebreak() {
        let store = temp_store("recency");
        let mut older = MemoryEntry::new(MemoryType::Semantic, "# A\nlambda-topic".to_string());
        older.created = "2026-01-01T00:00:00Z".to_string();
        store.write(&older).expect("write");
        let mut newer = MemoryEntry::new(MemoryType::Semantic, "# B\nlambda-topic".to_string());
        newer.created = "2026-06-01T00:00:00Z".to_string();
        store.write(&newer).expect("write");
        let hits = store.search("lambda-topic", None, 10).expect("search");
        assert_eq!(hits[0].id, newer.id);
    }

    #[test]
    fn user_save_outranks_auto_at_equal_age() {
        let store = temp_store("importance");
        let mut auto = MemoryEntry::new(MemoryType::Semantic, "# A\nmu-topic".to_string());
        auto.origin = "auto".to_string();
        auto.created = "2026-06-01T00:00:00Z".to_string();
        store.write(&auto).expect("write");
        let mut saved = MemoryEntry::new(MemoryType::Semantic, "# B\nmu-topic".to_string());
        saved.origin = "user-save".to_string();
        saved.created = "2026-06-01T00:00:00Z".to_string();
        store.write(&saved).expect("write");
        let hits = store.search("mu-topic", None, 10).expect("search");
        assert_eq!(hits[0].id, saved.id);
    }

    #[test]
    fn retrieval_bump_makes_the_survivor_sticky() {
        let store = temp_store("bump");
        for i in 0..2 {
            let mut entry = MemoryEntry::new(
                MemoryType::Semantic,
                format!("# {i}\nnu-topic identical body"),
            );
            entry.origin = "auto".to_string();
            entry.created = "2026-06-01T00:00:00Z".to_string();
            store.write(&entry).expect("write");
        }
        let first = store.search("nu-topic", None, 10).expect("search");
        let winner = first[0].id.clone();
        // The bump above reset the winner's recency clock, so a re-run of the
        // same search must keep it on top instead of flip-flopping.
        let second = store.search("nu-topic", None, 10).expect("search");
        assert_eq!(second[0].id, winner);
    }

    #[test]
    fn relative_since_parses_phrases_and_counts() {
        let (since, cleaned) = relative_since("What did I save last week?");
        assert!(since.is_some());
        assert_eq!(cleaned, "what did i save?");
        let (since, cleaned) = relative_since("notes from last 3 days");
        assert!(since.is_some());
        assert_eq!(cleaned, "notes from");
        let (since, cleaned) = relative_since("plain query");
        assert!(since.is_none());
        assert_eq!(cleaned, "plain query");
    }

    #[test]
    fn search_finds_and_diversifies() {
        let store = temp_store("search");
        for i in 0..4 {
            let mut e = MemoryEntry::new(
                MemoryType::Semantic,
                format!("# Note {i}\nmitochondria powers the cell"),
            );
            e.origin = "user-save".to_string();
            store.write(&e).expect("write");
        }
        store
            .write(&MemoryEntry::new(
                MemoryType::Procedural,
                "# Flow\nalways cite mitochondria papers".to_string(),
            ))
            .expect("write");
        let hits = store.search("mitochondria", None, 5).expect("search");
        assert!(!hits.is_empty());
        let semantic = hits.iter().filter(|h| h.kind == "semantic").count();
        assert!(semantic <= 3, "type diversification: {semantic}");
    }

    #[test]
    fn index_rebuilds_from_files_after_drift() {
        let store = temp_store("drift");
        let mut e = MemoryEntry::new(MemoryType::Semantic, "# Saved\nkrebs cycle notes".to_string());
        e.origin = "user-save".to_string();
        store.write(&e).expect("write");
        {
            let conn = store.conn.lock().unwrap();
            conn.execute("DELETE FROM memory", []).unwrap();
        }
        assert!(store.search("krebs", None, 5).unwrap().is_empty());
        store.rebuild().expect("rebuild");
        assert!(!store.search("krebs", None, 5).unwrap().is_empty());
        assert!(store.root.join("digest/MEMORY.md").exists());
    }

    #[test]
    fn deleting_a_capture_marks_its_ref() {
        let store = temp_store("deleted-capture");
        let mut note = MemoryEntry::new(
            MemoryType::Semantic,
            "# Krebs cycle\nA fact learned from a capture.".to_string(),
        );
        note.origin = "user-save".to_string();
        note.source_refs = vec!["cap_kept".to_string(), "cap_deleted".to_string()];
        store.write(&note).expect("write");

        let marked = store
            .mark_deleted_captures(&["cap_deleted".to_string()])
            .expect("mark");
        assert_eq!(marked, 1);

        let after = store.lookup(&note.id).expect("lookup").expect("entry");
        assert_eq!(
            after.source_refs,
            vec!["cap_kept".to_string(), DELETED_CAPTURE_REF.to_string()],
            "only the deleted capture's ref becomes the marker"
        );
        assert_eq!(
            after.body, note.body,
            "the note body is the user's, only its ref changes"
        );
    }

    #[test]
    fn a_marked_ref_survives_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "ruoxi-mem-test-reopen-{}",
            Ulid::generate()
        ));
        let (id, lone_id) = {
            let store = MemoryStore::open(&dir).expect("open");
            let mut note = MemoryEntry::new(
                MemoryType::Semantic,
                "# Krebs cycle\nA fact learned from a capture.".to_string(),
            );
            note.origin = "user-save".to_string();
            note.source_refs = vec!["cap_kept".to_string(), "cap_deleted".to_string()];
            store.write(&note).expect("write");
            // The worst case: the marker is the only ref, so the file line is
            // `source_refs: [[deleted-capture]]` and both bracket pairs matter.
            let mut lone = MemoryEntry::new(
                MemoryType::Semantic,
                "# Krebs cycle\nA lone citation of the same capture.".to_string(),
            );
            lone.origin = "user-save".to_string();
            lone.source_refs = vec!["cap_deleted".to_string()];
            store.write(&lone).expect("write");
            store
                .mark_deleted_captures(&["cap_deleted".to_string()])
                .expect("mark");
            (note.id, lone.id)
        };
        // Files are the source of truth: open the same directory again and
        // rebuild the index from the Markdown, as a restart with a lost index
        // would. The marker has to come back whole, not as a broken half.
        let reopened = MemoryStore::open(&dir).expect("reopen");
        reopened.rebuild().expect("rebuild");
        let entry = reopened.lookup(&id).expect("lookup").expect("entry");
        assert_eq!(
            entry.source_refs,
            vec!["cap_kept".to_string(), DELETED_CAPTURE_REF.to_string()],
            "the marker written to the file must survive the index rebuild"
        );
        let lone = reopened
            .lookup(&lone_id)
            .expect("lookup")
            .expect("lone entry");
        assert_eq!(
            lone.source_refs,
            vec![DELETED_CAPTURE_REF.to_string()],
            "a note whose only ref was the deleted capture keeps the whole marker"
        );
        let hits = reopened.search("krebs", None, 5).expect("search");
        let hit = hits
            .iter()
            .find(|h| h.id == id)
            .expect("the note is still searchable after the reopen");
        assert_eq!(
            hit.source_refs,
            vec!["cap_kept".to_string(), DELETED_CAPTURE_REF.to_string()],
            "memory.search serves the marker after a reopen"
        );
    }

    #[test]
    fn iso_utc_shape() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(86_400_000), "1970-01-02T00:00:00Z");
    }

    #[test]
    fn fts_query_quotes_and_prefixes() {
        assert_eq!(fts_query("krebs cycle"), "\"krebs\"* OR \"cycle\"*");
    }
}
