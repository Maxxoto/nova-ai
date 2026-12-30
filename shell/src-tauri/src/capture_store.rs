//! Capture store v0 (W3). RFC-0003 §4.3/§4.7 — date-sharded image files with
//! JSON sidecars, plus a derived SQLite index; exact-sha256 dedupe; retention
//! controls (delete-all / delete-day). The capture *mechanics* (screen APIs)
//! arrive with the S3-gated workstream; this module owns everything that
//! happens after pixels exist.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ulid::Ulid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Region,
    Window,
    Fullscreen,
}

impl Scope {
    fn as_str(self) -> &'static str {
        match self {
            Scope::Region => "region",
            Scope::Window => "window",
            Scope::Fullscreen => "fullscreen",
        }
    }
}

#[derive(Debug)]
pub enum StoreError {
    Io(std::io::Error),
    Db(rusqlite::Error),
    Serde(serde_json::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "io: {e}"),
            StoreError::Db(e) => write!(f, "db: {e}"),
            StoreError::Serde(e) => write!(f, "serde: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e)
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        StoreError::Serde(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// The rectangle the user dragged, in physical pixels of the stored frame.
///
/// A region capture stores the whole display with that box marked
/// (RFC-0003 §4.5), so this is the one thing that still says *where* the user
/// pointed: the timeline thumbnail crops back to it instead of showing the
/// dimmed full screenshot (`crate::timeline::capture_thumbnail`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// Where an answer written from a capture landed (R8 of
/// `docs/prd/write-the-answer-in-place.md`): the application the capture came
/// from, and which write path carried the text. Kept on the capture's own
/// record, so the timeline row that names a capture can also say where its
/// answer went.
///
/// The capture id is the record this hangs off — the row key and the sidecar's
/// `capture_id` — so it is not repeated here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsertionRecord {
    /// The captured window's application name, as the capture recorded it.
    /// `None` for a record that never learned one; an insertion only happens
    /// for a capture that carried a pid, which is the window path, which also
    /// carries the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_app: Option<String>,
    /// `accessibility` or `clipboard` — the same words
    /// `insert::InsertMethod` serializes to, so the panel and the store do not
    /// drift.
    pub method: String,
}

#[derive(Debug, Clone)]
pub struct NewCapture {
    pub scope: Scope,
    pub ts_ms: u64,
    pub display_id: String,
    pub app: Option<String>,
    pub window_title: Option<String>,
    pub w_px: i64,
    pub h_px: i64,
    pub scale: f64,
    pub image: Vec<u8>,
    pub ext: String,
    pub auto: bool,
    /// `Some` for a region capture: the box the user dragged, kept on the
    /// record so the thumbnail can show it again.
    pub selection: Option<Selection>,
    /// The process id of the window this capture came from, when the capture
    /// path knew one — the address a write path inserts into. Region,
    /// fullscreen and system-picker captures never learn it and store `None`.
    pub target_pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureRecord {
    pub capture_id: String,
    pub ts: u64,
    pub day: String,
    pub scope: String,
    pub display_id: String,
    pub app: Option<String>,
    pub window_title: Option<String>,
    pub path: String,
    pub w_px: i64,
    pub h_px: i64,
    pub scale: f64,
    pub sha256: String,
    pub retention: String,
    pub auto: bool,
    /// The region capture's selection; absent for window/fullscreen captures
    /// and for sidecars written before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    /// The captured window's process id — the one field that addresses the
    /// application an answer would be written back into. Absent for the paths
    /// that never learn it and for captures taken before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_pid: Option<u32>,
    /// Where an answer was written from this capture, once one was (R8).
    /// Absent until a ⌘⏎ lands, and absent forever for a capture nothing was
    /// written into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insertion: Option<InsertionRecord>,
    /// Recognized screen text (RFC-0021); absent until Vision yields text or
    /// when extraction failed, and absent in sidecars written before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_text: Option<String>,
}

impl CaptureRecord {
    /// Whether the trim will spare this capture (RFC-0003 §4.7's pin). The
    /// timeline reports it so a row can show the state `plan_trim` honours,
    /// and no reader has to compare the raw `retention` string itself.
    pub fn is_pinned(&self) -> bool {
        self.retention == PINNED
    }
}

#[derive(Debug, Default)]
pub struct TimelineFilter {
    pub day: Option<String>,
    pub app: Option<String>,
    pub scope: Option<Scope>,
    /// Case-insensitive substring over metadata and recognized screen text
    /// (RFC-0021); absent/blank means no text filter.
    pub text: Option<String>,
    pub limit: u64,
    pub offset: u64,
}

/// What a delete removed: the rows' capture ids, plus the count for the callers
/// that only report how many captures are gone. The ids come from the same
/// locked statement that removes the rows, so a sweep of the memory refs never
/// has to rebuild `cap_…` from a file path.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct DeletedCaptures {
    pub capture_ids: Vec<String>,
    pub removed: usize,
}

/// What a trim removed: the ids it deleted, oldest first, and the bytes their
/// images held before they went. Summed from the sizes the plan already reads,
/// so a caller can say what a trim took without touching the store again.
///
/// Empty means a trim that selected nothing: a store still under its cap, or an
/// insert that wrote nothing because the image was already there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trimmed {
    pub capture_ids: Vec<String>,
    pub bytes: u64,
}

/// What one insert did: the record it stored (or the duplicate it found),
/// whether the store gained a capture, and what the trim that ran on the way
/// removed — RFC-0003 §4.7's "tray notification when trimming", handed to the
/// caller that can raise it.
#[derive(Debug, Clone)]
pub struct InsertOutcome {
    pub record: CaptureRecord,
    pub created: bool,
    pub trimmed: Trimmed,
}

pub struct CaptureStore {
    conn: Mutex<Connection>,
    root: PathBuf,
    /// What the store is allowed to keep. `insert` trims through it, so the
    /// cap holds without a caller remembering to ask — RFC-0003 §4.7.
    policy: Mutex<RetentionPolicy>,
}

impl CaptureStore {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("captures"))?;
        let conn = Connection::open(root.join("capture_index.sqlite"))?;
        // A capture insert and a settings-driven trim can open the same index
        // from two connections; wait for the other writer instead of failing
        // with SQLITE_BUSY and losing the capture or the trim.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        migrate_index(&conn);
        Ok(Self {
            conn: Mutex::new(conn),
            root: root.to_path_buf(),
            policy: Mutex::new(RetentionPolicy::default()),
        })
    }

    /// Opens the capture index without creating directories or files, running
    /// migrations or writing anything (RFC-0020 §5). An absent index reads as
    /// an empty store from an in-memory connection with the same schema; an
    /// existing index is opened read-only with a busy timeout.
    pub fn open_read_only(root: &Path) -> Result<Self> {
        let db = root.join("capture_index.sqlite");
        let conn = if db.is_file() {
            let conn = Connection::open_with_flags(
                &db,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            conn
        } else {
            let conn = Connection::open_in_memory()?;
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            conn.execute_batch(SCHEMA)?;
            conn
        };
        Ok(Self {
            conn: Mutex::new(conn),
            root: root.to_path_buf(),
            policy: Mutex::new(RetentionPolicy::default()),
        })
    }

    /// Recreates the SQLite index from the JSON sidecars (the index is always
    /// derived data — RFC-0003 §4.3).
    pub fn rebuild_index(root: &Path) -> Result<Self> {
        let sidecars = collect_sidecars(&root.join("captures"))?;
        let store = Self::open(root)?;
        let conn = store.conn.lock().unwrap();
        conn.execute("DELETE FROM captures", [])?;
        for path in sidecars {
            let text = fs::read_to_string(&path)?;
            let record: CaptureRecord = serde_json::from_str(&text)?;
            conn.execute(
                "INSERT INTO captures (capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
                params![
                    record.capture_id,
                    record.ts as i64,
                    record.day,
                    record.scope,
                    record.display_id,
                    record.app,
                    record.window_title,
                    record.path,
                    record.w_px,
                    record.h_px,
                    record.scale,
                    record.sha256,
                    record.retention,
                    record.auto as i64,
                    record.selection.map(|s| s.x),
                    record.selection.map(|s| s.y),
                    record.selection.map(|s| s.w),
                    record.selection.map(|s| s.h),
                    record.target_pid.map(|pid| pid as i64),
                    record.insertion.as_ref().and_then(|i| i.target_app.clone()),
                    record.insertion.as_ref().map(|i| i.method.clone()),
                    record.ocr_text.clone(),
                ],
            )?;
        }
        drop(conn);
        Ok(store)
    }

    /// Stores the image + sidecar; exact-sha256 duplicates return the existing
    /// record with `created = false` and an empty trim report (RFC-0003 §4.8).
    /// A new capture trims to the retention policy on the way in and reports
    /// what that trim removed beside the record — the insert is the only moment
    /// a trim can run, so it is the only caller that can say a trim happened.
    pub fn insert(&self, new: &NewCapture) -> Result<InsertOutcome> {
        self.insert_with_text(new, None)
    }

    /// Backfills recognized text for existing captures that lack it
    /// (RFC-0021 R3). The scan is idempotent and runs off the caller's thread:
    /// it snapshots rows with `ocr_text IS NULL`, extracts from each existing
    /// image without holding the index lock, and only writes the sidecar and
    /// column if the row still exists without text (so a capture deleted while
    /// extraction ran is never resurrected). Returns how many rows gained text.
    pub fn backfill_ocr_text(
        &self,
        extract: &dyn Fn(&[u8]) -> Option<String>,
    ) -> Result<usize> {
        let candidates: Vec<(String, String)> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT capture_id, path FROM captures WHERE ocr_text IS NULL ORDER BY ts ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let mut filled = 0usize;
        for (capture_id, rel_path) in candidates {
            let Ok(bytes) = fs::read(self.root.join(&rel_path)) else {
                continue;
            };
            let Some(text) = extract(&bytes) else {
                continue;
            };
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let conn = self.conn.lock().unwrap();
            let Some(mut record) = lookup_locked(&conn, &capture_id)? else {
                continue;
            };
            if record.ocr_text.is_some() {
                continue;
            }
            record.ocr_text = Some(text.to_string());
            let sidecar = self.root.join(&record.path).with_extension("json");
            fs::write(&sidecar, serde_json::to_string(&record)?)?;
            let changed = conn.execute(
                "UPDATE captures SET ocr_text = ?1 WHERE capture_id = ?2 AND ocr_text IS NULL",
                params![text, capture_id],
            )?;
            if changed > 0 {
                filled += 1;
            }
        }
        Ok(filled)
    }

    /// The one insert path that writes the recognized text column and sidecar
    /// field (RFC-0021); `insert` is the no-text wrapper used by fixtures.
    pub fn insert_with_text(
        &self,
        new: &NewCapture,
        ocr_text: Option<&str>,
    ) -> Result<InsertOutcome> {
        let sha = hash_hex(&new.image);
        let conn = self.conn.lock().unwrap();
        let existing: Option<CaptureRecord> = conn
            .query_row(
                "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
                 FROM captures WHERE sha256 = ?1",
                params![sha],
                row_to_record,
            )
            .optional()?;
        if let Some(record) = existing {
            return Ok(InsertOutcome {
                record,
                created: false,
                trimmed: Trimmed::default(),
            });
        }

        let capture_id = format!("cap_{}", Ulid::generate());
        let day = day_string(new.ts_ms);
        let rel_path = format!("captures/{}/{}/{}/{}.{}", &day[0..4], &day[5..7], &day[8..10], capture_id, new.ext);
        let record = CaptureRecord {
            capture_id: capture_id.clone(),
            ts: new.ts_ms,
            day: day.clone(),
            scope: new.scope.as_str().to_string(),
            display_id: new.display_id.clone(),
            app: new.app.clone(),
            window_title: new.window_title.clone(),
            path: rel_path.clone(),
            w_px: new.w_px,
            h_px: new.h_px,
            scale: new.scale,
            sha256: sha,
            retention: "default".to_string(),
            auto: new.auto,
            selection: new.selection,
            target_pid: new.target_pid,
            insertion: None,
            ocr_text: ocr_text.map(str::to_string),
        };

        let abs = self.root.join(&rel_path);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&abs, &new.image)?;
        let sidecar = abs.with_extension("json");
        fs::write(&sidecar, serde_json::to_string(&record)?)?;
        conn.execute(
            "INSERT INTO captures (capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            params![
                record.capture_id,
                record.ts as i64,
                record.day,
                record.scope,
                record.display_id,
                record.app,
                record.window_title,
                record.path,
                record.w_px,
                record.h_px,
                record.scale,
                record.sha256,
                record.retention,
                record.auto as i64,
                record.selection.map(|s| s.x),
                record.selection.map(|s| s.y),
                record.selection.map(|s| s.w),
                record.selection.map(|s| s.h),
                record.target_pid.map(|pid| pid as i64),
                record.insertion.as_ref().and_then(|i| i.target_app.clone()),
                record.insertion.as_ref().map(|i| i.method.clone()),
                record.ocr_text.clone(),
            ],
        )?;
        // The store changes size here and nowhere else, so this is the one
        // moment a trim cannot race a question about a capture: everything the
        // policy selects goes now, and the capture just written never does.
        let policy = self.policy();
        let trimmed = self.trim_locked(&conn, policy, record.ts, Some(&record.capture_id))?;
        Ok(InsertOutcome {
            record,
            created: true,
            trimmed,
        })
    }

    /// The policy this store trims to on every insert.
    pub fn policy(&self) -> RetentionPolicy {
        *self.policy.lock().unwrap()
    }

    /// Replaces the policy an insert trims to, so a settings change — a tighter
    /// cap, or a window that was not set before — applies to the next capture.
    pub fn set_policy(&self, policy: RetentionPolicy) {
        *self.policy.lock().unwrap() = policy;
    }

    pub fn lookup(&self, capture_id: &str) -> Result<Option<CaptureRecord>> {
        let conn = self.conn.lock().unwrap();
        lookup_locked(&conn, capture_id)
    }

    /// RFC-0003 §4.7's pin/unpin control: the one writer for the `retention`
    /// column `plan_trim` already reads. A pin is written to the sidecar as
    /// well as the index, because the sidecars are the source of truth and
    /// `rebuild_index` re-reads them — a pin that only reached the index would
    /// vanish at the next rebuild. An id the store does not hold answers
    /// `None` and writes nothing; it is not an error.
    pub fn set_pinned(&self, capture_id: &str, pinned: bool) -> Result<Option<CaptureRecord>> {
        let conn = self.conn.lock().unwrap();
        let Some(mut record) = lookup_locked(&conn, capture_id)? else {
            return Ok(None);
        };
        record.retention = if pinned { PINNED } else { DEFAULT_RETENTION }.to_string();
        // The file first: if the index write fails afterwards, a rebuild reads
        // the sidecar and lands on the same answer.
        let sidecar = self.root.join(&record.path).with_extension("json");
        fs::write(&sidecar, serde_json::to_string(&record)?)?;
        conn.execute(
            "UPDATE captures SET retention = ?1 WHERE capture_id = ?2",
            params![record.retention, record.capture_id],
        )?;
        Ok(Some(record))
    }

    /// Records where an answer from `capture_id` went (R8): the app the
    /// capture named and the path that carried the text. Written to the
    /// sidecar first, then the index, for the reason `set_pinned` gives — the
    /// sidecars are the source of truth and `rebuild_index` re-reads them, so a
    /// record that only reached the index would vanish at the next rebuild. The
    /// timestamp of the insertion is the capture's own: what the row says is
    /// *that* capture's answer, not when ⌘⏎ was pressed.
    ///
    /// An id the store does not hold answers `None` and writes nothing; the
    /// write itself already happened, so a cache that lost the capture is not
    /// an error the panel can act on.
    pub fn record_insertion(
        &self,
        capture_id: &str,
        method: &str,
    ) -> Result<Option<CaptureRecord>> {
        let conn = self.conn.lock().unwrap();
        let Some(mut record) = lookup_locked(&conn, capture_id)? else {
            return Ok(None);
        };
        record.insertion = Some(InsertionRecord {
            target_app: record.app.clone(),
            method: method.to_string(),
        });
        let sidecar = self.root.join(&record.path).with_extension("json");
        fs::write(&sidecar, serde_json::to_string(&record)?)?;
        conn.execute(
            "UPDATE captures SET inserted_app = ?1, inserted_method = ?2 WHERE capture_id = ?3",
            params![
                record.insertion.as_ref().and_then(|i| i.target_app.clone()),
                method,
                record.capture_id,
            ],
        )?;
        Ok(Some(record))
    }

    pub fn timeline(&self, filter: &TimelineFilter) -> Result<Vec<CaptureRecord>> {
        let day = filter.day.clone();
        let app = filter.app.clone();
        let scope = filter.scope.map(|s| s.as_str().to_string());
        let text = filter
            .text
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase);
        let limit = i64::try_from(filter.limit.max(1)).unwrap_or(50);
        let offset = i64::try_from(filter.offset).unwrap_or(0);

        let conn = self.conn.lock().unwrap();
        if let Some(needle) = text {
            // Whole-store substring search: apply day/app/scope in SQL, match
            // metadata + recognized text in Rust, then page the full matching
            // sequence so offset/limit walk past the loaded window.
            let mut stmt = conn.prepare(
                "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
                 FROM captures
                 WHERE (?1 IS NULL OR day = ?1)
                   AND (?2 IS NULL OR app = ?2)
                   AND (?3 IS NULL OR scope = ?3)
                 ORDER BY ts DESC, capture_id DESC",
            )?;
            let rows = stmt.query_map(params![day, app, scope], row_to_record)?;
            let mut matched = Vec::new();
            for row in rows {
                let record = row?;
                if record_matches_text(&record, &needle) {
                    matched.push(record);
                }
            }
            let start = usize::try_from(filter.offset).unwrap_or(usize::MAX);
            let take = usize::try_from(filter.limit.max(1)).unwrap_or(usize::MAX);
            return Ok(matched.into_iter().skip(start).take(take).collect());
        }
        let mut stmt = conn.prepare(
            "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
             FROM captures
             WHERE (?1 IS NULL OR day = ?1)
               AND (?2 IS NULL OR app = ?2)
               AND (?3 IS NULL OR scope = ?3)
             ORDER BY ts DESC, capture_id DESC
             LIMIT ?4 OFFSET ?5",
        )?;
        let rows = stmt.query_map(params![day, app, scope, limit, offset], row_to_record)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    /// Metadata search for the read-only MCP surface (RFC-0020 §5): a
    /// case-insensitive substring over `capture_id`, `app` and `window_title`,
    /// plus exact `day` and `app`, all supplied filters ANDed, newest first.
    /// No filter returns the newest captures; `limit` is clamped to 1..=50.
    pub fn search_metadata(
        &self,
        query: Option<&str>,
        day: Option<&str>,
        app: Option<&str>,
        limit: u64,
    ) -> Result<Vec<CaptureRecord>> {
        let query = query.filter(|q| !q.is_empty()).map(str::to_lowercase);
        let day = day.map(str::to_string);
        let app = app.map(str::to_string);
        let limit = i64::try_from(limit.clamp(1, 50)).unwrap_or(50);
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
             FROM captures
             WHERE (?1 IS NULL OR day = ?1)
               AND (?2 IS NULL OR app = ?2)
               AND (?3 IS NULL OR instr(lower(coalesce(capture_id, '')), ?3) > 0
                    OR instr(lower(coalesce(app, '')), ?3) > 0
                    OR instr(lower(coalesce(window_title, '')), ?3) > 0)
             ORDER BY ts DESC, capture_id DESC
             LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![day, app, query, limit], row_to_record)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn delete_all(&self) -> Result<DeletedCaptures> {
        self.delete_where(None)
    }

    pub fn delete_day(&self, day: &str) -> Result<DeletedCaptures> {
        self.delete_where(Some(day))
    }

    /// Forgets one capture by id — image, sidecar, index row and cached
    /// thumbnails — and leaves every other capture exactly where it is,
    /// pinned or not.
    ///
    /// The capture viewer deletes the frame it is showing, which is one row and
    /// not a day: keying it on `delete_day` would take every capture of that
    /// calendar day. An id the store does not hold removes nothing and returns
    /// an empty result, so a second click cannot report a capture that was not
    /// there.
    pub fn delete_one(&self, capture_id: &str) -> Result<DeletedCaptures> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT capture_id, path FROM captures WHERE capture_id = ?1",
                params![capture_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some(row) = row else {
            return Ok(DeletedCaptures::default());
        };
        self.remove_files(std::slice::from_ref(&row));
        // The mutex is held across the select and the delete, so the id the
        // caller saw is the row that goes, and a re-capture cannot land under
        // the same id in between.
        let removed = conn.execute(
            "DELETE FROM captures WHERE capture_id = ?1",
            params![capture_id],
        )?;
        Ok(self.finish_delete(vec![row], removed))
    }

    /// Forgets every capture whose `ts` falls inside `day`'s half-open range —
    /// image, sidecar, index row and cached thumbnails — and leaves every
    /// capture outside the range exactly where it is, pinned or not.
    ///
    /// The `day` column cannot answer this: it is the *UTC* day, so in Jakarta
    /// every capture taken before 07:00 local sits under the day before the one
    /// the timeline shows, and a delete keyed on it takes the wrong rows and
    /// spares the sensitive ones. `ts` is the instant the capture happened, and
    /// `LocalDay` turns a local day into the range of instants that day holds.
    pub fn delete_local_day(&self, day: &LocalDay) -> Result<DeletedCaptures> {
        let conn = self.conn.lock().unwrap();
        let rows: Vec<(String, String)> = {
            let mut stmt =
                conn.prepare("SELECT capture_id, path FROM captures WHERE ts >= ?1 AND ts < ?2")?;
            let rows = stmt.query_map(params![day.start_ms, day.end_ms], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        self.remove_files(&rows);
        // The mutex is held across the select and the delete, so no insert can
        // land between them: the reported ids are exactly the removed rows, and
        // a capture taken while this ran is not silently swept up.
        let removed = conn.execute(
            "DELETE FROM captures WHERE ts >= ?1 AND ts < ?2",
            params![day.start_ms, day.end_ms],
        )?;
        Ok(self.finish_delete(rows, removed))
    }

    /// How many captures this store holds whose `ts` falls inside `day`'s
    /// half-open range — the same selection `delete_local_day` removes, so a
    /// line that says "Forget Today's 7 Captures" named the rows a click takes
    /// and not a second, drifting count.
    pub fn count_local_day(&self, day: &LocalDay) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM captures WHERE ts >= ?1 AND ts < ?2",
            params![day.start_ms, day.end_ms],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Removes the rendered thumbnails of captures that no longer exist.
    ///
    /// A thumbnail is cached by `(capture_id, max_px)` and served without a
    /// store lookup (`timeline::thumbnail_data_url`), so a deleted capture has
    /// to take its rendered copies with it or "Local store cleared" would leave
    /// pixels behind.
    fn remove_thumbnails(&self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let wanted: std::collections::HashSet<&str> =
            ids.iter().map(String::as_str).collect();
        let dir = self.root.join("thumbnails");
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(stem) = name.strip_suffix(".png") else { continue };
            let Some((id, px)) = stem.rsplit_once('-') else { continue };
            if px.chars().all(|c| c.is_ascii_digit()) && wanted.contains(id) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn delete_where(&self, day: Option<&str>) -> Result<DeletedCaptures> {
        let conn = self.conn.lock().unwrap();
        let rows: Vec<(String, String)> = match day {
            Some(day) => {
                let mut stmt =
                    conn.prepare("SELECT capture_id, path FROM captures WHERE day = ?1")?;
                let rows = stmt.query_map(params![day], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            None => {
                let mut stmt = conn.prepare("SELECT capture_id, path FROM captures")?;
                let rows = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
        };
        self.remove_files(&rows);
        // The mutex is held across the select and the delete, so no insert can
        // land between them: the reported ids are exactly the removed rows.
        let removed = match day {
            Some(day) => conn.execute("DELETE FROM captures WHERE day = ?1", params![day])?,
            None => conn.execute("DELETE FROM captures", [])?,
        };
        Ok(self.finish_delete(rows, removed))
    }

    /// Removes the image and the JSON sidecar of every row in `rows` before the
    /// index rows go: a sidecar that outlived its row would come back at the
    /// next `rebuild_index`, which reads the sidecars as the source of truth.
    fn remove_files(&self, rows: &[(String, String)]) {
        for (_, rel) in rows {
            let _ = fs::remove_file(self.root.join(rel).with_extension("json"));
            let _ = fs::remove_file(self.root.join(rel));
        }
    }

    /// Wraps the ids of a removal and drops their cached thumbnails, so a
    /// deleted capture leaves nothing a `(capture_id, max_px)` lookup could
    /// still serve.
    fn finish_delete(&self, rows: Vec<(String, String)>, removed: usize) -> DeletedCaptures {
        let capture_ids: Vec<String> = rows.into_iter().map(|(capture_id, _)| capture_id).collect();
        self.remove_thumbnails(&capture_ids);
        DeletedCaptures {
            capture_ids,
            removed,
        }
    }

    /// Forgets every capture `policy` selects: each planned capture loses its
    /// image, its JSON sidecar and its index row, every capture the plan does
    /// not name keeps all three, and the removed ids come back oldest first so
    /// a caller can report what a trim took.
    ///
    /// `now_ms` is the clock the caller read, so the window pass and a test
    /// agree on what "old" means; the quota pass needs no clock at all.
    pub fn trim(&self, policy: RetentionPolicy, now_ms: u64) -> Result<Vec<String>> {
        Ok(self.trim_report(policy, now_ms)?.capture_ids)
    }

    /// The full report [`trim`] throws away: the removed ids and the bytes
    /// they held, so a policy change saved in Settings can raise the same
    /// tray notice an insert's trim does.
    ///
    /// `trim_report` counts only the bytes of the capture rows it deletes,
    /// pairing each bytes increment with the id pushed in the same iteration,
    /// so an empty `capture_ids` always means zero bytes freed and no notice is due.
    pub fn trim_report(&self, policy: RetentionPolicy, now_ms: u64) -> Result<Trimmed> {
        let conn = self.conn.lock().unwrap();
        self.trim_locked(&conn, policy, now_ms, None)
    }

    /// `keep` is the capture that must survive the plan — the one `insert` just
    /// wrote, which cannot pay for a cap it is already counted in.
    fn trim_locked(
        &self,
        conn: &Connection,
        policy: RetentionPolicy,
        now_ms: u64,
        keep: Option<&str>,
    ) -> Result<Trimmed> {
        // Oldest first, so the plan `plan_trim` returns is already in the order
        // a caller wants to report: the captures that outlived their reason go
        // first.
        let mut stmt = conn.prepare(
            "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
             FROM captures ORDER BY ts ASC",
        )?;
        let rows = stmt.query_map([], row_to_record)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        drop(stmt);
        // The size the store already reports for these captures: an image that
        // is missing from disk held no bytes, exactly as `stats_from` counts it.
        let sizes: Vec<u64> = records
            .iter()
            .map(|record| {
                fs::metadata(self.root.join(&record.path))
                    .map(|meta| meta.len())
                    .unwrap_or(0)
            })
            .collect();
        let plan: Vec<String> = plan_trim(&records, &sizes, policy, now_ms)
            .into_iter()
            .filter(|id| keep != Some(id.as_str()))
            .collect();

        let mut removed = Trimmed::default();

        for id in &plan {
            // The plan is built from `records`, so the size that paid for this
            // deletion is already in hand: the report costs no extra read, and
            // it is taken before the file goes.
            if let Some(index) = records.iter().position(|record| &record.capture_id == id) {
                let abs = self.root.join(&records[index].path);
                removed.bytes += sizes[index];
                let _ = fs::remove_file(abs.with_extension("json"));
                let _ = fs::remove_file(&abs);
            }
            conn.execute("DELETE FROM captures WHERE capture_id = ?1", params![id])?;
            removed.capture_ids.push(id.clone());
        }
        self.remove_thumbnails(&plan);
        Ok(removed)
    }
}

/// Applies a settings change to the store at `root`: when the policy actually
/// changed, trims the store now and returns what it took; an unchanged policy
/// touches nothing. A tighter cap or a shorter window therefore frees the disk
/// when the person saves it, not only at the next capture.
pub fn trim_on_policy_change(
    root: &Path,
    previous: RetentionPolicy,
    next: RetentionPolicy,
    now_ms: u64,
) -> std::result::Result<Option<Trimmed>, String> {
    if previous == next {
        return Ok(None);
    }
    let store = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let report = store
        .trim_report(next, now_ms)
        .map_err(|e| e.to_string())?;
    Ok(if report.capture_ids.is_empty() {
        None
    } else {
        Some(report)
    })
}

/// RFC-0003 §4.7 / RFC-0009 §5: what the store is allowed to keep, in the
/// units the store works in. Built from the two settings keys `Settings`
/// already carries — `retention_days` and `quota_gb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// `retention_days`: forget a capture once it is older than this many days.
    /// `None` keeps everything, which is RFC-0003's manual-delete default and
    /// the reason the oldest capture in the store is still there.
    pub window_days: Option<u32>,
    /// `quota_gb` as bytes: the soft cap on how much the store holds.
    pub quota_bytes: u64,
}

impl Default for RetentionPolicy {
    /// The RFC's defaults for a store nobody has configured: keep everything,
    /// under the 5 GiB soft cap — the policy a capture flow holds before it has
    /// read a `settings.json`.
    fn default() -> Self {
        Self {
            window_days: None,
            quota_bytes: crate::settings::DEFAULT_QUOTA_BYTES,
        }
    }
}

const DAY_MS: u64 = 86_400_000;
const DEFAULT_RETENTION: &str = "default";
/// `retention`'s other value: the trim never selects a capture carrying it, as
/// long as its bytes still count against the quota.
const PINNED: &str = "pinned";

/// The one SELECT every reader of a single capture goes through, so `lookup`
/// and `set_pinned` can share it while one of them already holds the mutex.
fn lookup_locked(conn: &Connection, capture_id: &str) -> Result<Option<CaptureRecord>> {
    let record = conn
        .query_row(
            "SELECT capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto, sel_x, sel_y, sel_w, sel_h, target_pid, inserted_app, inserted_method, ocr_text
             FROM captures WHERE capture_id = ?1",
            params![capture_id],
            row_to_record,
        )
        .optional()?;
    Ok(record)
}

/// The captures a policy says the store must forget, oldest first.
///
/// Pure: `records` is the timeline, `sizes` is each record's image size in the
/// same order, and `now_ms` is the clock the caller read, so the same store
/// always produces the same plan and a test can hand in a fixed clock and fixed
/// sizes.
///
/// Two passes, both oldest first and neither able to name a capture the other
/// already took: the retention window, then the quota. In the quota pass the
/// oldest unpinned captures go until what is left fits under `quota_bytes`, and
/// no further. A capture whose `retention` is `pinned` is never selected, but
/// its bytes still count: pinning is a promise not to delete it, not a promise
/// the store has room for it.
pub fn plan_trim(
    records: &[CaptureRecord],
    sizes: &[u64],
    policy: RetentionPolicy,
    now_ms: u64,
) -> Vec<String> {
    debug_assert_eq!(
        records.len(),
        sizes.len(),
        "sizes must carry one entry per record"
    );
    let size_of = |index: usize| sizes.get(index).copied().unwrap_or(0);
    let mut selected = vec![false; records.len()];
    let mut plan: Vec<usize> = Vec::new();

    if let Some(days) = policy.window_days {
        // A capture exactly at the edge is still inside the window: it goes
        // only once it is older than `window_days`, not on the day it reaches
        // them.
        let cutoff = now_ms.saturating_sub(u64::from(days).saturating_mul(DAY_MS));
        let mut expired: Vec<usize> = (0..records.len())
            .filter(|&index| records[index].retention != PINNED && records[index].ts < cutoff)
            .collect();
        expired.sort_by_key(|&index| records[index].ts);
        for index in expired {
            selected[index] = true;
            plan.push(index);
        }
    }

    // What the store holds once the window pass is done. Pinned captures are
    // part of it and cannot leave, so they are never subtracted.
    let mut held: u64 = (0..records.len())
        .filter(|&index| !selected[index])
        .map(size_of)
        .sum();
    if held > policy.quota_bytes {
        let mut oldest: Vec<usize> = (0..records.len())
            .filter(|&index| !selected[index] && records[index].retention != PINNED)
            .collect();
        oldest.sort_by_key(|&index| records[index].ts);
        for index in oldest {
            if held <= policy.quota_bytes {
                // Fits: not one capture further, however cheap the next is.
                break;
            }
            selected[index] = true;
            plan.push(index);
            held = held.saturating_sub(size_of(index));
        }
    }

    plan.into_iter()
        .map(|index| records[index].capture_id.clone())
        .collect()
}

fn record_matches_text(record: &CaptureRecord, needle_lower: &str) -> bool {
    [
        Some(record.capture_id.as_str()),
        record.app.as_deref(),
        record.window_title.as_deref(),
        record.ocr_text.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|value| value.to_lowercase().contains(needle_lower))
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<CaptureRecord> {
    let sel = match (
        row.get::<_, Option<i64>>(14)?,
        row.get::<_, Option<i64>>(15)?,
        row.get::<_, Option<i64>>(16)?,
        row.get::<_, Option<i64>>(17)?,
    ) {
        (Some(x), Some(y), Some(w), Some(h)) => Some(Selection { x, y, w, h }),
        _ => None,
    };
    // A method without an app name is still an insertion (a capture that never
    // learned one); a row with no method has nothing recorded yet.
    let insertion = row.get::<_, Option<String>>(20)?.map(|method| InsertionRecord {
        target_app: row.get::<_, Option<String>>(19).ok().flatten(),
        method,
    });
    Ok(CaptureRecord {
        target_pid: row
            .get::<_, Option<i64>>(18)?
            .map(|pid| pid.clamp(0, u32::MAX as i64) as u32),
        insertion,
        capture_id: row.get(0)?,
        ts: row.get::<_, i64>(1)? as u64,
        day: row.get(2)?,
        scope: row.get(3)?,
        display_id: row.get(4)?,
        app: row.get(5)?,
        window_title: row.get(6)?,
        path: row.get(7)?,
        w_px: row.get(8)?,
        h_px: row.get(9)?,
        scale: row.get(10)?,
        sha256: row.get(11)?,
        retention: row.get(12)?,
        auto: row.get::<_, i64>(13)? != 0,
        selection: sel,
        ocr_text: row.get::<_, Option<String>>(21)?,
    })
}

/// Adds the selection columns stores written before region thumbnails predate.
/// SQLite has no `ADD COLUMN IF NOT EXISTS`, so presence is checked through the
/// table info, exactly as `memory::migrate_index` does.
fn migrate_index(conn: &Connection) {
    let has = |col: &str| {
        conn.prepare("PRAGMA table_info(captures)")
            .and_then(|mut stmt| {
                let names = stmt
                    .query_map([], |row| row.get::<_, String>(1))
                    .map(|rows| rows.filter_map(|r| r.ok()).collect::<Vec<_>>())?;
                Ok::<_, rusqlite::Error>(names.iter().any(|n| n == col))
            })
            .unwrap_or(false)
    };
    for (col, ty) in [
        ("sel_x", "INTEGER"),
        ("sel_y", "INTEGER"),
        ("sel_w", "INTEGER"),
        ("sel_h", "INTEGER"),
        ("target_pid", "INTEGER"),
        ("inserted_app", "INTEGER"),
        ("inserted_method", "INTEGER"),
        ("ocr_text", "TEXT"),
    ] {
        if !has(col) {
            let _ = conn.execute(
                &format!("ALTER TABLE captures ADD COLUMN {col} {ty}"),
                [],
            );
        }
    }
}

fn collect_sidecars(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let stack = vec![dir.to_path_buf()];
    let mut queue = stack;
    while let Some(dir) = queue.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
                found.push(path);
            }
        }
    }
    Ok(found)
}

fn hash_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// UTC "YYYY-MM-DD" from epoch milliseconds, via the civil-from-days
/// algorithm (Howard Hinnant, chrono-free).
fn day_string(ts_ms: u64) -> String {
    day_string_from_days((ts_ms / 86_400_000) as i64)
}

/// The local calendar day one instant falls in, with the half-open millisecond
/// range `[start_ms, end_ms)` that day covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDay {
    pub day: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// Maps `ts_ms` to the local day it falls in, given the machine's offset from
/// UTC in seconds east of it (`+25_200` in Jakarta, `-18_000` in New York).
///
/// The offset is an argument rather than a clock read, so the answer depends on
/// the numbers alone: a test and a caller cannot disagree about what "today"
/// means. Selecting a day from this range is what keeps the delete on the day
/// the person sees — the `day` column is the UTC day, which is a different day
/// for every capture taken before the offset passes midnight.
///
/// Negative instants are representable (`0` in Jakarta starts at -07:00Z, so its
/// range starts before the epoch), which is why the range is signed.
pub fn local_day(ts_ms: u64, offset_secs: i64) -> LocalDay {
    let offset_ms = offset_secs.saturating_mul(1_000);
    let local_ms = (ts_ms as i64).saturating_add(offset_ms);
    let day_index = local_ms.div_euclid(86_400_000);
    let start_ms = day_index
        .saturating_mul(86_400_000)
        .saturating_sub(offset_ms);
    LocalDay {
        day: day_string_from_days(day_index),
        start_ms,
        end_ms: start_ms.saturating_add(86_400_000),
    }
}

/// How many captures the store at `root` holds inside `day` — today's count
/// for a surface that has no store handle of its own, opened the way every
/// other control opens it.
pub fn count_local_day(root: &Path, day: &LocalDay) -> std::result::Result<usize, String> {
    let store = CaptureStore::open(root).map_err(|e| e.to_string())?;
    store.count_local_day(day).map_err(|e| e.to_string())
}

/// How many captures today holds in the store at `root`, where today is the
/// local day the machine's own clock and offset fall in — the number a tray
/// line prints before its click removes it.
pub fn today_count(root: &Path) -> std::result::Result<usize, String> {
    let day = local_day(now_ms(), local_utc_offset_secs());
    count_local_day(root, &day)
}

/// Epoch milliseconds now, the instant "today" is named from. A clock before
/// 1970 answers `0` rather than panicking: the day it names is still a day.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The machine's offset from UTC in seconds east of it (`+25_200` in Jakarta),
/// read through `localtime_r` on the same clock `local_day` is given.
///
/// `libc` is already a macOS dependency (RFC-0002's shell is macOS-first), so
/// this answers the offset with one call and no calendar crate: `local_day`
/// stays pure arithmetic, and the only untestable part — the system clock — is
/// one line wide.
#[cfg(target_os = "macos")]
pub fn local_utc_offset_secs() -> i64 {
    // SAFETY: `localtime_r` writes into the `tm` this frame owns and returns it,
    // or a null pointer on failure, which leaves the zeroed `tm` untouched.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

/// Other targets read UTC as local. The shell ships for macOS (RFC-0002 §4.1),
/// and a fabricated offset would be a second lie on top of the missing clock.
#[cfg(not(target_os = "macos"))]
pub fn local_utc_offset_secs() -> i64 {
    0
}

/// The civil date of an epoch-day count, by the shift-the-era algorithm
/// `day_string` has always used: no calendar crate, and the same answer.
fn day_string_from_days(days: i64) -> String {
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

use crate::RequestRouter;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS captures (
    capture_id TEXT PRIMARY KEY,
    ts INTEGER NOT NULL,
    day TEXT NOT NULL,
    scope TEXT NOT NULL,
    display_id TEXT NOT NULL,
    app TEXT,
    window_title TEXT,
    path TEXT NOT NULL,
    w_px INTEGER NOT NULL,
    h_px INTEGER NOT NULL,
    scale REAL NOT NULL,
    sha256 TEXT NOT NULL UNIQUE,
    retention TEXT NOT NULL DEFAULT 'default',
    auto INTEGER NOT NULL DEFAULT 0,
    target_pid INTEGER,
    inserted_app TEXT,
    inserted_method TEXT,
    sel_x INTEGER,
    sel_y INTEGER,
    sel_w INTEGER,
    sel_h INTEGER,
    ocr_text TEXT
);
CREATE INDEX IF NOT EXISTS idx_captures_ts ON captures (ts);
CREATE INDEX IF NOT EXISTS idx_captures_ts_id ON captures (ts DESC, capture_id DESC);
CREATE INDEX IF NOT EXISTS idx_captures_day ON captures (day);
CREATE INDEX IF NOT EXISTS idx_captures_app ON captures (app);
";

pub struct CaptureRouter {
    store: CaptureStore,
}

impl CaptureRouter {
    pub fn new(store: CaptureStore) -> Self {
        Self { store }
    }

    fn scope_from_wire(raw: &str) -> Option<Scope> {
        match raw {
            "region" => Some(Scope::Region),
            "window" => Some(Scope::Window),
            "fullscreen" => Some(Scope::Fullscreen),
            _ => None,
        }
    }

    fn lookup(&self, params: &serde_json::Value) -> std::result::Result<serde_json::Value, String> {
        let id = params
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "capture.lookup requires string id".to_string())?;
        match self.store.lookup(id).map_err(|e| e.to_string())? {
            Some(record) => {
                let mut value = serde_json::to_value(&record).map_err(|e| e.to_string())?;
                let abs_path = self.store.root.join(&record.path);
                value["abs_path"] = serde_json::json!(abs_path.display().to_string());
                Ok(value)
            }
            None => Err(format!("capture {id} not found")),
        }
    }

    fn timeline(&self, params: &serde_json::Value) -> std::result::Result<serde_json::Value, String> {
        let filter = TimelineFilter {
            day: params
                .get("day")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            app: params
                .get("app")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            scope: params
                .get("scope")
                .and_then(|v| v.as_str())
                .and_then(Self::scope_from_wire),
            text: params
                .get("text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            limit: params.get("limit").and_then(|v| v.as_u64()).unwrap_or(50),
            offset: params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0),
        };
        let records = self.store.timeline(&filter).map_err(|e| e.to_string())?;
        serde_json::to_value(records).map_err(|e| e.to_string())
    }
}

impl RequestRouter for CaptureRouter {
    fn handles(&self, method: &str) -> bool {
        matches!(method, "capture.lookup" | "timeline.query")
    }

    fn route(
        &self,
        method: &str,
        params: &serde_json::Value,
    ) -> std::result::Result<serde_json::Value, String> {
        match method {
            "capture.lookup" => self.lookup(params),
            "timeline.query" => self.timeline(params),
            other => Err(format!("unknown method: {other}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureStats {
    pub count: u64,
    pub bytes: u64,
    pub oldest_ms: Option<u64>,
}

/// Summarizes timeline rows + on-disk image sizes without touching the index.
/// `root` is the store root that `record.path` is relative to.
pub fn stats_from(records: &[CaptureRecord], root: &Path) -> CaptureStats {
    let mut bytes = 0u64;
    let mut oldest_ms: Option<u64> = None;
    for record in records {
        if let Ok(meta) = fs::metadata(root.join(&record.path)) {
            bytes = bytes.saturating_add(meta.len());
        }
        oldest_ms = Some(match oldest_ms {
            Some(current) => current.min(record.ts),
            None => record.ts,
        });
    }
    CaptureStats {
        count: records.len() as u64,
        bytes,
        oldest_ms,
    }
}

/// Summarizes the whole store off the main thread.
///
/// This reads every record and stats every capture file, so it grows with the
/// store: a synchronous command ran it on the window's IPC thread and a large
/// timeline opened with a visible stall before the first paint.
#[tauri::command]
pub async fn capture_store_stats(
    app: tauri::AppHandle,
) -> std::result::Result<CaptureStats, String> {
    tauri::async_runtime::spawn_blocking(move || capture_store_stats_blocking(&app))
        .await
        .map_err(|e| format!("stats task failed: {e}"))?
}

fn capture_store_stats_blocking(
    app: &tauri::AppHandle,
) -> std::result::Result<CaptureStats, String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))?;
    let store = CaptureStore::open(&data_dir).map_err(|e| e.to_string())?;
    let filter = TimelineFilter {
        limit: i64::MAX as u64,
        ..Default::default()
    };
    let records = store.timeline(&filter).map_err(|e| e.to_string())?;
    Ok(stats_from(&records, &data_dir))
}

/// RFC-0003:134's pin/unpin entry point: the UI sends a capture id and a
/// boolean, and the store root is the one every other capture command opens.
/// An id the store does not hold is an error here rather than `None`, because
/// the two windows can only report what they are told: a command that answered
/// success for a missing capture would print "Pinned" over a capture the trim
/// will never see.
#[tauri::command]
pub fn capture_set_pinned(
    app: tauri::AppHandle,
    capture_id: String,
    pinned: bool,
) -> std::result::Result<CaptureRecord, String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))?;
    set_pinned_at(&data_dir, &capture_id, pinned)
}

/// The testable half of `capture_set_pinned`, the same split
/// `clear_local_store` / `capture_delete_all` uses: no `AppHandle`, just a root.
pub fn set_pinned_at(
    root: &Path,
    capture_id: &str,
    pinned: bool,
) -> std::result::Result<CaptureRecord, String> {
    let store = CaptureStore::open(root).map_err(|e| e.to_string())?;
    match store.set_pinned(capture_id, pinned).map_err(|e| e.to_string())? {
        Some(record) => Ok(record),
        None => Err(format!("capture not found: {capture_id}")),
    }
}

#[tauri::command]
pub fn capture_delete_all(app: tauri::AppHandle) -> std::result::Result<ClearedStore, String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))?;
    delete_all_and_refresh(&data_dir, || crate::tray::refresh_forget_line(&app))
}

/// Clears the store at `root` and then re-reads the tray's forget line, the
/// shared tail of the Settings and timeline "Delete all" commands. A failed
/// clear does not refresh: the day it names has not changed.
fn delete_all_and_refresh(
    root: &Path,
    refresh: impl FnOnce(),
) -> std::result::Result<ClearedStore, String> {
    let cleared = clear_local_store(root)?;
    refresh();
    Ok(cleared)
}

/// Deletes the one capture the viewer is showing. The guard is the viewer's
/// type-DELETE confirmation; this command is the single-row half of the delete
/// `capture_delete_all` performs, so both surfaces sweep memory refs the same
/// way.
#[tauri::command]
pub fn capture_delete(
    app: tauri::AppHandle,
    capture_id: String,
) -> std::result::Result<(), String> {
    use tauri::Manager;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))?;
    delete_one_and_refresh(&data_dir, &capture_id, || {
        crate::tray::refresh_forget_line(&app)
    })
    .map(|_| ())
}

/// Forgets one capture at `root` and then re-reads the tray's forget line —
/// the viewer's half of the rule `delete_all_and_refresh` carries for "Delete
/// all", so a deleted row cannot stay counted on the destructive tray control.
fn delete_one_and_refresh(
    root: &Path,
    capture_id: &str,
    refresh: impl FnOnce(),
) -> std::result::Result<DeletedCaptures, String> {
    let deleted = forget_capture(root, capture_id)?;
    refresh();
    Ok(deleted)
}

/// What clearing the local store did: the captures that went, plus how many
/// memory entries had a ref swept to `[deleted-capture]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct ClearedStore {
    pub captures: DeletedCaptures,
    pub marked_memory: usize,
}

/// Deletes every capture and marks the memory refs that named them in one
/// pass, so "Local store cleared" is true when the timeline or the settings
/// window prints it. RFC-0003 §4.7 / RFC-0009 §4.5: the delete hard-deletes
/// image, index row and the memory citations; the note stays, its pointer
/// becomes `[deleted-capture]`. Both windows call `capture_delete_all`, so
/// there is one place that can get this wrong.
pub fn clear_local_store(root: &Path) -> std::result::Result<ClearedStore, String> {
    let captures = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let deleted = captures.delete_all().map_err(|e| e.to_string())?;
    // Open the memory store after the delete, and only to sweep: the ids come
    // from the delete itself, never rebuilt from a file path.
    let memory = crate::memory::MemoryStore::open(root)?;
    let marked_memory = memory.mark_deleted_captures(&deleted.capture_ids)?;
    Ok(ClearedStore {
        captures: deleted,
        marked_memory,
    })
}

/// Forgets one capture and marks the memory refs that named it, the same pair
/// `forget_local_day` does for a day: the viewer's delete has to leave the
/// citations honest too, or a note would keep pointing at pixels that are gone.
///
/// An id the store does not hold is an error rather than a silent success: the
/// viewer must be able to say nothing was removed instead of claiming a delete
/// that never happened.
pub fn forget_capture(
    root: &Path,
    capture_id: &str,
) -> std::result::Result<DeletedCaptures, String> {
    let captures = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let deleted = captures
        .delete_one(capture_id)
        .map_err(|e| e.to_string())?;
    if deleted.capture_ids.is_empty() {
        return Err(format!("capture not found: {capture_id}"));
    }
    let memory = crate::memory::MemoryStore::open(root)?;
    memory.mark_deleted_captures(&deleted.capture_ids)?;
    Ok(deleted)
}

/// What forgetting one local day did: the captures that went, plus how many
/// memory entries had a ref swept to `[deleted-capture]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ForgottenDay {
    pub captures: DeletedCaptures,
    pub marked_memory: usize,
}

/// Forgets one local day and marks the memory refs that named its captures in
/// one pass — the pair `clear_local_store` does for the whole store, so
/// "Forgot 7 captures · 2 notes marked" is true when a surface prints it.
///
/// The day is the local one the person sees, not the UTC `day` column:
/// `delete_local_day` selects by `ts` for that reason. The memory store is
/// opened *after* the delete and only to sweep, and the ids come from the delete
/// itself, never rebuilt from a file path — a note that named a capture outside
/// the day is not touched.
pub fn forget_local_day(
    root: &Path,
    day: &LocalDay,
) -> std::result::Result<ForgottenDay, String> {
    let captures = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let deleted = captures
        .delete_local_day(day)
        .map_err(|e| e.to_string())?;
    let memory = crate::memory::MemoryStore::open(root)?;
    let marked_memory = memory.mark_deleted_captures(&deleted.capture_ids)?;
    Ok(ForgottenDay {
        captures: deleted,
        marked_memory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_selection_survives_the_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let new = NewCapture {
            scope: Scope::Region,
            ts_ms: 1_758_211_353_000,
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            w_px: 40,
            h_px: 30,
            scale: 2.0,
            image: b"not really a png".to_vec(),
            ext: "png".to_string(),
            auto: false,
            selection: Some(Selection { x: 5, y: 5, w: 10, h: 8 }),
            target_pid: None,
        };
        let InsertOutcome {
            record, created, ..
        } = store.insert(&new).expect("insert");
        assert!(created);

        let found = store
            .lookup(&record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(found.selection, Some(Selection { x: 5, y: 5, w: 10, h: 8 }));

        // The index is derived data: the sidecar has to carry the rect too, or
        // a rebuild would turn every region thumbnail back into a full frame.
        let rebuilt = CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        let again = rebuilt
            .lookup(&record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(again.selection, Some(Selection { x: 5, y: 5, w: 10, h: 8 }));
    }

    #[test]
    fn delete_one_forgets_only_the_named_capture() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let make = |image: &[u8], ts_ms: u64| NewCapture {
            scope: Scope::Region,
            ts_ms,
            display_id: "1".to_string(),
            app: Some("Preview".to_string()),
            window_title: None,
            w_px: 40,
            h_px: 30,
            scale: 2.0,
            image: image.to_vec(),
            ext: "png".to_string(),
            auto: false,
            selection: Some(Selection { x: 5, y: 5, w: 10, h: 8 }),
            target_pid: None,
        };
        let first = store
            .insert(&make(b"first frame", 1_758_211_353_000))
            .expect("insert")
            .record;
        let second = store
            .insert(&make(b"second frame", 1_758_211_354_000))
            .expect("insert")
            .record;

        // The viewer deletes the frame it is showing: one row, one file, one
        // sidecar — never the day the two captures share.
        let deleted = store.delete_one(&first.capture_id).expect("delete");
        assert_eq!(deleted.capture_ids, vec![first.capture_id.clone()]);
        assert_eq!(deleted.removed, 1);
        assert!(store.lookup(&first.capture_id).expect("lookup").is_none());
        assert!(!dir.path().join(&first.path).exists());
        assert!(!dir.path().join(&first.path).with_extension("json").exists());

        assert!(store.lookup(&second.capture_id).expect("lookup").is_some());
        assert!(dir.path().join(&second.path).exists());

        // An id the store does not hold removes nothing, so a second click
        // cannot report a capture that was never there.
        let again = store.delete_one("cap_missing").expect("delete");
        assert!(again.capture_ids.is_empty());
        assert_eq!(again.removed, 0);
    }

    #[test]
    fn target_pid_survives_the_capture_record() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let InsertOutcome {
            record, created, ..
        } = store
            .insert(&NewCapture {
                scope: Scope::Window,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: Some("Terminal".to_string()),
                window_title: Some("zsh".to_string()),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"the answer goes back here".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: Some(4321),
            })
            .expect("insert");
        assert!(created);
        assert_eq!(
            record.target_pid,
            Some(4321),
            "the insert hands back the pid it stored with the record"
        );

        // A lookup reads the index, so the pid has to be a column and not just
        // a field the writer remembered.
        let found = store
            .lookup(&record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(
            found.target_pid,
            Some(4321),
            "a lookup resolves the pid an ask will address"
        );

        // The index is derived data: the sidecar has to carry the pid too, or a
        // rebuild would leave every capture unaddressable.
        let rebuilt = CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        let again = rebuilt
            .lookup(&record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(again.target_pid, Some(4321));

        // A path that never learned a pid (region, fullscreen, the system
        // picker) stores `None` instead of a guess.
        let InsertOutcome { record, .. } = store
            .insert(&NewCapture {
                scope: Scope::Region,
                ts_ms: 1_758_211_354_000,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"no window behind this one".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: Some(Selection { x: 1, y: 1, w: 4, h: 4 }),
                target_pid: None,
            })
            .expect("insert");
        assert_eq!(
            record.target_pid, None,
            "a capture with no window behind it names no target"
        );
    }

    #[test]
    fn paging_over_one_timestamp_is_stable_and_never_skips_a_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let mut ids = Vec::new();
        for i in 0..5 {
            let InsertOutcome { record, .. } = store
                .insert(&NewCapture {
                    scope: Scope::Region,
                    ts_ms: 1_758_211_353_000,
                    display_id: "1".to_string(),
                    app: None,
                    window_title: None,
                    w_px: 4,
                    h_px: 3,
                    scale: 1.0,
                    image: format!("tie-{i}").into_bytes(),
                    ext: "png".to_string(),
                    auto: false,
                    selection: None,
                    target_pid: None,
                })
                .expect("insert");
            ids.push(record.capture_id);
        }
        // Equal timestamps need a unique tie-break, or OFFSET pages are free to
        // repeat or skip the boundary rows depending on the query plan.
        ids.sort();
        ids.reverse();
        let mut order = Vec::new();
        for offset in [0, 2, 4] {
            let page = store
                .timeline(&TimelineFilter {
                    limit: 2,
                    offset,
                    ..TimelineFilter::default()
                })
                .expect("page");
            order.extend(page.into_iter().map(|row| row.capture_id));
        }
        assert_eq!(order, ids, "paging partitions equal timestamps by id");
    }

    #[test]
    fn timeline_order_uses_the_two_column_index_and_capture_id_is_unique() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT capture_id FROM captures
                 WHERE (?1 IS NULL OR day = ?1)
                   AND (?2 IS NULL OR app = ?2)
                   AND (?3 IS NULL OR scope = ?3)
                 ORDER BY ts DESC, capture_id DESC
                 LIMIT ?4 OFFSET ?5",
            )
            .expect("prepare plan");
        let plan: Vec<String> = stmt
            .query_map(
                params![
                    Option::<String>::None,
                    Option::<String>::None,
                    Option::<String>::None,
                    1000i64,
                    0i64
                ],
                |row| row.get::<_, String>(3),
            )
            .expect("query plan")
            .map(|row| row.expect("plan row"))
            .collect();
        let joined = plan.join(" | ");
        assert!(
            joined.contains("idx_captures_ts_id"),
            "the timeline order should use the composite index, got: {joined}"
        );
        assert!(
            !joined.to_uppercase().contains("TEMP B-TREE"),
            "paging over equal timestamps should not temp-sort, got: {joined}"
        );
        let primary_key_columns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('captures') WHERE name = 'capture_id' AND pk = 1",
                [],
                |row| row.get(0),
            )
            .expect("primary key lookup");
        assert_eq!(
            primary_key_columns, 1,
            "capture_id must be unique so the tie-break is a total order"
        );
    }

    #[test]
    fn a_pin_flips_the_retention_and_an_unknown_capture_is_left_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let InsertOutcome {
            record, created, ..
        } = store
            .insert(&NewCapture {
                scope: Scope::Region,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"keep this receipt".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            })
            .expect("insert");
        assert!(created);
        assert_eq!(record.retention, "default", "every capture is born default");

        let sidecar = dir.path().join(&record.path).with_extension("json");
        let written = |path: &std::path::Path| -> CaptureRecord {
            serde_json::from_str(&fs::read_to_string(path).expect("read sidecar"))
                .expect("parse sidecar")
        };

        let pinned = store
            .set_pinned(&record.capture_id, true)
            .expect("pin is not an error")
            .expect("the store holds this capture");
        assert_eq!(pinned.retention, "pinned");
        assert_eq!(
            written(&sidecar).retention,
            "pinned",
            "the sidecar is the source of truth, so the file agrees with the index"
        );
        assert_eq!(
            store
                .lookup(&record.capture_id)
                .expect("lookup")
                .expect("record")
                .retention,
            "pinned"
        );

        let unpinned = store
            .set_pinned(&record.capture_id, false)
            .expect("unpin is not an error")
            .expect("the store holds this capture");
        assert_eq!(unpinned.retention, "default", "unpin returns it to default");
        assert_eq!(written(&sidecar).retention, "default");

        // An id the store does not hold answers `None`, writes nothing and is
        // not an error: the capture that is there keeps the retention it had.
        assert!(
            store
                .set_pinned("cap_never_taken", true)
                .expect("an unknown id is not an error")
                .is_none(),
            "a capture the store does not hold cannot be pinned"
        );
        let rows = store
            .timeline(&TimelineFilter {
                limit: 50,
                ..TimelineFilter::default()
            })
            .expect("timeline");
        assert_eq!(rows.len(), 1, "no row was created for the unknown id");
        assert_eq!(rows[0].retention, "default");
        assert_eq!(
            written(&sidecar).retention,
            "default",
            "the unknown id did not rewrite this capture's sidecar"
        );
    }

    #[test]
    fn the_pin_command_answers_an_unknown_capture() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let InsertOutcome {
            record, created, ..
        } = store
            .insert(&NewCapture {
                scope: Scope::Region,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"a receipt the command must spare".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            })
            .expect("insert");
        assert!(created);
        drop(store);

        // The command's inner half opens the store at the same root the other
        // capture commands use, so a pin it writes is the one the timeline and
        // the trim read afterwards.
        let pinned = set_pinned_at(dir.path(), &record.capture_id, true).expect("pin");
        assert_eq!(pinned.retention, "pinned");
        assert!(pinned.is_pinned());
        let reopened = CaptureStore::open(dir.path()).expect("reopen");
        assert_eq!(
            reopened
                .lookup(&record.capture_id)
                .expect("lookup")
                .expect("record")
                .retention,
            "pinned",
            "the command wrote through the index the windows read"
        );
        assert_eq!(
            set_pinned_at(dir.path(), &record.capture_id, false)
                .expect("unpin")
                .retention,
            "default",
            "the same command unpins"
        );

        // An id the store does not hold answers an error string, never a silent
        // success: a window that printed "Pinned" for a missing capture would
        // be showing a state the trim does not honour.
        let error = set_pinned_at(dir.path(), "cap_never_taken", true)
            .expect_err("an unknown id is an error");
        assert!(
            error.contains("cap_never_taken"),
            "the error names the capture it could not find: {error}"
        );
        assert_eq!(
            reopened
                .timeline(&TimelineFilter {
                    limit: 50,
                    ..TimelineFilter::default()
                })
                .expect("timeline")
                .len(),
            1,
            "the unknown id created no row"
        );
    }

    #[test]
    fn a_pin_survives_a_rebuild_from_the_sidecars() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let InsertOutcome {
            record, created, ..
        } = store
            .insert(&NewCapture {
                scope: Scope::Window,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: Some("Finder".to_string()),
                window_title: Some("Receipt".to_string()),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"a receipt the trim must spare".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            })
            .expect("insert");
        assert!(created);

        store
            .set_pinned(&record.capture_id, true)
            .expect("pin is not an error")
            .expect("the store holds this capture");
        drop(store);

        // The index is deleted and re-inserted from the sidecars, so a pin that
        // only reached the index is gone here.
        let rebuilt = CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        let after_rebuild = rebuilt
            .lookup(&record.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(
            after_rebuild.retention, "pinned",
            "the sidecar carries the pin, so the rebuild reports it"
        );
        let rows = rebuilt
            .timeline(&TimelineFilter {
                limit: 50,
                ..TimelineFilter::default()
            })
            .expect("timeline");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].retention, "pinned", "the rebuilt row is pinned too");

        rebuilt
            .set_pinned(&record.capture_id, false)
            .expect("unpin is not an error")
            .expect("the rebuilt store holds this capture");
        drop(rebuilt);

        let rebuilt_again = CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        assert_eq!(
            rebuilt_again
                .lookup(&record.capture_id)
                .expect("lookup")
                .expect("record")
                .retention,
            "default",
            "an unpin survives the same rebuild as `default`"
        );
    }

    #[test]
    fn an_index_written_before_the_selection_columns_still_opens() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("captures")).expect("captures dir");
        {
            let conn =
                Connection::open(dir.path().join("capture_index.sqlite")).expect("old index");
            conn.execute_batch(
                "CREATE TABLE captures (
                     capture_id TEXT PRIMARY KEY, ts INTEGER NOT NULL, day TEXT NOT NULL,
                     scope TEXT NOT NULL, display_id TEXT NOT NULL, app TEXT,
                     window_title TEXT, path TEXT NOT NULL, w_px INTEGER NOT NULL,
                     h_px INTEGER NOT NULL, scale REAL NOT NULL, sha256 TEXT NOT NULL UNIQUE,
                     retention TEXT NOT NULL DEFAULT 'default', auto INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO captures VALUES ('cap_old', 1, '1970-01-01', 'region', '1', NULL,
                     NULL, 'captures/1970/01/01/cap_old.png', 40, 30, 2.0, 'aa', 'default', 0);",
            )
            .expect("old schema");
        }

        let store = CaptureStore::open(dir.path()).expect("open migrates the index");
        let found = store
            .lookup("cap_old")
            .expect("lookup")
            .expect("record");
        assert_eq!(found.selection, None, "an old record has no rect to crop to");
        assert_eq!(found.w_px, 40);
    }

    #[test]
    fn stats_sum_sizes_and_track_oldest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::write(root.join("a.png"), vec![0u8; 10]).expect("write a");
        fs::write(root.join("b.png"), vec![0u8; 25]).expect("write b");
        let record = |path: &str, ts: u64| CaptureRecord {
            capture_id: path.to_string(),
            ts,
            day: "1970-01-01".to_string(),
            scope: "window".to_string(),
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            path: path.to_string(),
            w_px: 1,
            h_px: 1,
            scale: 1.0,
            sha256: path.to_string(),
            retention: "default".to_string(),
            auto: false,
            selection: None,
            target_pid: None,
            insertion: None,
            ocr_text: None,
        };
        let records = vec![record("a.png", 200), record("b.png", 100)];
        let stats = stats_from(&records, root);
        assert_eq!(stats.count, 2);
        assert_eq!(stats.bytes, 35);
        assert_eq!(stats.oldest_ms, Some(100));

        let missing = stats_from(&[record("gone.png", 5)], root);
        assert_eq!(missing.bytes, 0);
        assert_eq!(missing.oldest_ms, Some(5));
    }

    #[test]
    fn trim_deletes_the_planned_files_and_reports_the_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };
        let oldest = insert(1_000, b"one");
        let middle = insert(2_000, b"twoo");
        let newest = insert(3_000, b"three");

        // 12 bytes held against a 9 byte cap: the oldest capture pays for it,
        // and the plan names no other one.
        let quota = RetentionPolicy {
            window_days: None,
            quota_bytes: 9,
        };
        let removed = store.trim(quota, 4_000).expect("trim");
        assert_eq!(
            removed,
            vec![oldest.capture_id.clone()],
            "the ids the plan named come back"
        );

        let image = |record: &CaptureRecord| dir.path().join(&record.path);
        assert!(!image(&oldest).exists(), "the trimmed image is gone");
        assert!(
            !image(&oldest).with_extension("json").exists(),
            "its sidecar went with it"
        );
        assert!(
            store
                .lookup(&oldest.capture_id)
                .expect("lookup")
                .is_none(),
            "and its index row"
        );
        for kept in [&middle, &newest] {
            assert!(
                image(kept).exists(),
                "{} was not in the plan, so its image stays",
                kept.capture_id
            );
            assert!(
                image(kept).with_extension("json").exists(),
                "{} keeps its sidecar",
                kept.capture_id
            );
            assert!(
                store.lookup(&kept.capture_id).expect("lookup").is_some(),
                "{} keeps its index row",
                kept.capture_id
            );
        }
    }

    #[test]
    fn a_policy_change_trims_the_store_now() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };
        let oldest = insert(1_000, b"one");
        let newest = insert(2_000, b"twoo");
        let unchanged = RetentionPolicy {
            window_days: None,
            quota_bytes: 1024,
        };
        let tighter = RetentionPolicy {
            window_days: None,
            quota_bytes: 4,
        };

        // Saving a different value when nothing changed does not touch the store.
        let none = trim_on_policy_change(dir.path(), unchanged, unchanged, 3_000)
            .expect("unchanged policy");
        assert!(none.is_none());
        assert!(dir.path().join(&oldest.path).exists());

        // A tighter cap saved in Settings trims immediately instead of waiting
        // for the next capture to pay for the store already on disk.
        let report = trim_on_policy_change(dir.path(), unchanged, tighter, 3_000)
            .expect("tighter policy")
            .expect("a trim report");
        assert_eq!(report.capture_ids, vec![oldest.capture_id.clone()]);
        assert_eq!(report.bytes, 3);
        assert!(!dir.path().join(&oldest.path).exists());
        assert!(dir.path().join(&newest.path).exists());

        // Loosening the cap trims nothing and reports no notice.
        let loosened = trim_on_policy_change(dir.path(), tighter, unchanged, 3_000)
            .expect("looser policy");
        assert!(loosened.is_none());
        assert!(dir.path().join(&newest.path).exists());
    }

    #[test]
    fn a_store_connection_sets_a_five_second_busy_timeout() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let conn = store.conn.lock().unwrap();
        let timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .expect("read busy_timeout");
        assert_eq!(timeout, 5_000);
    }

    #[test]
    fn a_trim_report_with_nothing_to_remove_has_no_ids_or_bytes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let report = store
            .trim_report(
                RetentionPolicy {
                    window_days: None,
                    quota_bytes: 1024,
                },
                1_000,
            )
            .expect("trim");
        assert!(report.capture_ids.is_empty());
        assert_eq!(report.bytes, 0);
    }

    #[test]
    fn trim_reports_the_removed_ids_oldest_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };
        let oldest = insert(1_000, b"one");
        let middle = insert(2_000, b"twoo");
        let newest = insert(3_000, b"three");

        // 12 bytes held against a 6 byte cap: the two oldest pay for it in the
        // order they were written, and the newest — the capture the store
        // cannot do without — stays.
        let quota = RetentionPolicy {
            window_days: None,
            quota_bytes: 6,
        };
        // The type is half the contract: `trim` hands back ids, not the
        // `Trimmed` report an insert collects for the tray.
        let removed: Vec<String> = store.trim(quota, 4_000).expect("trim");
        assert_eq!(
            removed,
            vec![oldest.capture_id.clone(), middle.capture_id.clone()],
            "the ids come back oldest first: every capture the plan named, and no other"
        );

        let timeline = store
            .timeline(&TimelineFilter {
                limit: 50,
                ..TimelineFilter::default()
            })
            .expect("timeline");
        assert_eq!(
            timeline.len(),
            1,
            "the view the manual delete reads keeps exactly what the plan spared"
        );
        assert_eq!(timeline[0].capture_id, newest.capture_id);
    }

    #[test]
    fn delete_all_reports_the_ids_it_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };
        let first = insert(1_000, b"one");
        let second = insert(2_000, b"two");

        let deleted = store.delete_all().expect("delete all");

        assert_eq!(deleted.removed, 2, "the count still comes back");
        let mut reported = deleted.capture_ids.clone();
        reported.sort();
        let mut expected = vec![first.capture_id, second.capture_id];
        expected.sort();
        assert_eq!(
            reported, expected,
            "every removed id is reported, not only a count"
        );
    }

    #[test]
    fn deleting_from_a_window_refreshes_the_forget_line() {
        let dir = tempfile::tempdir().expect("tempdir");
        let now = now_ms();
        let store = CaptureStore::open(dir.path()).expect("open");
        let mut ids = Vec::new();
        for image in [b"one".as_slice(), b"two".as_slice()] {
            ids.push(
                store
                    .insert(&NewCapture {
                        scope: Scope::Region,
                        ts_ms: now,
                        display_id: "1".to_string(),
                        app: None,
                        window_title: None,
                        w_px: 40,
                        h_px: 30,
                        scale: 2.0,
                        image: image.to_vec(),
                        ext: "png".to_string(),
                        auto: false,
                        selection: None,
                        target_pid: None,
                    })
                    .expect("insert")
                    .record
                    .capture_id,
            );
        }
        drop(store);
        assert_eq!(
            crate::tray::forget_line_at(dir.path()),
            ("Forget Today's 2 Captures".to_string(), true)
        );

        let mut refreshed = 0;
        delete_one_and_refresh(dir.path(), &ids[0], || refreshed += 1).expect("delete one");
        assert_eq!(refreshed, 1, "the viewer's delete re-reads the tray line");
        assert_eq!(
            crate::tray::forget_line_at(dir.path()),
            ("Forget Today's 1 Capture".to_string(), true)
        );

        let mut cleared = 0;
        delete_all_and_refresh(dir.path(), || cleared += 1).expect("clear");
        assert_eq!(cleared, 1, "clearing the store re-reads the tray line");
        assert_eq!(
            crate::tray::forget_line_at(dir.path()),
            ("No Captures Today".to_string(), false)
        );

        let mut failed = 0;
        assert!(delete_one_and_refresh(dir.path(), &ids[0], || failed += 1).is_err());
        assert_eq!(failed, 0, "a delete that changed nothing does not refresh");
    }

    #[test]
    fn clearing_the_store_marks_memory_refs() {
        use crate::memory::{MemoryEntry, MemoryStore, MemoryType, DELETED_CAPTURE_REF};

        let dir = tempfile::tempdir().expect("tempdir");
        let captures = CaptureStore::open(dir.path()).expect("open");
        let InsertOutcome { record, .. } = captures
            .insert(&NewCapture {
                scope: Scope::Region,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"not really a png".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            })
            .expect("insert");

        let memory = MemoryStore::open(dir.path()).expect("memory open");
        let mut note = MemoryEntry::new(
            MemoryType::Semantic,
            "# Krebs cycle\nA fact learned from a capture.".to_string(),
        );
        note.origin = "user-save".to_string();
        note.source_refs = vec![record.capture_id.clone(), "cap_kept".to_string()];
        memory.write(&note).expect("write note");

        let cleared = clear_local_store(dir.path()).expect("clear");

        assert_eq!(cleared.captures.removed, 1, "the capture row is gone");
        assert_eq!(
            cleared.marked_memory, 1,
            "the note that cited it is swept in the same pass"
        );
        let after = memory
            .lookup(&note.id)
            .expect("lookup")
            .expect("the note itself survives");
        assert_eq!(
            after.source_refs,
            vec![DELETED_CAPTURE_REF.to_string(), "cap_kept".to_string()],
            "the deleted capture's ref becomes the marker, the other ref is untouched"
        );
        assert_eq!(after.body, note.body, "the body is still the user's");
    }

    #[test]
    fn a_retention_window_selects_only_older_unpinned_captures() {
        let now: u64 = 1_765_000_000_000;
        let day: u64 = 86_400_000;
        let record = |id: &str, ts: u64, retention: &str| CaptureRecord {
            capture_id: id.to_string(),
            ts,
            day: "2025-12-08".to_string(),
            scope: "window".to_string(),
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            path: format!("captures/{id}.png"),
            w_px: 1,
            h_px: 1,
            scale: 1.0,
            sha256: id.to_string(),
            retention: retention.to_string(),
            auto: false,
            selection: None,
            target_pid: None,
            insertion: None,
            ocr_text: None,
        };
        // The store that motivated this: captures from months ago next to the
        // one just taken, and a pinned capture the window must not touch.
        let records = vec![
            record("cap_pinned", now - 90 * day, "pinned"),
            record("cap_oldest", now - 90 * day, "default"),
            record("cap_old", now - 30 * day, "default"),
            record("cap_edge", now - 7 * day, "default"),
            record("cap_inside", now - 6 * day, "default"),
            record("cap_fresh", now, "default"),
        ];

        let sizes = vec![1_000_000u64; records.len()];
        let week = RetentionPolicy {
            window_days: Some(7),
            quota_bytes: u64::MAX,
        };
        assert_eq!(
            plan_trim(&records, &sizes, week, now),
            vec!["cap_oldest".to_string(), "cap_old".to_string()],
            "a capture older than the window goes, oldest first; one exactly at \
             the edge is still inside it, one inside it stays, and the pinned \
             one outlives the window"
        );

        // RFC-0003 §4.7: the auto-delete window is the opt-in part. No window
        // configured has to mean nothing is selected, not everything.
        let keep_everything = RetentionPolicy {
            window_days: None,
            quota_bytes: u64::MAX,
        };
        assert!(
            plan_trim(&records, &sizes, keep_everything, now).is_empty(),
            "without a window the planner selects nothing"
        );
    }

    #[test]
    fn the_planner_trims_the_oldest_until_the_store_fits() {
        let now: u64 = 1_765_000_000_000;
        let day: u64 = 86_400_000;
        let mb: u64 = 1024 * 1024;
        let record = |id: &str, age_ms: u64, retention: &str| CaptureRecord {
            capture_id: id.to_string(),
            ts: now - age_ms,
            day: "2025-12-08".to_string(),
            scope: "window".to_string(),
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            path: format!("captures/{id}.png"),
            w_px: 1,
            h_px: 1,
            scale: 1.0,
            sha256: id.to_string(),
            retention: retention.to_string(),
            auto: false,
            selection: None,
            target_pid: None,
            insertion: None,
            ocr_text: None,
        };

        let records = vec![
            record("cap_a", 5 * day, "default"),
            record("cap_b", 4 * day, "default"),
            record("cap_c", 3 * day, "default"),
            record("cap_d", 2 * day, "default"),
            record("cap_e", day, "default"),
        ];
        let sizes = vec![mb, 2 * mb, 3 * mb, 4 * mb, 5 * mb];

        // 15 MB held against a 10 MB quota: the three oldest go (1+2+3 MB) and
        // the store is left at 9 MB. The fourth would take it to 5 MB, which
        // nobody asked for, so the planner must stop after the third.
        let ten_mb = RetentionPolicy {
            window_days: None,
            quota_bytes: 10 * mb,
        };
        assert_eq!(
            plan_trim(&records, &sizes, ten_mb, now),
            vec![
                "cap_a".to_string(),
                "cap_b".to_string(),
                "cap_c".to_string()
            ],
            "the oldest captures go until the store fits, and not one capture further"
        );

        // A store that already fits loses nothing, and exactly at the quota
        // still counts as fitting.
        let exactly = RetentionPolicy {
            window_days: None,
            quota_bytes: 15 * mb,
        };
        assert!(
            plan_trim(&records, &sizes, exactly, now).is_empty(),
            "a store exactly at the quota fits"
        );
        let roomy = RetentionPolicy {
            window_days: None,
            quota_bytes: 500 * mb,
        };
        assert!(
            plan_trim(&records, &sizes, roomy, now).is_empty(),
            "a store under the quota fits"
        );

        // Pinning is a promise not to delete, not a promise the store has room:
        // the pinned capture is the oldest and by far the largest and stays,
        // while its bytes still count — so both unpinned captures have to go.
        let pinned = vec![
            record("cap_pinned", 9 * day, "pinned"),
            record("cap_x", 5 * day, "default"),
            record("cap_y", day, "default"),
        ];
        let pinned_sizes = vec![10 * mb, mb, mb];
        let tight = RetentionPolicy {
            window_days: None,
            quota_bytes: 10 * mb,
        };
        assert_eq!(
            plan_trim(&pinned, &pinned_sizes, tight, now),
            vec!["cap_x".to_string(), "cap_y".to_string()],
            "a pinned capture is never selected even as the oldest, and its bytes still count"
        );

        // The window pass runs first and the quota pass continues after it: the
        // two oldest are outside a three-day window, the third is taken by the
        // quota, and no id appears twice.
        let window = RetentionPolicy {
            window_days: Some(3),
            quota_bytes: 10 * mb,
        };
        assert_eq!(
            plan_trim(&records, &sizes, window, now),
            vec![
                "cap_a".to_string(),
                "cap_b".to_string(),
                "cap_c".to_string()
            ],
            "the window's captures come first, the quota pass continues after them, and no id repeats"
        );
    }

    #[test]
    fn an_insert_trims_what_the_policy_selects() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };

        // Ten bytes in, ten bytes more, against a fifteen byte cap: the insert
        // that takes the store over is the insert that pays for it.
        store.set_policy(RetentionPolicy {
            window_days: None,
            quota_bytes: 15,
        });
        let first = insert(1_000, b"0123456789");
        let second = insert(2_000, b"abcdefghij");

        let image = |record: &CaptureRecord| dir.path().join(&record.path);
        assert!(
            !image(&first).exists() && !image(&first).with_extension("json").exists(),
            "the oldest capture paid for the cap, image and sidecar both"
        );
        assert!(
            store.lookup(&first.capture_id).expect("lookup").is_none(),
            "and its index row"
        );
        assert!(
            image(&second).exists() && image(&second).with_extension("json").exists(),
            "the capture just written keeps its image and sidecar"
        );
        assert!(
            store.lookup(&second.capture_id).expect("lookup").is_some(),
            "and its index row: insert never trims what it just wrote"
        );

        // A cap below one capture cannot be met, and the capture that cannot
        // pay is not the one the person just took: the store keeps the newest
        // and forgets the capture that outlived it.
        store.set_policy(RetentionPolicy {
            window_days: None,
            quota_bytes: 1,
        });
        let newest = insert(3_000, b"another frame, far larger than one byte");
        assert!(
            image(&newest).exists() && store.lookup(&newest.capture_id).expect("lookup").is_some(),
            "the capture just written is never the one trimmed"
        );
        assert!(
            store.lookup(&second.capture_id).expect("lookup").is_none(),
            "everything the cap can pay for still goes"
        );

        // The window pass runs at insert time too: an insert past the window's
        // edge forgets the captures that outlived it, not only the ones a
        // quota selected.
        store.set_policy(RetentionPolicy {
            window_days: Some(0),
            quota_bytes: u64::MAX,
        });
        let after = insert(4_000, b"one more");
        assert!(
            store.lookup(&newest.capture_id).expect("lookup").is_none(),
            "a capture older than the window went with the next insert"
        );
        assert!(
            store.lookup(&after.capture_id).expect("lookup").is_some(),
            "and the capture just written stayed"
        );
    }

    #[test]
    fn an_insert_reports_what_its_trim_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert")
        };

        // Ten bytes in against a fifteen byte cap fits, so the first insert
        // deletes nothing and says so.
        store.set_policy(RetentionPolicy {
            window_days: None,
            quota_bytes: 15,
        });
        let first = insert(1_000, b"0123456789");
        assert!(first.created, "the first capture is new");
        assert_eq!(
            first.trimmed,
            Trimmed::default(),
            "an insert whose trim selects nothing reports nothing"
        );

        // The second takes the store over the cap, so the first pays for it:
        // the insert that deleted it is the one that can report it, and it must.
        let second = insert(2_000, b"abcdefghij");
        assert_eq!(
            second.trimmed.capture_ids,
            vec![first.record.capture_id.clone()],
            "the ids the trim removed come back beside the record, oldest first"
        );
        assert_eq!(
            second.trimmed.bytes, 10,
            "and the bytes those images held, so the report can be read without the store"
        );

        // The same image again is a duplicate: nothing is written, no trim runs,
        // and the report is empty rather than stale.
        let duplicate = insert(3_000, b"abcdefghij");
        assert!(!duplicate.created, "an exact duplicate is not a new capture");
        assert_eq!(
            duplicate.trimmed,
            Trimmed::default(),
            "a duplicate insert trims nothing and reports nothing"
        );

        // Room to spare: the insert trims nothing, and still reports the record.
        store.set_policy(RetentionPolicy {
            window_days: None,
            quota_bytes: u64::MAX,
        });
        let third = insert(4_000, b"one more");
        assert!(third.created, "a new image is a new capture");
        assert_eq!(
            third.trimmed,
            Trimmed::default(),
            "a store under its cap reports an empty trim, not the last one"
        );
    }

    #[test]
    fn an_insert_time_trim_keeps_the_pinned_capture() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 4,
                h_px: 3,
                scale: 1.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };
        let image = |record: &CaptureRecord| dir.path().join(&record.path);
        let holds = |record: &CaptureRecord| {
            image(record).exists()
                && image(record).with_extension("json").exists()
                && store.lookup(&record.capture_id).expect("lookup").is_some()
        };

        // A 30 byte cap. The receipt is the oldest capture in the store and by
        // far the largest, so the quota pass has to walk past it to fit: the
        // one capture a person singled out cannot be the one the cap takes.
        store.set_policy(RetentionPolicy {
            window_days: None,
            quota_bytes: 30,
        });
        let receipt = insert(1_000, b"the receipt nobody may delete");
        store
            .set_pinned(&receipt.capture_id, true)
            .expect("pin is not an error")
            .expect("the store holds this capture");

        // 25 + 10 bytes against the 30 byte cap. The just-written capture pays
        // for nothing, so nothing goes yet and the store is over its cap.
        let wallpaper = insert(2_000, b"wallpaper!");
        let frame = insert(3_000, b"a frame!!");

        assert!(
            holds(&receipt),
            "the pinned capture is the oldest and the largest and still stays: \
             image, sidecar and index row"
        );
        assert_eq!(
            store
                .lookup(&receipt.capture_id)
                .expect("lookup")
                .expect("record")
                .retention,
            "pinned",
            "and it stays pinned, so the next trim spares it too"
        );
        assert!(
            !holds(&wallpaper),
            "the unpinned capture the plan selects went, oldest first"
        );
        assert!(
            holds(&frame),
            "the capture just written keeps its image, sidecar and row"
        );

        // Unpinning hands it back to the policy: the next insert's trim is free
        // to take it, and does, because it is still the oldest capture there.
        store
            .set_pinned(&receipt.capture_id, false)
            .expect("unpin is not an error")
            .expect("the store holds this capture");
        insert(4_000, b"one more!");
        assert!(
            !holds(&receipt),
            "once unpinned the next trim takes it, oldest first"
        );
    }

    #[test]
    fn stats_empty_is_zeroed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let stats = stats_from(&[], dir.path());
        assert_eq!(stats.count, 0);
        assert_eq!(stats.bytes, 0);
        assert_eq!(stats.oldest_ms, None);
    }

    #[test]
    fn day_string_known_dates() {
        assert_eq!(day_string(0), "1970-01-01");
        assert_eq!(day_string(1_758_211_353_000), "2025-09-18");
        assert_eq!(day_string(86_399_999), "1970-01-01");
        assert_eq!(day_string(86_400_000), "1970-01-02");
    }

    #[test]
    fn a_local_day_is_the_range_its_timestamps_fall_in() {
        // 2025-09-17T18:00Z is 01:00 on the 18th in Jakarta: the UTC day the
        // index stores is the one before the day the timeline shows.
        const JAKARTA: i64 = 25_200;
        let instant = 1_758_132_000_000;
        let day = local_day(instant, JAKARTA);
        assert_eq!(day.day, "2025-09-18");
        assert_eq!(day_string(instant), "2025-09-17");
        assert_eq!(day.start_ms, 1_758_128_400_000);
        assert_eq!(day.end_ms, 1_758_214_800_000);

        // Half-open: the day owns its first millisecond up to the last, and the
        // next millisecond belongs to the next day.
        assert_eq!(local_day(day.start_ms as u64, JAKARTA).day, "2025-09-18");
        assert_eq!(local_day(day.end_ms as u64 - 1, JAKARTA).day, "2025-09-18");
        assert_eq!(local_day(day.end_ms as u64, JAKARTA).day, "2025-09-19");
        assert_eq!(local_day(day.start_ms as u64 - 1, JAKARTA).day, "2025-09-17");

        // Zero offset is UTC, and a day whose local range starts before the
        // epoch still has a key and a range that holds its instant.
        assert_eq!(local_day(instant, 0).day, "2025-09-17");
        let utc_day = local_day(instant, 0);
        assert_eq!(utc_day.start_ms, 1_758_067_200_000);
        assert!(utc_day.start_ms <= instant as i64 && (instant as i64) < utc_day.end_ms);
        assert_eq!(local_day(0, 0).day, "1970-01-01");
        let epoch_in_jakarta = local_day(0, JAKARTA);
        assert_eq!(epoch_in_jakarta.day, "1970-01-01");
        assert_eq!(epoch_in_jakarta.start_ms, -JAKARTA * 1_000);
        assert!(epoch_in_jakarta.end_ms > 0);
    }
    #[test]
    fn forgetting_a_local_day_spares_the_one_beside_it() {
        const JAKARTA: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            let new = NewCapture {
                scope: Scope::Region,
                ts_ms: ts,
                display_id: "1".to_string(),
                app: None,
                window_title: None,
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: image.to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: None,
            };
            store.insert(&new).expect("insert").record
        };

        // 2025-09-18 local: 01:00 Jakarta, the day the timeline shows and the
        // UTC day the index stores disagree about.
        let day = local_day(1_758_132_000_000, JAKARTA);
        assert_eq!(day.day, "2025-09-18");
        let before = insert((day.start_ms - 1) as u64, b"yesterday evening");
        let first = insert(day.start_ms as u64, b"the first minute");
        let last = insert((day.end_ms - 1) as u64, b"the last minute");
        let after = insert(day.end_ms as u64, b"tomorrow morning");
        // A pin is a trim rule, not a shield: a manual delete takes a pinned
        // capture inside the day, and leaves a pinned one outside it alone.
        store.set_pinned(&before.capture_id, true).expect("pin outside");
        store.set_pinned(&first.capture_id, true).expect("pin inside");
        assert!(dir.path().join(&first.path).with_extension("json").exists());

        let forgotten = store.delete_local_day(&day).expect("forget the day");

        assert_eq!(forgotten.removed, 2, "exactly the day's two captures");
        let mut reported = forgotten.capture_ids.clone();
        reported.sort();
        let mut expected = vec![first.capture_id.clone(), last.capture_id.clone()];
        expected.sort();
        assert_eq!(reported, expected, "the ids the call reports are the rows it took");

        for gone in [&first, &last] {
            assert!(
                store.lookup(&gone.capture_id).expect("lookup").is_none(),
                "a capture inside the day leaves no index row"
            );
            assert!(
                !dir.path().join(&gone.path).exists(),
                "a capture inside the day leaves no image"
            );
            assert!(
                !dir.path().join(&gone.path).with_extension("json").exists(),
                "a capture inside the day leaves no sidecar"
            );
        }
        for kept in [&before, &after] {
            assert!(
                store.lookup(&kept.capture_id).expect("lookup").is_some(),
                "a capture outside the day keeps its row, pinned or not"
            );
            assert!(
                dir.path().join(&kept.path).exists(),
                "a capture outside the day keeps its image"
            );
            assert!(
                dir.path().join(&kept.path).with_extension("json").exists(),
                "a capture outside the day keeps its sidecar"
            );
        }
        let left = store
            .timeline(&TimelineFilter {
                limit: 50,
                ..TimelineFilter::default()
            })
            .expect("timeline");
        assert_eq!(left.len(), 2, "the timeline shows the two the day did not own");
        assert!(
            left.iter()
                .all(|record| record.capture_id == before.capture_id
                    || record.capture_id == after.capture_id),
            "the two the day did not own are the two it left"
        );
    }

    #[test]
    fn counting_a_local_day_sees_the_same_rows_it_forgets() {
        // The count a tray line prints and the rows its click removes have to be
        // one selection: a count that read the UTC `day` column would promise
        // three captures and take two.
        const JAKARTA: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            store
                .insert(&NewCapture {
                    scope: Scope::Region,
                    ts_ms: ts,
                    display_id: "1".to_string(),
                    app: None,
                    window_title: None,
                    w_px: 40,
                    h_px: 30,
                    scale: 2.0,
                    image: image.to_vec(),
                    ext: "png".to_string(),
                    auto: false,
                    selection: None,
                    target_pid: None,
                })
                .expect("insert")
                .record
        };

        let day = local_day(1_758_132_000_000, JAKARTA);
        insert((day.start_ms - 1) as u64, b"yesterday evening");
        insert(day.start_ms as u64, b"the first minute");
        insert((day.end_ms - 1) as u64, b"the last minute");
        insert(day.end_ms as u64, b"tomorrow morning");

        assert_eq!(
            count_local_day(dir.path(), &day).expect("count the day"),
            2,
            "only the two instants inside the day are counted"
        );
        assert_eq!(
            store.count_local_day(&day).expect("count from the handle"),
            2,
            "the root helper and the handle answer the same count"
        );
        let tomorrow = local_day(day.end_ms as u64, JAKARTA);
        assert_eq!(
            count_local_day(dir.path(), &tomorrow).expect("count tomorrow"),
            1,
            "the day after owns the instant that opens it"
        );

        store.delete_local_day(&day).expect("forget the day");

        assert_eq!(
            count_local_day(dir.path(), &day).expect("count after the forget"),
            0,
            "the count the line promised is the count the click removed"
        );
        assert_eq!(
            count_local_day(dir.path(), &tomorrow).expect("count tomorrow again"),
            1,
            "forgetting today leaves tomorrow alone"
        );
    }

    #[test]
    fn forgetting_a_day_marks_its_memory_refs() {
        use crate::memory::{MemoryEntry, MemoryStore, MemoryType, DELETED_CAPTURE_REF};

        const JAKARTA: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let insert = |ts: u64, image: &[u8]| {
            store
                .insert(&NewCapture {
                    scope: Scope::Region,
                    ts_ms: ts,
                    display_id: "1".to_string(),
                    app: None,
                    window_title: None,
                    w_px: 40,
                    h_px: 30,
                    scale: 2.0,
                    image: image.to_vec(),
                    ext: "png".to_string(),
                    auto: false,
                    selection: None,
                    target_pid: None,
                })
                .expect("insert")
                .record
        };

        // 2025-09-18 local in Jakarta, the day the timeline shows.
        let day = local_day(1_758_132_000_000, JAKARTA);
        assert_eq!(day.day, "2025-09-18");
        let inside = insert(day.start_ms as u64, b"the bank statement");
        let beside = insert(day.end_ms as u64, b"the next morning");

        let memory = MemoryStore::open(dir.path()).expect("memory open");
        let mut note = MemoryEntry::new(
            MemoryType::Semantic,
            "# The account\nA fact learned from a capture.".to_string(),
        );
        note.origin = "user-save".to_string();
        note.source_refs = vec![inside.capture_id.clone(), "cap_kept".to_string()];
        memory.write(&note).expect("write note");
        let mut other = MemoryEntry::new(
            MemoryType::Semantic,
            "# Tomorrow\nA fact learned from the day beside it.".to_string(),
        );
        other.origin = "user-save".to_string();
        other.source_refs = vec![beside.capture_id.clone()];
        memory.write(&other).expect("write other note");

        let forgotten = forget_local_day(dir.path(), &day).expect("forget the day");

        assert_eq!(forgotten.captures.removed, 1, "the day's one capture is gone");
        assert_eq!(
            forgotten.captures.capture_ids,
            vec![inside.capture_id.clone()],
            "the call reports the rows it took, so a surface can name them"
        );
        assert_eq!(
            forgotten.marked_memory, 1,
            "the note that cited the day's capture is marked in the same pass"
        );
        let after = memory
            .lookup(&note.id)
            .expect("lookup")
            .expect("the note itself survives");
        assert_eq!(
            after.source_refs,
            vec![DELETED_CAPTURE_REF.to_string(), "cap_kept".to_string()],
            "the forgotten capture's ref becomes the marker, the other ref is untouched"
        );
        assert_eq!(after.body, note.body, "the body is still the user's");
        let kept = memory
            .lookup(&other.id)
            .expect("lookup")
            .expect("the note beside it survives");
        assert_eq!(
            kept.source_refs,
            vec![beside.capture_id],
            "a note citing a capture outside the day keeps the ref it had"
        );
    }

    #[test]
    fn delete_all_takes_cached_thumbnails_with_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let new = NewCapture {
            scope: Scope::Region,
            ts_ms: 1_000,
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            w_px: 40,
            h_px: 30,
            scale: 2.0,
            image: b"one".to_vec(),
            ext: "png".to_string(),
            auto: false,
            selection: None,
            target_pid: None,
        };
        let inserted = store.insert(&new).expect("insert").record;
        let thumbs = dir.path().join("thumbnails");
        fs::create_dir_all(&thumbs).expect("thumb dir");
        let mine = thumbs.join(format!("{}-480.png", inserted.capture_id));
        let other = thumbs.join("cap_OTHERCAPTURE-480.png");
        fs::write(&mine, b"thumb").expect("write");
        fs::write(&other, b"thumb").expect("write");

        store.delete_all().expect("delete all");

        assert!(!mine.exists(), "the deleted capture's thumbnail goes too");
        assert!(other.exists(), "an unrelated thumbnail is left alone");
    }

    #[test]
    fn cleared_store_wire_shape_keeps_the_fields_the_ui_reads() {
        let cleared = ClearedStore {
            captures: DeletedCaptures {
                capture_ids: vec!["cap_del_01".to_string()],
                removed: 1,
            },
            marked_memory: 2,
        };
        let wire = serde_json::to_value(&cleared).expect("serialize");
        assert_eq!(wire["captures"]["capture_ids"][0], "cap_del_01");
        assert_eq!(wire["captures"]["removed"], 1);
        assert_eq!(wire["marked_memory"], 2);
        assert!(
            wire.get("markedMemory").is_none(),
            "the UI parser reads snake_case marked_memory"
        );
    }


    #[test]
    fn text_query_searches_whole_store_with_filters_and_paging() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let base = 1_758_211_353_000u64;
        let insert = |ts_ms: u64,
                      scope: Scope,
                      app: &str,
                      title: &str,
                      image: &[u8],
                      text: Option<&str>| {
            store
                .insert_with_text(
                    &NewCapture {
                        scope,
                        ts_ms,
                        display_id: "1".to_string(),
                        app: Some(app.to_string()),
                        window_title: Some(title.to_string()),
                        w_px: 40,
                        h_px: 30,
                        scale: 2.0,
                        image: image.to_vec(),
                        ext: "png".to_string(),
                        auto: false,
                        selection: None,
                        target_pid: None,
                    },
                    text,
                )
                .expect("insert")
                .record
        };

        // Newest to oldest; c6 falls on the previous UTC day.
        let c1 = insert(base + 50_000, Scope::Window, "Preview", "Verification notes", b"t1", None);
        let c2 = insert(
            base + 40_000,
            Scope::Region,
            "Terminal",
            "zsh",
            b"t2",
            Some("ERROR: verification token expired"),
        );
        let c3 = insert(
            base + 30_000,
            Scope::Region,
            "Preview",
            "Invoice 4482",
            b"t3",
            Some("Invoice 4482 paid"),
        );
        let c4 = insert(
            base + 20_000,
            Scope::Window,
            "Safari",
            "Dashboard",
            b"t4",
            Some("VERIFICATION pending"),
        );
        let c5 = insert(base + 10_000, Scope::Region, "Preview", "Other", b"t5", Some("nothing relevant"));
        let c6 = insert(
            base - 86_400_000,
            Scope::Region,
            "Preview",
            "Verification archive",
            b"t6",
            None,
        );

        // Whole store, newest first, case-insensitive, over metadata and OCR
        // text, with limit/offset applied after filtering all matches.
        let first_page = store
            .timeline(&TimelineFilter {
                text: Some("VEriFiCATION".to_string()),
                limit: 2,
                offset: 0,
                ..Default::default()
            })
            .expect("first page");
        assert_eq!(
            first_page.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c1.capture_id.clone(), c2.capture_id.clone()]
        );
        let second_page = store
            .timeline(&TimelineFilter {
                text: Some("verification".to_string()),
                limit: 2,
                offset: 2,
                ..Default::default()
            })
            .expect("second page");
        assert_eq!(
            second_page.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c4.capture_id.clone(), c6.capture_id.clone()]
        );

        // AND with scope, app and day; each drops the non-matching rows.
        let window = store
            .timeline(&TimelineFilter {
                text: Some("verification".to_string()),
                scope: Some(Scope::Window),
                limit: 10,
                ..Default::default()
            })
            .expect("scope and text");
        assert_eq!(
            window.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c1.capture_id.clone(), c4.capture_id.clone()]
        );
        let preview = store
            .timeline(&TimelineFilter {
                text: Some("verification".to_string()),
                app: Some("Preview".to_string()),
                limit: 10,
                ..Default::default()
            })
            .expect("app and text");
        assert_eq!(
            preview.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c1.capture_id.clone(), c6.capture_id.clone()]
        );
        let today = store
            .timeline(&TimelineFilter {
                text: Some("verification".to_string()),
                day: Some(c1.day.clone()),
                limit: 10,
                ..Default::default()
            })
            .expect("day and text");
        assert_eq!(
            today.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c1.capture_id.clone(), c2.capture_id.clone(), c4.capture_id.clone()]
        );

        // Metadata fields each match on their own, not only OCR text.
        for (needle, expected) in [
            ("terminal".to_string(), c2.capture_id.clone()),
            ("Invoice 4482".to_string(), c3.capture_id.clone()),
            (c3.capture_id.to_lowercase(), c3.capture_id.clone()),
        ] {
            let found = store
                .timeline(&TimelineFilter {
                    text: Some(needle),
                    limit: 10,
                    ..Default::default()
                })
                .expect("metadata match");
            assert!(
                found.iter().any(|r| r.capture_id == expected),
                "text filter must match capture metadata: {expected}"
            );
        }
        let unmatched = store
            .timeline(&TimelineFilter {
                text: Some("no-such-word".to_string()),
                limit: 10,
                ..Default::default()
            })
            .expect("unmatched");
        assert!(unmatched.is_empty());
        assert!(unmatched.iter().all(|r| r.capture_id != c5.capture_id));

        // Queries without text are unchanged: newest first, paged by SQL.
        let plain = store
            .timeline(&TimelineFilter {
                limit: 2,
                offset: 2,
                ..Default::default()
            })
            .expect("plain page");
        assert_eq!(
            plain.iter().map(|r| r.capture_id.clone()).collect::<Vec<_>>(),
            vec![c3.capture_id.clone(), c4.capture_id.clone()]
        );
        let blank = store
            .timeline(&TimelineFilter {
                text: Some("   ".to_string()),
                limit: 10,
                ..Default::default()
            })
            .expect("blank text");
        assert_eq!(blank.len(), 6, "blank text is no text filter");

        // The MCP router's timeline.query carries the same filter.
        let router = CaptureRouter::new(store);
        let routed = router
            .route(
                "timeline.query",
                &serde_json::json!({ "text": "  verification  ", "limit": 1 }),
            )
            .expect("timeline.query routes text");
        let rows = routed.as_array().expect("records array");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["capture_id"], c1.capture_id);
    }

    #[test]
    fn migration_backfill_rebuild_and_delete_keep_text_in_step() {
        let dir = tempfile::tempdir().expect("tempdir");
        let legacy_ts = 1_758_132_000_000u64;
        let legacy_day = day_string(legacy_ts);
        let legacy_rel = format!(
            "captures/{}/{}/{}/cap_legacy.png",
            &legacy_day[0..4],
            &legacy_day[5..7],
            &legacy_day[8..10]
        );
        let legacy_abs = dir.path().join(&legacy_rel);
        fs::create_dir_all(legacy_abs.parent().unwrap()).expect("legacy dir");
        fs::write(&legacy_abs, b"legacy image").expect("legacy image");
        let legacy_sidecar = legacy_abs.with_extension("json");
        fs::write(
            &legacy_sidecar,
            serde_json::to_string(&serde_json::json!({
                "capture_id": "cap_legacy",
                "ts": legacy_ts,
                "day": legacy_day,
                "scope": "window",
                "display_id": "1",
                "app": "Preview",
                "window_title": "legacy",
                "path": legacy_rel,
                "w_px": 40,
                "h_px": 30,
                "scale": 2.0,
                "sha256": "legacy-sha",
                "retention": "default",
                "auto": false
            }))
            .unwrap(),
        )
        .expect("legacy sidecar");

        // An index written before ocr_text existed: opening it adds the column
        // and keeps every row and its files intact.
        {
            let conn = Connection::open(dir.path().join("capture_index.sqlite"))
                .expect("old index");
            conn.execute_batch(
                "CREATE TABLE captures (
                    capture_id TEXT PRIMARY KEY,
                    ts INTEGER NOT NULL,
                    day TEXT NOT NULL,
                    scope TEXT NOT NULL,
                    display_id TEXT NOT NULL,
                    app TEXT,
                    window_title TEXT,
                    path TEXT NOT NULL,
                    w_px INTEGER NOT NULL,
                    h_px INTEGER NOT NULL,
                    scale REAL NOT NULL,
                    sha256 TEXT NOT NULL UNIQUE,
                    retention TEXT NOT NULL DEFAULT 'default',
                    auto INTEGER NOT NULL DEFAULT 0,
                    target_pid INTEGER,
                    inserted_app TEXT,
                    inserted_method TEXT,
                    sel_x INTEGER,
                    sel_y INTEGER,
                    sel_w INTEGER,
                    sel_h INTEGER
                );",
            )
            .expect("old schema");
            conn.execute(
                "INSERT INTO captures (capture_id, ts, day, scope, display_id, app, window_title, path, w_px, h_px, scale, sha256, retention, auto)
                 VALUES (?1, ?2, ?3, 'window', '1', 'Preview', 'legacy', ?4, 40, 30, 2.0, 'legacy-sha', 'default', 0)",
                rusqlite::params!["cap_legacy", legacy_ts as i64, legacy_day, legacy_rel],
            )
            .expect("old row");
        }
        let store = CaptureStore::open(dir.path()).expect("open migrated store");
        let migrated = store
            .lookup("cap_legacy")
            .expect("lookup")
            .expect("old row survives migration");
        assert_eq!(migrated.ts, legacy_ts);
        assert_eq!(migrated.ocr_text, None);

        // One background pass backfills rows missing text and is idempotent.
        let extract = |bytes: &[u8]| -> Option<String> {
            if bytes == b"legacy image" {
                Some("Legacy verification code".to_string())
            } else {
                None
            }
        };
        assert_eq!(
            crate::capture_text::backfill_missing(&store, &extract).expect("backfill"),
            1
        );
        let filled = store
            .lookup("cap_legacy")
            .expect("lookup")
            .expect("legacy after backfill");
        assert_eq!(filled.ocr_text.as_deref(), Some("Legacy verification code"));
        let raw = fs::read_to_string(&legacy_sidecar).expect("read sidecar");
        assert!(raw.contains("Legacy verification code"));
        let found = store
            .timeline(&TimelineFilter {
                text: Some("verification".to_string()),
                limit: 10,
                ..Default::default()
            })
            .expect("text search");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].capture_id, "cap_legacy");
        assert_eq!(
            store.backfill_ocr_text(&extract).expect("second backfill"),
            0,
            "a row that already has text is not extracted again"
        );

        // A capture deleted while its extraction is running must not come back:
        // the backfill never writes a sidecar or row for an id that is gone.
        let make = |ts_ms: u64, image: &[u8]| NewCapture {
            scope: Scope::Window,
            ts_ms,
            display_id: "1".to_string(),
            app: Some("Preview".to_string()),
            window_title: Some("capture".to_string()),
            w_px: 40,
            h_px: 30,
            scale: 2.0,
            image: image.to_vec(),
            ext: "png".to_string(),
            auto: false,
            selection: None,
            target_pid: None,
        };
        let ghost = store
            .insert(&make(legacy_ts + 10_000, b"ghost image"))
            .expect("insert ghost")
            .record;
        let ghost_id = ghost.capture_id.clone();
        let gained = store
            .backfill_ocr_text(&|bytes: &[u8]| {
                if bytes == b"ghost image" {
                    store.delete_one(&ghost_id).expect("delete during extraction");
                    Some("ghost-token".to_string())
                } else {
                    None
                }
            })
            .expect("backfill around delete");
        assert_eq!(gained, 0, "deleted row gained no text");
        assert!(store.lookup(&ghost.capture_id).expect("lookup").is_none());
        assert!(!dir.path().join(&ghost.path).with_extension("json").exists());
        assert!(store
            .timeline(&TimelineFilter {
                text: Some("ghost-token".to_string()),
                limit: 10,
                ..Default::default()
            })
            .expect("ghost search")
            .is_empty());

        // Rebuilding from sidecars keeps the text the index had.
        let rebuilt = CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        let kept = rebuilt
            .lookup("cap_legacy")
            .expect("lookup")
            .expect("legacy after rebuild");
        assert_eq!(kept.ocr_text.as_deref(), Some("Legacy verification code"));

        // Every delete path removes the capture's text with its row and sidecar.
        let base = 1_758_211_353_000u64;
        let day_ms = 86_400_000u64;
        let insert_text = |ts_ms: u64, image: &[u8], text: &str| {
            rebuilt
                .insert_with_text(&make(ts_ms, image), Some(text))
                .expect("insert with text")
                .record
        };
        let text_hits = |needle: &str| {
            rebuilt
                .timeline(&TimelineFilter {
                    text: Some(needle.to_string()),
                    limit: 100,
                    ..Default::default()
                })
                .expect("text query")
                .len()
        };

        // Single capture.
        rebuilt.delete_one("cap_legacy").expect("delete one");
        assert!(rebuilt.lookup("cap_legacy").expect("lookup").is_none());
        assert!(!legacy_sidecar.exists());
        assert_eq!(text_hits("Legacy verification code"), 0);

        let beta = insert_text(base, b"beta image", "beta-token");
        let alpha = insert_text(base + 3 * day_ms, b"alpha image", "alpha-token");
        let gamma = insert_text(base + 4 * day_ms, b"gamma image", "gamma-token");
        let delta = insert_text(base + 5 * day_ms, b"delta image", "delta-token");

        // Local day removes only that day's text.
        rebuilt
            .delete_local_day(&local_day(base, 0))
            .expect("delete local day");
        assert!(rebuilt.lookup(&beta.capture_id).expect("lookup").is_none());
        assert!(!dir.path().join(&beta.path).with_extension("json").exists());
        assert_eq!(text_hits("beta-token"), 0);
        assert_eq!(text_hits("alpha-token"), 1);

        // Trim removes the text of every capture it takes.
        let trimmed = rebuilt
            .trim(
                RetentionPolicy {
                    window_days: None,
                    quota_bytes: 0,
                },
                base,
            )
            .expect("trim");
        assert!(trimmed.contains(&gamma.capture_id));
        for gone in [&alpha, &gamma, &delta] {
            assert!(rebuilt.lookup(&gone.capture_id).expect("lookup").is_none());
            assert!(!dir.path().join(&gone.path).with_extension("json").exists());
        }
        assert_eq!(text_hits("gamma-token"), 0);
        assert_eq!(text_hits("alpha-token"), 0);
        assert_eq!(text_hits("delta-token"), 0);

        // Delete all takes the remaining capture's text and sidecar.
        let epsilon = insert_text(base + 6 * day_ms, b"epsilon image", "epsilon-token");
        rebuilt.delete_all().expect("delete all");
        assert!(rebuilt.lookup(&epsilon.capture_id).expect("lookup").is_none());
        assert!(!dir.path().join(&epsilon.path).with_extension("json").exists());
        assert_eq!(text_hits("epsilon-token"), 0);
        assert!(rebuilt
            .timeline(&TimelineFilter {
                limit: 100,
                ..Default::default()
            })
            .expect("empty timeline")
            .is_empty());
    }
}
