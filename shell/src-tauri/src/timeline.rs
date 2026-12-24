//! Timeline window + read-only timeline backend (RFC-0003 §4.3/§4.7).
//!
//! Backs the `?view=timeline` screen: a row listing over the existing
//! [`CaptureStore`](crate::capture_store::CaptureStore) timeline API, plus
//! on-demand, aspect-preserving PNG thumbnails returned as data URLs. The
//! window is an ordinary window (decorated, resizable, not always-on-top),
//! matching [`crate::settings::show`].

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::capture_store::{
    CaptureRecord, CaptureStore, InsertionRecord, Scope, Selection, TimelineFilter,
};

pub const TIMELINE_LABEL: &str = "timeline";

/// Rows returned when the UI does not ask for a specific page size.
pub const DEFAULT_LIMIT: u32 = 500;

/// Upper bound on the thumbnail's longest edge (defensive; keeps IPC payloads
/// from ballooning if the UI asks for a full-size render).
pub const MAX_THUMB_PX: u32 = 1024;

/// Optional filters accepted from the timeline UI. Every field is optional;
/// absent/empty values mean "do not filter".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineQuery {
    pub day: Option<String>,
    pub app: Option<String>,
    pub scope: Option<String>,
    /// Case-insensitive substring over metadata and recognized screen text
    /// (RFC-0021); absent/blank means no text filter.
    pub text: Option<String>,
    pub limit: Option<u32>,
    /// Rows to skip before this page starts. Absent means the first page, so a
    /// caller that never pages keeps the rows it always got; the window asks
    /// for the next page by sending the number of rows it already holds.
    pub offset: Option<u32>,
}

/// One timeline row: the store record trimmed to the fields the UI renders,
/// plus the on-disk image size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineRow {
    pub capture_id: String,
    pub ts_ms: u64,
    pub scope: String,
    pub app: Option<String>,
    pub window_title: Option<String>,
    pub w_px: i64,
    pub h_px: i64,
    pub scale: f64,
    pub bytes: u64,
    /// `retention == "pinned"`: the captures the trim is told to spare.
    pub pinned: bool,
    /// Where an answer written from this capture went (R8): the captured app
    /// and the path that carried the text. Absent until a ⌘⏎ lands, which is
    /// how a row can say where its answer went without inventing one.
    pub inserted: Option<InsertionRecord>,
    /// A short excerpt of the recognized screen text around the `text` match
    /// (RFC-0021), present only when the query matched `ocr_text`; metadata-only
    /// matches and queries without `text` leave it absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_match: Option<String>,
}

fn scope_from_wire(raw: &str) -> Option<Scope> {
    match raw {
        "region" => Some(Scope::Region),
        "window" => Some(Scope::Window),
        "fullscreen" => Some(Scope::Fullscreen),
        _ => None,
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}

/// Converts the wire query into a store filter. Pure so the default/cap and
/// scope-mapping rules are unit-testable.
pub fn to_filter(query: Option<TimelineQuery>) -> TimelineFilter {
    let query = query.unwrap_or_default();
    TimelineFilter {
        day: non_empty(query.day),
        app: non_empty(query.app),
        scope: query.scope.as_deref().and_then(scope_from_wire),
        text: query
            .text
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        limit: query
            .limit
            .map(|n| u64::from(n.max(1)))
            .unwrap_or(u64::from(DEFAULT_LIMIT)),
        offset: u64::from(query.offset.unwrap_or(0)),
    }
}

/// Longest excerpt `text_match` returns, counting its ellipses (RFC-0021 §5).
const TEXT_MATCH_MAX_CHARS: usize = 120;

/// Returns a ≤120-character excerpt of `text` around the first case-insensitive
/// occurrence of `needle`, with `…` marking each truncated side; `None` when
/// `needle` is blank or absent. Pure so the snippet contract is unit-testable.
pub fn match_snippet(text: &str, needle: &str) -> Option<String> {
    let needle_lower = needle.trim().to_lowercase();
    if needle_lower.is_empty() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut found: Option<(usize, usize)> = None;
    'outer: for start in 0..chars.len() {
        let mut lowered = String::new();
        for (offset, &ch) in chars[start..].iter().enumerate() {
            lowered.extend(ch.to_lowercase());
            if lowered.len() > needle_lower.len() {
                continue 'outer;
            }
            if lowered == needle_lower {
                found = Some((start, start + offset + 1));
                break 'outer;
            }
        }
    }
    let (match_start, match_end) = found?;
    if chars.len() <= TEXT_MATCH_MAX_CHARS {
        return Some(chars.into_iter().collect());
    }

    let match_len = (match_end - match_start).min(TEXT_MATCH_MAX_CHARS);
    let lead = usize::from(match_start > 0);
    let trail = usize::from(match_end < chars.len());
    let content_budget = TEXT_MATCH_MAX_CHARS.saturating_sub(lead + trail).max(1);
    let mut start;
    let mut end;
    if match_len >= content_budget {
        start = match_start;
        end = (start + content_budget).min(chars.len());
    } else {
        let context = content_budget - match_len;
        start = match_start.saturating_sub(context / 2);
        end = (start + content_budget).min(chars.len());
        if end == chars.len() && start > 0 {
            start = end.saturating_sub(content_budget);
        }
    }
    // A side that lands on the text edge needs no ellipsis; give that char back
    // to the content so the excerpt still uses the full budget.
    let freed = (lead - usize::from(start > 0)) + (trail - usize::from(end < chars.len()));
    if freed > 0 {
        if start == 0 {
            end = (end + freed).min(chars.len());
        } else if end == chars.len() {
            start = start.saturating_sub(freed);
        }
    }
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    Some(out)
}

/// Maps a store record to a row; `bytes` is the image file size, or 0 when the
/// file is missing (e.g. deleted out from under the index).
pub fn row_from_record(record: &CaptureRecord, root: &Path) -> TimelineRow {
    row_from_record_for_text(record, root, None)
}

/// Maps a store record to a row for a query whose trimmed `text` filter (if
/// any) determines whether `text_match` carries the screen-text excerpt.
pub fn row_from_record_for_text(
    record: &CaptureRecord,
    root: &Path,
    text: Option<&str>,
) -> TimelineRow {
    let bytes = fs::metadata(root.join(&record.path))
        .map(|meta| meta.len())
        .unwrap_or(0);
    let text_match = text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|needle| {
            record
                .ocr_text
                .as_deref()
                .and_then(|ocr| match_snippet(ocr, needle))
        });
    TimelineRow {
        capture_id: record.capture_id.clone(),
        ts_ms: record.ts,
        scope: record.scope.clone(),
        app: record.app.clone(),
        window_title: record.window_title.clone(),
        w_px: record.w_px,
        h_px: record.h_px,
        scale: record.scale,
        bytes,
        pinned: record.is_pinned(),
        inserted: record.insertion.clone(),
        text_match,
    }
}

/// Maps + sorts newest first (the store already orders `ts DESC`; sorting here
/// keeps the contract local to the mapping).
pub fn rows_from(records: &[CaptureRecord], root: &Path) -> Vec<TimelineRow> {
    rows_from_for_text(records, root, None)
}

/// Like `rows_from`, with the active `text` filter so matching rows carry the
/// screen-text excerpt.
pub fn rows_from_for_text(
    records: &[CaptureRecord],
    root: &Path,
    text: Option<&str>,
) -> Vec<TimelineRow> {
    let mut rows: Vec<TimelineRow> = records
        .iter()
        .map(|record| row_from_record_for_text(record, root, text))
        .collect();
    rows.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms));
    rows
}

/// Caps a requested thumbnail edge to `[1, MAX_THUMB_PX]`.
pub fn clamp_thumb_px(max_px: u32) -> u32 {
    max_px.clamp(1, MAX_THUMB_PX)
}

/// The thumbnail the timeline and the panel render: a region capture's stored
/// frame is the whole display with the selection marked (RFC-0003 §4.5), so it
/// is cropped back to the box the user dragged before it is resized. Without
/// that crop every region row would be a wall of dimmed full screenshots.
fn thumbnail_png(
    bytes: &[u8],
    selection: Option<Selection>,
    max_px: u32,
) -> Result<Vec<u8>, String> {
    let image = decode_png(bytes)?;
    let image = match selection {
        Some(selection) => crop_to_selection(image, selection),
        None => image,
    };
    resized_image_png(image, max_px)
}

fn decode_png(bytes: &[u8]) -> Result<xcap::image::DynamicImage, String> {
    xcap::image::load_from_memory(bytes).map_err(|e| format!("decode image: {e}"))
}

/// Crops to `selection`, clamped to the image; a rect entirely off the frame
/// (a rebuilt index with a stale rect) leaves the image whole rather than
/// producing an empty thumbnail.
fn crop_to_selection(
    image: xcap::image::DynamicImage,
    selection: Selection,
) -> xcap::image::DynamicImage {
    use xcap::image::GenericImageView;

    let (width, height) = image.dimensions();
    let (w, h) = (i64::from(width), i64::from(height));
    let left = selection.x.clamp(0, w);
    let top = selection.y.clamp(0, h);
    let right = (selection.x + selection.w).clamp(left, w);
    let bottom = (selection.y + selection.h).clamp(top, h);
    if right <= left || bottom <= top {
        return image;
    }
    image.crop_imm(left as u32, top as u32, (right - left) as u32, (bottom - top) as u32)
}

/// Downsizes `image` so its longest edge is at most `max_px` (never upscaling)
/// and re-encodes as PNG.
fn resized_image_png(
    image: xcap::image::DynamicImage,
    max_px: u32,
) -> Result<Vec<u8>, String> {
    use xcap::image::{imageops::FilterType, GenericImageView};

    let (width, height) = image.dimensions();
    let longest = width.max(height);
    let image = if longest > max_px {
        let scale = f64::from(max_px) / f64::from(longest);
        let w = ((f64::from(width) * scale).round() as u32).max(1);
        let h = ((f64::from(height) * scale).round() as u32).max(1);
        image.resize_exact(w, h, FilterType::Lanczos3)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    crate::capture::encode_png(rgba.as_raw(), rgba.width(), rgba.height())
        .map_err(|e| e.to_string())
}

const B64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Minimal RFC 4648 base64 (no new crates). Padding is always emitted.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(B64_ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64_ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64_ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Opens the timeline window, focusing the existing one if it is already up.
pub fn show(app: &tauri::AppHandle) {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(TIMELINE_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let built = WebviewWindowBuilder::new(
        app,
        TIMELINE_LABEL,
        WebviewUrl::App("index.html?view=timeline".into()),
    )
    .title("Ruoxi — Timeline")
    .inner_size(980.0, 760.0)
    .resizable(true)
    .decorations(true)
    .always_on_top(false)
    .transparent(false)
    .center()
    .build();

    if let Err(e) = built {
        eprintln!("ruoxi: timeline window build failed: {e}");
    }
}

#[tauri::command]
pub fn show_timeline(app: tauri::AppHandle) {
    show(&app);
}

fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))
}

#[tauri::command]
pub fn timeline_list(
    app: tauri::AppHandle,
    filter: Option<TimelineQuery>,
) -> Result<Vec<TimelineRow>, String> {
    let root = data_dir(&app)?;
    let store = CaptureStore::open(&root).map_err(|e| e.to_string())?;
    let filter = to_filter(filter);
    let text = filter.text.clone();
    let records = store
        .timeline(&filter)
        .map_err(|e| e.to_string())?;
    Ok(rows_from_for_text(&records, &root, text.as_deref()))
}

/// Directory under the data root that holds rendered thumbnails.
///
/// A capture is immutable once written (its id is a ULID and its bytes never
/// change), so a rendered thumbnail is a pure function of `(id, max_px)` and
/// can be reused forever. Without this, every timeline open re-decoded every
/// capture — 70-100 ms of the app's main thread per 3 MP frame in a release
/// build, and far more on a 6 K display.
const THUMB_CACHE_DIR: &str = "thumbnails";

/// Path of the cached thumbnail for `(capture_id, max_px)`.
pub fn thumb_cache_path(root: &Path, capture_id: &str, max_px: u32) -> Result<PathBuf, String> {
    if capture_id.is_empty()
        || !capture_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid capture id".to_string());
    }
    Ok(root
        .join(THUMB_CACHE_DIR)
        .join(format!("{capture_id}-{max_px}.png")))
}

/// Returns the PNG thumbnail for a capture, from the cache when it exists.
///
/// `bytes` is only read when the cache misses, so a warm open never touches the
/// (multi-megabyte) original. The write is atomic: a temp file in the same
/// directory, then a rename, so a killed process cannot leave a truncated PNG
/// that the next open would serve.
pub fn thumbnail_cached(
    root: &Path,
    capture_id: &str,
    bytes: &[u8],
    selection: Option<Selection>,
    max_px: u32,
) -> Result<Vec<u8>, String> {
    let max_px = clamp_thumb_px(max_px);
    let path = thumb_cache_path(root, capture_id, max_px)?;
    if let Ok(cached) = fs::read(&path) {
        if !cached.is_empty() {
            return Ok(cached);
        }
    }
    let png = thumbnail_png(bytes, selection, max_px)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("thumbnail cache dir: {e}"))?;
    }
    let tmp = path.with_extension(format!("png.tmp-{}", std::process::id()));
    fs::write(&tmp, &png).map_err(|e| format!("write thumbnail: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("install thumbnail: {e}"))?;
    Ok(png)
}

/// Reads, caches and base64-encodes one thumbnail. Blocking work by design;
/// the command that calls it runs it off the main thread.
fn thumbnail_data_url(root: &Path, capture_id: &str, max_px: u32) -> Result<String, String> {
    let max_px = clamp_thumb_px(max_px);
    let path = thumb_cache_path(root, capture_id, max_px)?;
    if let Ok(cached) = fs::read(&path) {
        if !cached.is_empty() {
            return Ok(format!("data:image/png;base64,{}", base64_encode(&cached)));
        }
    }
    let store = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let record = store
        .lookup(capture_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "capture not found".to_string())?;
    let bytes = fs::read(root.join(&record.path)).map_err(|e| format!("read capture: {e}"))?;
    let png = thumbnail_cached(root, capture_id, &bytes, record.selection, max_px)?;
    Ok(format!("data:image/png;base64,{}", base64_encode(&png)))
}

/// Async on purpose: a synchronous `#[tauri::command]` runs inline on the
/// window's IPC thread, so decoding forty captures there froze the timeline
/// window for the whole render. `spawn_blocking` moves the work to the
/// blocking pool and the window keeps painting.
#[tauri::command]
pub async fn capture_thumbnail(
    app: tauri::AppHandle,
    capture_id: String,
    max_px: u32,
) -> Result<String, String> {
    let root = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || thumbnail_data_url(&root, &capture_id, max_px))
        .await
        .map_err(|e| format!("thumbnail task failed: {e}"))?
}

/// The stored file's path, confined to the capture store.
///
/// `record.path` comes from a sidecar and `rebuild_index` reads sidecars as the
/// source of truth, so a record can name `../` or an absolute path. The viewer
/// reads full-resolution bytes, so the confinement is checked here — after
/// canonicalization, which also resolves a symlink that points out of the tree.
fn stored_image_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|e| format!("capture store: {e}"))?;
    let path =
        fs::canonicalize(root.join(rel_path)).map_err(|e| format!("read capture: {e}"))?;
    if !path.starts_with(&root) {
        return Err("capture path leaves the capture store".to_string());
    }
    Ok(path)
}

/// The MIME type of a stored capture, from the extension the store wrote it
/// with. Every capture this app makes is a PNG; the JPEG arm keeps a viewer
/// from lying about a file some other writer put in the store.
fn image_mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        _ => "image/png",
    }
}

/// The stored file behind one capture, resolved and confined to the store.
///
/// The viewer's read and its Reveal in Finder both go through this, so a record
/// whose path leaves the store is refused before any file is opened and neither
/// surface can point at a different file than the other.
fn stored_capture_path(root: &Path, capture_id: &str) -> Result<PathBuf, String> {
    let store = CaptureStore::open(root).map_err(|e| e.to_string())?;
    let record = store
        .lookup(capture_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "capture not found".to_string())?;
    stored_image_path(root, &record.path)
}

/// One capture's stored bytes as a data URL, unchanged.
///
/// The thumbnail beside this is a render — decoded, cropped back to a region's
/// selection and resampled to at most `MAX_THUMB_PX` — which is why the
/// Timeline cannot show what was captured. This reads the file the store wrote
/// and hands it over byte for byte: what the viewer displays is what
/// `capture_image.for_model` handed the model.
fn original_data_url(root: &Path, capture_id: &str) -> Result<String, String> {
    let path = stored_capture_path(root, capture_id)?;
    let bytes = fs::read(&path).map_err(|e| format!("read capture: {e}"))?;
    Ok(format!(
        "data:{};base64,{}",
        image_mime(&path),
        base64_encode(&bytes)
    ))
}

/// Hands one stored file to Finder, selected in its own folder.
///
/// The viewer's metadata row exists because a picture with no provenance is
/// hard to trust; Reveal in Finder is the same claim taken one step further —
/// the file the app shows is a file on disk, reachable without the app. The
/// path handed over is the confined one the viewer reads (`stored_capture_path`),
/// never one rebuilt from UI state.
pub fn reveal_path_in_finder(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|e| format!("reveal in finder: {e}"))?;
        if !status.success() {
            return Err(format!("reveal in finder: open exited {status}"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err("reveal in finder is macOS only".to_string())
    }
}

/// The full-resolution read the viewer opens a card with. Async and off the IPC
/// thread for the reason `capture_thumbnail` gives: a 2560 x 1080 frame is
/// several megabytes, and encoding it must not freeze the window.
#[tauri::command]
pub async fn capture_original(
    app: tauri::AppHandle,
    capture_id: String,
) -> Result<String, String> {
    let root = data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || original_data_url(&root, &capture_id))
        .await
        .map_err(|e| format!("capture task failed: {e}"))?
}

/// Reveals the stored file for one capture in Finder.
///
/// R4 of `docs/prd/zoom-a-capture.md`: the viewer says what it is showing and
/// offers the file itself. Resolving the path here — under the app's data root,
/// through the store's own record — keeps a hostile or stale record from aiming
/// Finder at anything the store does not hold.
#[tauri::command]
pub fn capture_reveal(app: tauri::AppHandle, capture_id: String) -> Result<(), String> {
    let root = data_dir(&app)?;
    let path = stored_capture_path(&root, &capture_id)?;
    reveal_path_in_finder(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(capture_id: &str, ts: u64, path: &str) -> CaptureRecord {
        CaptureRecord {
            capture_id: capture_id.to_string(),
            ts,
            day: "1970-01-01".to_string(),
            scope: "window".to_string(),
            display_id: "1".to_string(),
            app: Some("Safari".to_string()),
            window_title: Some("Docs".to_string()),
            path: path.to_string(),
            w_px: 800,
            h_px: 600,
            scale: 2.0,
            sha256: capture_id.to_string(),
            retention: "default".to_string(),
            auto: false,
            selection: None,
            target_pid: None,
            insertion: None,
            ocr_text: None,
        }
    }

    #[test]
    fn base64_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(&[0x00, 0x01, 0x02]), "AAEC");
        assert_eq!(base64_encode(&[0xFB, 0xFF, 0xBF]), "+/+/");
    }

    #[test]
    fn default_filter_is_capped_and_empty() {
        let filter = to_filter(None);
        assert_eq!(filter.day, None);
        assert_eq!(filter.app, None);
        assert_eq!(filter.scope, None);
        assert_eq!(filter.limit, u64::from(DEFAULT_LIMIT));
        assert_eq!(filter.offset, 0);
    }

    #[test]
    fn query_converts_to_filter() {
        let filter = to_filter(Some(TimelineQuery {
            day: Some("2025-09-18".to_string()),
            app: Some("Safari".to_string()),
            scope: Some("fullscreen".to_string()),
            limit: Some(25),
            ..Default::default()
        }));
        assert_eq!(filter.day.as_deref(), Some("2025-09-18"));
        assert_eq!(filter.app.as_deref(), Some("Safari"));
        assert_eq!(filter.scope, Some(Scope::Fullscreen));
        assert_eq!(filter.limit, 25);
    }

    #[test]
    fn the_query_carries_the_offset_it_was_asked_for() {
        let paged = to_filter(Some(TimelineQuery {
            limit: Some(25),
            offset: Some(1000),
            ..Default::default()
        }));
        assert_eq!(paged.limit, 25);
        assert_eq!(paged.offset, 1000, "the offset reaches the store unchanged");

        // An absent offset is the first page, which is what every caller that
        // has never heard of paging keeps getting.
        assert_eq!(
            to_filter(Some(TimelineQuery {
                limit: Some(25),
                ..Default::default()
            }))
            .offset,
            0
        );
        assert_eq!(to_filter(None).offset, 0);
    }

    #[test]
    fn empty_strings_and_unknown_scope_are_ignored() {
        let filter = to_filter(Some(TimelineQuery {
            day: Some(String::new()),
            app: None,
            scope: Some("bogus".to_string()),
            limit: Some(0),
            ..Default::default()
        }));
        assert_eq!(filter.day, None);
        assert_eq!(filter.scope, None);
        assert_eq!(filter.limit, 1, "a zero limit is floored to 1");

        assert_eq!(
            to_filter(Some(TimelineQuery {
                scope: Some("region".to_string()),
                ..Default::default()
            }))
            .scope,
            Some(Scope::Region)
        );
    }

    #[test]
    fn rows_map_fields_sort_newest_first_and_size_missing_as_zero() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::write(root.join("a.png"), vec![0u8; 17]).expect("write a");

        let records = vec![record("old", 100, "a.png"), record("new", 200, "gone.png")];
        let rows = rows_from(&records, root);

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].capture_id, "new");
        assert_eq!(rows[0].ts_ms, 200);
        assert_eq!(rows[0].bytes, 0, "missing file maps to zero bytes");
        assert_eq!(rows[1].capture_id, "old");
        assert_eq!(rows[1].bytes, 17);
        assert_eq!(rows[1].scope, "window");
        assert_eq!(rows[1].app.as_deref(), Some("Safari"));
        assert_eq!(rows[1].w_px, 800);
        assert_eq!(rows[1].h_px, 600);
        assert_eq!(rows[1].scale, 2.0);
    }

    #[test]
    fn a_row_reports_whether_its_capture_is_pinned() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let mut pinned = record("cap_pinned", 200, "pinned.png");
        pinned.retention = "pinned".to_string();

        let rows = rows_from(&[record("cap_plain", 100, "plain.png"), pinned], root);

        assert_eq!(rows[0].capture_id, "cap_pinned");
        assert!(rows[0].pinned, "a pinned retention must reach the row");
        assert_eq!(rows[1].capture_id, "cap_plain");
        assert!(!rows[1].pinned, "a default capture is not pinned");
    }

    #[test]
    fn thumb_px_is_clamped() {
        assert_eq!(clamp_thumb_px(0), 1);
        assert_eq!(clamp_thumb_px(256), 256);
        assert_eq!(clamp_thumb_px(u32::MAX), MAX_THUMB_PX);
    }

    #[test]
    fn resize_caps_longest_edge_preserving_aspect() {
        let rgba = vec![10u8; 8 * 4 * 4];
        let png = crate::capture::encode_png(&rgba, 8, 4).expect("encode");
        let out = thumbnail_png(&png, None, 4).expect("resize");
        assert_eq!(crate::capture::png_dimensions(&out), Some((4, 2)));
    }

    /// The frame `overlay::mark_selection` stores for a region capture: the
    /// whole display dimmed, the user's box left at full brightness.
    fn marked_frame_png() -> Vec<u8> {
        const DIM: [u8; 4] = [15, 22, 34, 255];
        const BRIGHT: [u8; 4] = [200, 200, 200, 255];
        let mut rgba = Vec::with_capacity(40 * 30 * 4);
        for y in 0..30u32 {
            for x in 0..40u32 {
                let inside = (5..15).contains(&x) && (5..13).contains(&y);
                rgba.extend_from_slice(if inside { &BRIGHT } else { &DIM });
            }
        }
        crate::capture::encode_png(&rgba, 40, 30).expect("encode")
    }

    #[test]
    fn region_thumbnail_shows_the_selection() {
        let frame = marked_frame_png();
        let out = thumbnail_png(&frame, Some(Selection { x: 5, y: 5, w: 10, h: 8 }), 1024)
            .expect("thumbnail");
        assert_eq!(
            crate::capture::png_dimensions(&out),
            Some((10, 8)),
            "the thumbnail is the box the user dragged, not the whole display"
        );
        let thumb = xcap::image::load_from_memory(&out)
            .expect("decode thumb")
            .to_rgba8();
        assert_eq!(
            thumb.get_pixel(0, 0),
            &xcap::image::Rgba([200, 200, 200, 255]),
            "the boxed pixels, not the dimmed field around them"
        );
    }

    #[test]
    fn resize_does_not_upscale() {
        let rgba = vec![0u8; 2 * 2 * 4];
        let png = crate::capture::encode_png(&rgba, 2, 2).expect("encode");
        let out = thumbnail_png(&png, None, 64).expect("resize");
        assert_eq!(crate::capture::png_dimensions(&out), Some((2, 2)));
    }
    #[test]
    fn cache_path_rejects_an_id_that_could_escape_the_directory() {
        let root = Path::new("/tmp/root");
        assert!(thumb_cache_path(root, "../../etc/passwd", 480).is_err());
        assert!(thumb_cache_path(root, "", 480).is_err());
        assert_eq!(
            thumb_cache_path(root, "cap_01ABC", 480).unwrap(),
            root.join("thumbnails").join("cap_01ABC-480.png")
        );
    }

    #[test]
    fn a_warm_thumbnail_comes_from_the_cache() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let frame = marked_frame_png();
        let first = thumbnail_cached(root, "cap_01AAA", &frame, None, 64).expect("first");
        // The cache answers even when the source bytes are unreadable: a warm
        // open must not touch the original capture at all.
        let second = thumbnail_cached(root, "cap_01AAA", b"not a png", None, 64)
            .expect("second from cache");
        assert_eq!(first, second);
    }

    /// R1 of `docs/prd/zoom-a-capture.md`: the viewer is handed the stored
    /// file, not a render of it, and a record that points out of the store is
    /// refused instead of read.
    #[test]
    fn capture_original_serves_the_stored_bytes_and_refuses_escape() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let store = CaptureStore::open(root).expect("store");
        let frame = marked_frame_png();
        let outcome = store
            .insert(&crate::capture_store::NewCapture {
                scope: Scope::Region,
                ts_ms: 1_700_000_000_000,
                display_id: "1".to_string(),
                app: Some("Safari".to_string()),
                window_title: Some("Docs".to_string()),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: frame.clone(),
                ext: "png".to_string(),
                auto: false,
                selection: Some(Selection { x: 5, y: 5, w: 10, h: 8 }),
                target_pid: None,
            })
            .expect("insert");

        let stored = fs::read(root.join(&outcome.record.path)).expect("read stored file");
        assert_eq!(stored, frame, "the store kept the frame whole");

        let url = original_data_url(root, &outcome.record.capture_id).expect("original");
        assert_eq!(
            url,
            format!("data:image/png;base64,{}", base64_encode(&stored)),
            "the viewer must be handed the stored bytes — not the cropped, resampled thumbnail"
        );

        // A sidecar is the source of truth (`rebuild_index` re-reads them), so a
        // record can name a file outside the store. That path must be refused.
        let outside = root.parent().expect("parent").join("escape.png");
        fs::write(&outside, b"not a capture").expect("write outside");
        fs::create_dir_all(root.join("captures/2023/11/14")).expect("sidecar dir");
        let mut hostile = record("cap_escape", 1, "../escape.png");
        hostile.day = "2023-11-14".to_string();
        fs::write(
            root.join("captures/2023/11/14/cap_escape.json"),
            serde_json::to_string(&hostile).expect("json"),
        )
        .expect("write sidecar");
        CaptureStore::rebuild_index(root).expect("rebuild");

        let refused = original_data_url(root, "cap_escape")
            .expect_err("a path outside the store must not be read");
        assert!(
            refused.contains("leaves the capture store"),
            "the refusal must name the confinement, got: {refused}"
        );
    }

    /// R4 of `docs/prd/zoom-a-capture.md`: the row the Timeline already holds is
    /// what the viewer prints beside the pixels — app, window title, scope, the
    /// capture's own instant, its pixel size, and the stored file's size in
    /// bytes. The reveal target is the same confined file the read serves.
    #[test]
    fn timeline_row_carries_what_the_viewer_shows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let store = CaptureStore::open(root).expect("store");
        let outcome = store
            .insert(&crate::capture_store::NewCapture {
                scope: Scope::Region,
                ts_ms: 1_767_000_000_000,
                display_id: "1".to_string(),
                app: Some("Preview".to_string()),
                window_title: Some("Oxidative phosphorylation".to_string()),
                w_px: 1034,
                h_px: 672,
                scale: 2.0,
                image: marked_frame_png(),
                ext: "png".to_string(),
                auto: false,
                selection: Some(Selection { x: 5, y: 5, w: 10, h: 8 }),
                target_pid: None,
            })
            .expect("insert");

        let records = store.timeline(&to_filter(None)).expect("timeline");
        let row = rows_from(&records, root).into_iter().next().expect("one row");

        assert_eq!(row.capture_id, outcome.record.capture_id);
        assert_eq!(
            row.ts_ms, 1_767_000_000_000,
            "the instant the viewer prints as local time"
        );
        assert_eq!(row.scope, "region", "the scope the viewer prints");
        assert_eq!(row.app.as_deref(), Some("Preview"));
        assert_eq!(row.window_title.as_deref(), Some("Oxidative phosphorylation"));
        assert_eq!((row.w_px, row.h_px), (1034, 672), "the pixel size the viewer prints");

        let stored_len = fs::metadata(root.join(&outcome.record.path))
            .expect("stored file")
            .len();
        assert!(stored_len > 0, "a stored capture always has bytes to show");
        assert_eq!(
            row.bytes, stored_len,
            "bytes is the size of the file on disk, not a number the viewer guesses"
        );

        assert_eq!(
            stored_capture_path(root, &row.capture_id).expect("reveal target"),
            fs::canonicalize(root.join(&outcome.record.path)).expect("canonical path"),
            "Reveal in Finder targets the same file the viewer reads"
        );
    }

    /// R8 of `docs/prd/write-the-answer-in-place.md`: the `timeline_list` wire
    /// carries the stored insertion under the exact keys the UI's `readInsertion`
    /// expects, so the proven rendering test reflects production and not just
    /// its own stub.
    #[test]
    fn timeline_row_serializes_the_recorded_insertion() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let store = CaptureStore::open(root).expect("store");
        let outcome = store
            .insert(&crate::capture_store::NewCapture {
                scope: Scope::Window,
                ts_ms: 1_767_000_000_000,
                display_id: "1".to_string(),
                app: Some("Google Chrome".to_string()),
                window_title: Some("Weekly review".to_string()),
                w_px: 1440,
                h_px: 900,
                scale: 2.0,
                image: marked_frame_png(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: Some(42),
            })
            .expect("insert");
        store
            .record_insertion(&outcome.record.capture_id, "accessibility")
            .expect("record insertion");

        let records = store.timeline(&to_filter(None)).expect("timeline");
        let row = rows_from(&records, root).into_iter().next().expect("one row");
        let wire = serde_json::to_value(&row).expect("wire json");
        assert_eq!(wire["inserted"]["target_app"], "Google Chrome");
        assert_eq!(wire["inserted"]["method"], "accessibility");
    }

    #[test]
    fn the_cache_is_scoped_by_size() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let frame = marked_frame_png();
        let small = thumbnail_cached(root, "cap_01BBB", &frame, None, 10).expect("small");
        let large = thumbnail_cached(root, "cap_01BBB", &frame, None, 20).expect("large");
        assert_eq!(crate::capture::png_dimensions(&small), Some((10, 8)));
        assert_eq!(crate::capture::png_dimensions(&large), Some((20, 15)));
        assert_ne!(small, large);
    }

    #[test]
    fn text_filter_is_trimmed_and_dropped_when_blank() {
        let filter = to_filter(Some(TimelineQuery {
            text: Some("  verification  ".to_string()),
            ..Default::default()
        }));
        assert_eq!(filter.text.as_deref(), Some("verification"));

        let blank = to_filter(Some(TimelineQuery {
            text: Some("   ".to_string()),
            ..Default::default()
        }));
        assert_eq!(blank.text, None);
        assert_eq!(to_filter(None).text, None);
    }

    #[test]
    fn match_snippet_returns_a_bounded_excerpt_around_the_first_match() {
        assert_eq!(match_snippet("Error: verification failed", "VERIF"), Some("Error: verification failed".to_string()));
        assert_eq!(match_snippet("no match here", "invoice"), None);
        assert_eq!(match_snippet("anything", "  "), None);

        let long = format!("{}verification{}", "a".repeat(200), "b".repeat(200));
        let snippet = match_snippet(&long, "verification").expect("snippet");
        assert!(snippet.chars().count() <= 120, "snippet is capped at 120 chars");
        assert!(snippet.starts_with('…') && snippet.ends_with('…'));
        assert!(snippet.to_lowercase().contains("verification"));

        let tail = match_snippet(&format!("{} invoice", "x".repeat(200)), "invoice")
            .expect("tail snippet");
        assert!(tail.chars().count() <= 120);
        assert!(tail.ends_with(" invoice"), "the match at the tail is kept whole");

        let record = {
            let mut r = record("cap_ocr", 10, "a.png");
            r.ocr_text = Some("ERROR: verification token expired".to_string());
            r
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let row = row_from_record_for_text(&record, dir.path(), Some("verification"));
        assert_eq!(row.text_match.as_deref(), Some("ERROR: verification token expired"));
        let metadata_only = row_from_record_for_text(&record, dir.path(), Some("cap_ocr"));
        assert_eq!(metadata_only.text_match, None, "metadata-only matches carry no excerpt");
    }
}
