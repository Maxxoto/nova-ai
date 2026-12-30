//! Screen capture scopes (W3, macOS): fullscreen display-under-cursor,
//! frontmost window excluding our own chrome, region via the system picker
//! (RFC-0003 §4.1–4.2). Geometry is captured at physical pixels; the store
//! keeps logical dimensions plus scale factor.

use crate::capture_store::{CaptureStore, InsertOutcome, NewCapture, Scope, Selection};

#[derive(Debug)]
pub enum CaptureError {
    Xcap(xcap::XCapError),
    Io(std::io::Error),
    Png(String),
    Cancelled,
    NoTarget,
    Unsupported,
    /// The capture switch is on, so no bitmap was taken (RFC-0017).
    Paused,
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::Xcap(e) => write!(f, "capture: {e}"),
            CaptureError::Io(e) => write!(f, "io: {e}"),
            CaptureError::Png(e) => write!(f, "png: {e}"),
            CaptureError::Cancelled => write!(f, "capture cancelled"),
            CaptureError::NoTarget => write!(f, "no capturable target"),
            CaptureError::Unsupported => write!(f, "unsupported on this platform"),
            CaptureError::Paused => write!(f, "{PAUSED_WORDS}"),
        }
    }
}

impl std::error::Error for CaptureError {}

impl From<xcap::XCapError> for CaptureError {
    fn from(e: xcap::XCapError) -> Self {
        CaptureError::Xcap(e)
    }
}

impl From<std::io::Error> for CaptureError {
    fn from(e: std::io::Error) -> Self {
        CaptureError::Io(e)
    }
}

/// The gate is a leaf submodule so its private field is visible only inside it:
/// `mod mac` and `mod tests` in this file cannot mint an [`Admitted`] token,
/// and `admit` is the only producer anywhere in the crate (RFC-0017 §4.2).
mod gate {
    /// What the app says when the capture switch refuses a gesture (RFC-0017 §3):
    /// one spelling, so the tray, the note and the tests cannot drift into three
    /// different sentences for the same state.
    pub const PAUSED_WORDS: &str = "captures are paused";

    /// The one gate between a gesture and a bitmap (RFC-0017 §4.2).
    ///
    /// The token is zero-sized with a private field, so [`admit`] is the only place
    /// it is built and a capture route cannot be written without asking the switch.
    /// It is created at the gesture that needs it and never stored: a token held
    /// across a flip would be a capture taken under a state the person has left.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Admitted(());

    /// Why a gesture was refused. There is one reason today, and it is the switch.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CaptureRefusal {
        Paused,
    }

    impl CaptureRefusal {
        /// The words the person reads, identical wherever the refusal is shown.
        pub fn words(self) -> &'static str {
            match self {
                CaptureRefusal::Paused => PAUSED_WORDS,
            }
        }
    }

    impl std::fmt::Display for CaptureRefusal {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.words())
        }
    }

    impl std::error::Error for CaptureRefusal {}

    /// Reads the switch now, at the gesture, never at app start: a snapshot taken
    /// once would keep capturing after the person paused, which is the defect this
    /// gate removes.
    #[must_use = "a refused gesture must not fall through to a capture"]
    pub fn admit(settings: &crate::settings::Settings) -> Result<Admitted, CaptureRefusal> {
        if settings.pause_captures {
            Err(CaptureRefusal::Paused)
        } else {
            Ok(Admitted(()))
        }
    }
}

pub use gate::{admit, Admitted, CaptureRefusal, PAUSED_WORDS};

impl From<CaptureRefusal> for CaptureError {
    fn from(refusal: CaptureRefusal) -> Self {
        match refusal {
            CaptureRefusal::Paused => CaptureError::Paused,
        }
    }
}

#[derive(Debug)]
pub struct Captured {
    pub scope: Scope,
    pub png: Vec<u8>,
    pub w_px: u32,
    pub h_px: u32,
    pub scale: f32,
    pub app: Option<String>,
    pub title: Option<String>,
    pub display_id: Option<u32>,
    /// Logical top-left anchor for the panel's "near" placement. For monitor,
    /// window and overlay frames this is the stored frame's CG global top-left
    /// logical origin, with the boxed selection stored beside it as the anchor
    /// offset; the system picker never reports its rect, so that path stores
    /// the cursor at return time instead. `(0, 0)` means unknown and the panel
    /// falls back to centred.
    pub origin_x: f64,
    pub origin_y: f64,
    /// The box the user dragged, when this path knew it. `None` for window and
    /// fullscreen captures and for the system picker, which never reports its
    /// rect; a region capture from the overlay always has it.
    pub selection: Option<Selection>,
    /// The process id of the window behind this capture. Only the window path
    /// knows it; region, fullscreen and the system picker leave it `None`
    /// rather than guessing at insert time.
    pub target_pid: Option<u32>,
}

pub struct WindowMeta {
    pub pid: u32,
    pub app: String,
    pub title: String,
    pub minimized: bool,
    pub focused: bool,
    /// Window bounds in CG global top-left logical points: `x`/`y` from
    /// `kCGWindowBounds`, matching the display and selection coordinate space.
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// macOS window layer (`kCGWindowLayer`): 0 is a normal application
    /// window; higher layers are menu-bar extras, panels and OS overlays.
    /// Only the macOS window list reads this; non-macOS builds have no window
    /// list to offer.
    pub layer: i32,
}

fn is_system_app(app: &str) -> bool {
    matches!(
        app,
        "" | "Window Server"
            | "WindowServer"
            | "Dock"
            | "SystemUIServer"
            | "ControlCenter"
            | "Control Center"
            | "Notification Center"
            | "WindowManager"
    )
}

/// Minimum height in logical points of an eligible layer-0 candidate. A
/// 32-point auxiliary title strip is not a content window; 64 points accepts
/// every normal content window while skipping the strip QA issue #296 saw.
/// `xcap::Window::height()` reads `kCGWindowBounds` in Quartz global display
/// points, so this is a point threshold, not a backing-pixel one.
const MIN_APP_WINDOW_HEIGHT: u32 = 64;

/// Index of the frontmost capturable window: the focused one when it is not
/// ours, else the first candidate in z-order. Minimized, zero-size, system,
/// non-normal-layer, untitled, sub-64-point and own-process windows are never
/// eligible.
fn eligible_window(w: &WindowMeta, own_pid: u32) -> bool {
    !w.minimized
        && w.w > 0
        && w.h >= MIN_APP_WINDOW_HEIGHT
        && !w.title.trim().is_empty()
        && w.pid != own_pid
        && w.layer == 0
        && !is_system_app(&w.app)
}

pub fn frontmost_candidate(windows: &[WindowMeta], own_pid: u32) -> Option<usize> {
    windows
        .iter()
        .enumerate()
        .find(|(_, w)| w.focused && eligible_window(w, own_pid))
        .or_else(|| windows.iter().enumerate().find(|(_, w)| eligible_window(w, own_pid)))
        .map(|(i, _)| i)
}

fn context_of(window: &WindowMeta) -> (Option<String>, Option<String>) {
    let app = window.app.trim();
    let title = window.title.trim();
    (
        (!app.is_empty()).then(|| app.to_string()),
        (!title.is_empty()).then(|| title.to_string()),
    )
}

pub fn region_context_for(
    windows: &[WindowMeta],
    own_pid: u32,
) -> (Option<String>, Option<String>) {
    frontmost_candidate(windows, own_pid)
        .map(|index| context_of(&windows[index]))
        .unwrap_or((None, None))
}

/// The app and window title under a committed selection `rect` `(x, y, w, h)`
/// in CG global top-left logical points: the frontmost eligible window whose
/// bounds contain the box's centre, else the eligible window with the largest
/// overlap. This names the background window the person actually boxed instead
/// of whatever happened to be frontmost when the overlay opened.
pub fn region_context_in_rect(
    windows: &[WindowMeta],
    own_pid: u32,
    rect: (f64, f64, f64, f64),
) -> (Option<String>, Option<String>) {
    let (x, y, w, h) = rect;
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0
    {
        return (None, None);
    }
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let mut centered: Option<usize> = None;
    let mut overlapping: Option<(usize, f64)> = None;
    for (index, window) in windows.iter().enumerate() {
        if !eligible_window(window, own_pid) {
            continue;
        }
        let left = f64::from(window.x);
        let top = f64::from(window.y);
        let right = left + f64::from(window.w);
        let bottom = top + f64::from(window.h);
        if centered.is_none() && cx >= left && cx < right && cy >= top && cy < bottom {
            centered = Some(index);
        }
        let overlap_w = (x + w).min(right) - x.max(left);
        let overlap_h = (y + h).min(bottom) - y.max(top);
        let area = overlap_w.max(0.0) * overlap_h.max(0.0);
        if area > 0.0 && overlapping.map_or(true, |(_, best)| area > best) {
            overlapping = Some((index, area));
        }
    }
    let index = centered.or(overlapping.map(|(index, _)| index));
    index
        .map(|index| context_of(&windows[index]))
        .unwrap_or((None, None))
}

/// The app and window title beside a region capture, read from the screen as
/// the picker opens: the timeline can then name and filter a region like a
/// window capture, and the record no longer says the app was unknown.
pub fn region_window_context(own_pid: u32) -> (Option<String>, Option<String>) {
    region_context_for(&windows().unwrap_or_default(), own_pid)
}

pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, CaptureError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| CaptureError::Png(e.to_string()))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| CaptureError::Png(e.to_string()))?;
    drop(writer);
    Ok(out)
}

/// Reads the IHDR chunk: width/height are the two big-endian u32 fields after
/// the 8-byte signature, 4-byte length, and `IHDR` tag.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" || !bytes.starts_with(&[0x89, b'P', b'N', b'G'])
    {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The one save seam used by every live capture path (RFC-0021): extracts
/// on-device screen text from the frame and stores it with the capture. An
/// extraction that finds nothing or fails stores no text and never fails the
/// capture.
pub fn store_captured(
    store: &CaptureStore,
    captured: Captured,
) -> crate::capture_store::Result<InsertOutcome> {
    let text = crate::capture_text::extract_text(&captured.png);
    let new = to_new_capture(captured);
    store.insert_with_text(&new, text.as_deref())
}

pub fn to_new_capture(cap: Captured) -> NewCapture {
    NewCapture {
        scope: cap.scope,
        ts_ms: now_ms(),
        display_id: cap
            .display_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "unknown".to_string()),
        app: cap.app,
        window_title: cap.title,
        w_px: cap.w_px as i64,
        h_px: cap.h_px as i64,
        scale: cap.scale as f64,
        image: cap.png,
        ext: "png".to_string(),
        auto: false,
        selection: cap.selection,
        target_pid: cap.target_pid,
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Admitted, Captured, CaptureError, WindowMeta};
    use crate::capture_store::Scope;
    use std::collections::HashMap;
    use xcap::{Monitor, Window};

    /// macOS window layer by `kCGWindowNumber`, read once per window list so
    /// the picker never calls the window server per window. A layer we could
    /// not read is left absent and treated as ineligible, never as layer 0.
    fn window_layers() -> HashMap<u32, i32> {
        use core_foundation::array::CFArray;
        use core_foundation::base::{CFType, TCFType};
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::number::CFNumber;
        use core_foundation::string::CFString;
        use core_graphics::window::{
            CGWindowListCopyWindowInfo, kCGNullWindowID, kCGWindowListExcludeDesktopElements,
            kCGWindowListOptionOnScreenOnly,
        };

        let mut layers = HashMap::new();
        // The on-screen-only scope matches what the picker can actually see:
        // an xcap window this snapshot misses (another Space, or one that
        // appeared between the two calls) has no layer entry and stays at -1,
        // which fails closed as ineligible rather than trusting a stale layer.
        let array_ref = unsafe {
            CGWindowListCopyWindowInfo(
                kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
                kCGNullWindowID,
            )
        };
        if array_ref.is_null() {
            return layers;
        }
        // Typed from the start: every element is a window-info dictionary, so
        // no per-item raw cast or unsafe wrap is needed.
        let array: CFArray<CFDictionary<CFString, CFType>> =
            unsafe { TCFType::wrap_under_create_rule(array_ref) };
        let id_key = CFString::new("kCGWindowNumber");
        let layer_key = CFString::new("kCGWindowLayer");
        for dict in array.iter() {
            let id = dict
                .find(&id_key)
                .and_then(|value| value.downcast::<CFNumber>())
                .and_then(|number| number.to_i32());
            let layer = dict
                .find(&layer_key)
                .and_then(|value| value.downcast::<CFNumber>())
                .and_then(|number| number.to_i32());
            if let (Some(id), Some(layer)) = (id, layer) {
                if id >= 0 {
                    layers.insert(id as u32, layer);
                }
            }
        }
        layers
    }

    /// One `xcap` window as the rules and the picker read it. A field the
    /// window server would not answer keeps the safe default: an unnamed window
    /// is not a meeting and is not a capture target, and a window whose layer
    /// could not be read is not a normal application window.
    fn meta_of(window: &Window, layers: &HashMap<u32, i32>) -> WindowMeta {
        let layer = window
            .id()
            .ok()
            .and_then(|id| layers.get(&id).copied())
            .unwrap_or(-1);
        WindowMeta {
            pid: window.pid().unwrap_or(0),
            app: window.app_name().unwrap_or_default(),
            title: window.title().unwrap_or_default(),
            minimized: window.is_minimized().unwrap_or(true),
            focused: window.is_focused().unwrap_or(false),
            x: window.x().unwrap_or(0),
            y: window.y().unwrap_or(0),
            w: window.width().unwrap_or(0),
            h: window.height().unwrap_or(0),
            layer,
        }
    }

    /// Cursor position in the global display coordinate space (logical points,
    /// top-left origin) — shared with the region overlay.
    pub(crate) fn cursor_point() -> (i32, i32) {
        use core_graphics::event::CGEvent;
        use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
        let src = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
        let point = match src {
            Ok(src) => CGEvent::new(src).map(|e| e.location()).unwrap_or_default(),
            Err(_) => Default::default(),
        };
        (point.x as i32, point.y as i32)
    }

    fn encode_monitor_image(
        image: xcap::image::RgbaImage,
        scope: Scope,
        app: Option<String>,
        title: Option<String>,
        display_id: Option<u32>,
        scale: f32,
    ) -> Result<Captured, CaptureError> {
        let (w, h) = (image.width(), image.height());
        let png = super::encode_png(image.as_raw(), w, h)?;
        Ok(Captured {
            scope,
            png,
            w_px: w,
            h_px: h,
            scale,
            app,
            title,
            display_id,
            // Callers overwrite the origin with the path's real screen rect.
            origin_x: 0.0,
            origin_y: 0.0,
            selection: None,
            // Only the window path learns a pid; it sets this after the encode.
            target_pid: None,
        })
    }

    pub fn capture_fullscreen(
        _admitted: &Admitted,
        preferred_display_id: Option<u32>,
    ) -> Result<Captured, CaptureError> {
        let monitor = preferred_display_id
            .and_then(|id| {
                Monitor::all()
                    .ok()?
                    .into_iter()
                    .find(|m| m.id().ok() == Some(id))
            })
            .or_else(|| {
                let (x, y) = cursor_point();
                Monitor::from_point(x, y).ok()
            })
            .ok_or(CaptureError::NoTarget)?;
        let scale = monitor.scale_factor().unwrap_or(1.0);
        let display_id = monitor.id().ok();
        let image = monitor.capture_image()?;
        let mut captured =
            encode_monitor_image(image, Scope::Fullscreen, None, None, display_id, scale)?;
        // The screen path's rect is the display itself: CGDisplayBounds
        // origin, already logical top-left points.
        captured.origin_x = monitor.x().unwrap_or(0) as f64;
        captured.origin_y = monitor.y().unwrap_or(0) as f64;
        Ok(captured)
    }

    pub fn capture_window(_admitted: &Admitted, own_pid: u32) -> Result<Captured, CaptureError> {
        let windows = Window::all()?;
        let layers = window_layers();
        let metas: Vec<WindowMeta> = windows
            .iter()
            .map(|window| meta_of(window, &layers))
            .collect();
        let idx = super::frontmost_candidate(&metas, own_pid).ok_or(CaptureError::NoTarget)?;
        let window = &windows[idx];
        let image = window.capture_image()?;
        let scale = window
            .current_monitor()
            .and_then(|m| m.scale_factor())
            .unwrap_or(1.0);
        let display_id = window.current_monitor().ok().and_then(|m| m.id().ok());
        let mut captured = encode_monitor_image(
            image,
            Scope::Window,
            Some(metas[idx].app.clone()),
            Some(metas[idx].title.clone()),
            display_id,
            scale,
        )?;
        // The window path's rect is the frontmost window: its kCGWindowBounds
        // origin, already logical top-left points.
        captured.origin_x = window.x().unwrap_or(0) as f64;
        captured.origin_y = window.y().unwrap_or(0) as f64;
        // `xcap` reports 0 when it cannot read the pid; that is not an address,
        // so the record says it does not know one instead of naming pid 0.
        captured.target_pid = Some(metas[idx].pid).filter(|pid| *pid != 0);
        Ok(captured)
    }

    pub fn capture_region_interactive(_admitted: &Admitted) -> Result<Captured, CaptureError> {
        use std::process::Command;
        let path = std::env::temp_dir().join(format!(
            "ruoxi-region-{}.png",
            ulid::Ulid::generate()
        ));
        // Snapshot the window before the picker takes focus, the same moment
        // the overlay path reads the screen, so both region routes name the
        // app the person came from even when focus changes during the pick.
        let (app, title) = super::region_window_context(std::process::id());
        let status = Command::new("/usr/sbin/screencapture")
            .arg("-i")
            .arg("-x")
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err(CaptureError::Cancelled);
        }
        let png = std::fs::read(&path)?;
        let _ = std::fs::remove_file(&path);
        let (w, h) = super::png_dimensions(&png).ok_or(CaptureError::NoTarget)?;
        let (x, y) = cursor_point();
        let monitor = Monitor::from_point(x, y).ok();
        Ok(Captured {
            scope: Scope::Region,
            png,
            w_px: w,
            h_px: h,
            scale: monitor
                .as_ref()
                .and_then(|m| m.scale_factor().ok())
                .unwrap_or(1.0),
            app,
            title,
            display_id: monitor.and_then(|m| m.id().ok()),
            // The system picker never reports the rect it grabbed; the cursor
            // at return time (the drag's release point) is the nearest anchor
            // to the selection, so the panel still lands beside what was
            // boxed rather than falling back to centred.
            origin_x: x as f64,
            origin_y: y as f64,
            selection: None,
            target_pid: None,
        })
    }

    /// Every window on screen, in z-order: what the meeting rules read on each
    /// poll. Listing titles needs the same Screen Recording permission capture
    /// does, so a refusal is reported once by the caller, not every tick.
    pub fn windows() -> Result<Vec<WindowMeta>, CaptureError> {
        let windows = Window::all()?;
        let layers = window_layers();
        Ok(windows
            .iter()
            .map(|window| meta_of(window, &layers))
            .collect())
    }
}

#[cfg(target_os = "macos")]
pub use mac::{capture_fullscreen, capture_region_interactive, capture_window, windows};

#[cfg(target_os = "macos")]
pub(crate) use mac::cursor_point;

/// The other platforms have no window list to offer: the rules never match, so
/// nothing is ever offered for a meeting that cannot be seen.
#[cfg(not(target_os = "macos"))]
pub fn windows() -> Result<Vec<WindowMeta>, CaptureError> {
    Ok(Vec::new())
}

#[cfg(not(target_os = "macos"))]
pub fn capture_fullscreen(
    _admitted: &Admitted,
    _preferred_display_id: Option<u32>,
) -> Result<Captured, CaptureError> {
    Err(CaptureError::Unsupported)
}

#[cfg(not(target_os = "macos"))]
pub fn capture_window(_admitted: &Admitted, _own_pid: u32) -> Result<Captured, CaptureError> {
    Err(CaptureError::Unsupported)
}

#[cfg(not(target_os = "macos"))]
pub fn capture_region_interactive(_admitted: &Admitted) -> Result<Captured, CaptureError> {
    Err(CaptureError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(pid: u32, app: &str, minimized: bool, focused: bool, w: u32, h: u32) -> WindowMeta {
        WindowMeta {
            pid,
            app: app.to_string(),
            title: format!("{app} window"),
            minimized,
            focused,
            x: 0,
            y: 0,
            w,
            h,
            layer: 0,
        }
    }

    #[test]
    fn a_window_capture_keeps_the_pid_it_came_from() {
        fn captured(target_pid: Option<u32>, app: Option<&str>) -> Captured {
            Captured {
                scope: Scope::Window,
                png: b"not really a png".to_vec(),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                app: app.map(|a| a.to_string()),
                title: app.map(|a| format!("{a} window")),
                display_id: Some(1),
                origin_x: 0.0,
                origin_y: 0.0,
                selection: None,
                target_pid,
            }
        }

        // The window path is the one path that knows which application the
        // capture came from, so it is the one that can carry an address.
        let from_window = to_new_capture(captured(Some(4242), Some("Terminal")));
        assert_eq!(from_window.target_pid, Some(4242));
        assert_eq!(from_window.app.as_deref(), Some("Terminal"));

        // A region or fullscreen frame has no single window behind it, and the
        // record says so rather than naming the frontmost app at insert time.
        assert_eq!(to_new_capture(captured(None, None)).target_pid, None);
    }

    #[test]
    fn region_context_names_the_frontmost_window_behind_our_own() {
        let mut overlay = meta(1, "Ruoxi", false, true, 1512, 982);
        overlay.title = "Ruoxi region".to_string();
        let mut document = meta(20, "Preview", false, false, 900, 700);
        document.title = "Oxidative phosphorylation".to_string();

        // Our overlay is focused and owns a normal window, but a region capture
        // still names the work the person boxed from — never our own chrome.
        assert_eq!(
            region_context_for(&[overlay, document], 1),
            (
                Some("Preview".to_string()),
                Some("Oxidative phosphorylation".to_string())
            ),
            "a region capture names the app and window behind the overlay"
        );
        assert_eq!(region_context_for(&[], 1), (None, None));
    }

    #[test]
    fn region_context_in_rect_names_the_window_boxed_over_a_background_one() {
        let terminal = meta(10, "Terminal", false, true, 400, 400);
        let mut preview = meta(20, "Preview", false, false, 900, 700);
        preview.x = 500;
        preview.y = 100;
        preview.title = "Oxidative phosphorylation".to_string();

        // A box that misses every eligible window names none rather than
        // borrowing the frontmost app.
        assert_eq!(
            region_context_in_rect(std::slice::from_ref(&preview), 1, (0.0, 0.0, 50.0, 50.0)),
            (None, None)
        );
        // Terminal is focused and first in z-order, but the person boxed the
        // Preview window behind it: the committed rect decides, not focus.
        assert_eq!(
            region_context_in_rect(&[terminal, preview], 1, (620.0, 200.0, 120.0, 80.0)),
            (
                Some("Preview".to_string()),
                Some("Oxidative phosphorylation".to_string())
            ),
            "a box over a background window names the window under the box"
        );
    }

    #[test]
    fn focused_foreign_window_wins() {
        let windows = vec![
            meta(10, "Safari", false, false, 800, 600),
            meta(20, "Terminal", false, true, 600, 400),
        ];
        assert_eq!(frontmost_candidate(&windows, 1), Some(1));
    }

    #[test]
    fn own_focused_window_is_skipped() {
        let windows = vec![
            meta(1, "nova-shell", false, true, 400, 300),
            meta(30, "Mail", false, false, 900, 700),
        ];
        assert_eq!(frontmost_candidate(&windows, 1), Some(1));
    }

    #[test]
    fn system_and_minimized_windows_are_ineligible() {
        let windows = vec![
            meta(2, "Dock", false, false, 1920, 1080),
            meta(3, "Safari", true, false, 800, 600),
            meta(4, "", false, false, 100, 100),
            meta(5, "Notes", false, false, 0, 400),
            meta(6, "Mail", false, false, 500, 500),
        ];
        assert_eq!(frontmost_candidate(&windows, 1), Some(4));
    }

    #[test]
    fn overlay_windows_are_not_candidate_windows() {
        let normal = |pid, app: &str, focused| WindowMeta {
            layer: 0,
            ..meta(pid, app, false, focused, 800, 600)
        };
        let overlay = |pid, app: &str, layer: i32, focused| WindowMeta {
            layer,
            ..meta(pid, app, false, focused, 1920, 1080)
        };

        // A Control Center menu-bar overlay sits above the focused TextEdit
        // window in z-order but is not a normal application window.
        let windows = vec![
            overlay(10, "Control Center", 25, true),
            overlay(11, "Notification Center", 25, false),
            overlay(12, "Wallpaper", 1, false),
            normal(20, "TextEdit", true),
            overlay(13, "Dock", 20, false),
        ];
        assert_eq!(frontmost_candidate(&windows, 1), Some(3));

        // With only OS chrome and overlays on screen there is no candidate at
        // all, so the tray stays Waiting instead of naming OS chrome.
        let overlays_only = vec![
            overlay(30, "Control Center", 25, true),
            overlay(31, "Notification Center", 25, false),
            overlay(32, "Window Server", 0, true),
            overlay(33, "ControlCenter", 25, true),
            overlay(34, "Safari", 3, true),
            // `meta_of` leaves the layer at -1 when the window server did
            // not answer; an unread layer is never a normal window.
            overlay(35, "Unknown", -1, true),
        ];
        assert_eq!(frontmost_candidate(&overlays_only, 1), None);
    }

    #[test]
    fn auxiliary_layer0_windows_are_not_candidates() {
        let window = |pid, title: &str, focused, h| WindowMeta {
            pid,
            app: "Orca".to_string(),
            title: title.to_string(),
            minimized: false,
            focused,
            x: 0,
            y: 0,
            w: 1512,
            h,
            layer: 0,
        };

        // QA #296: the app's untitled 1512x32 layer-0 strip sits ahead of its
        // titled 1512x949 content window in z-order and must never win.
        let windows = vec![
            window(40, "", false, 32),
            window(41, "Document", false, 949),
        ];
        assert_eq!(
            frontmost_candidate(&windows, 1),
            Some(1),
            "an untitled layer-0 auxiliary strip is skipped for the content window"
        );

        // A list of only auxiliary windows — untitled, blank-titled or shorter
        // than 64 points — yields no candidate rather than a blank strip.
        let auxiliary_only = vec![
            window(40, "", false, 32),
            window(42, "Thin strip", true, 32),
            window(43, "   ", false, 800),
            window(44, "Short window", false, 63),
        ];
        assert_eq!(frontmost_candidate(&auxiliary_only, 1), None);

        // 64 logical points is the inclusive boundary for a titled window.
        let boundary = vec![window(45, "Panel", false, 64)];
        assert_eq!(frontmost_candidate(&boundary, 1), Some(0));
    }

    #[test]
    fn off_space_window_with_unread_layer_is_not_a_candidate() {
        // window_layers() snapshots on-screen windows only, so a window on a
        // hidden Space (or racing the snapshot) reads layer -1 and fails
        // closed: it cannot win even when the window server calls it focused.
        let off_space = WindowMeta {
            layer: -1,
            ..meta(50, "Notes", false, true, 900, 700)
        };
        let on_screen = WindowMeta {
            layer: 0,
            ..meta(51, "Safari", false, false, 800, 600)
        };
        assert_eq!(frontmost_candidate(&[off_space, on_screen], 1), Some(1));
    }

    #[test]
    fn empty_list_has_no_candidate() {
        assert_eq!(frontmost_candidate(&[], 1), None);
    }

    #[test]
    fn png_roundtrip_dimensions() {
        let rgba = vec![255u8; 2 * 3 * 4];
        let png = encode_png(&rgba, 2, 3).expect("encode");
        assert_eq!(png_dimensions(&png), Some((2, 3)));
        assert!(png.len() > 8);
    }

    #[test]
    fn garbage_is_not_a_png() {
        assert_eq!(png_dimensions(b"not a png at all........"), None);
    }

    #[test]
    fn a_paused_switch_admits_no_capture() {
        let unpaused = crate::settings::Settings::default();
        assert!(admit(&unpaused).is_ok(), "an unpaused switch admits the gesture");
        let paused = crate::settings::Settings {
            pause_captures: true,
            ..Default::default()
        };
        assert_eq!(admit(&paused), Err(CaptureRefusal::Paused));
        assert_eq!(CaptureRefusal::Paused.words(), PAUSED_WORDS);
    }

    /// The private field is only private to its own module, so the gate is a
    /// leaf submodule: nothing in `capture.rs` outside `mod gate` may mint
    /// `Admitted`, or `mod mac` and `mod tests` could bypass the switch.
    #[test]
    fn admitted_is_only_built_inside_the_gate_leaf() {
        let source = include_str!("capture.rs");
        let production = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        let open = production
            .find("mod gate {")
            .expect("the gate must be its own leaf submodule");
        let close = production[open..]
            .find("\n}\n")
            .map(|i| open + i + 3)
            .expect("the gate module must close at column zero");
        let gate = &production[open..close];
        let outside = format!("{}{}", &production[..open], &production[close..]);
        assert!(
            gate.contains("pub struct Admitted(());") && gate.contains("Ok(Admitted(()))"),
            "the token and its one producer live in the gate leaf"
        );
        assert!(
            !outside.contains("Admitted(()"),
            "no code outside the gate leaf may mint Admitted"
        );
    }

    struct Function<'a> {
        name: &'a str,
        signature: &'a str,
        body: &'a str,
        start: usize,
        end: usize,
    }

    /// The name a `fn` line declares, after the visibility and modifiers.
    fn declaration(line: &str) -> Option<&str> {
        let mut rest = line.trim_start();
        for prefix in ["pub(crate) ", "pub(super) ", "pub ", "async ", "unsafe ", "const "] {
            if let Some(r) = rest.strip_prefix(prefix) {
                rest = r;
            }
        }
        let rest = rest.strip_prefix("fn ")?;
        let name = &rest[..rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len())];
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    /// If a comment or string/char literal starts at `start`, the byte just
    /// past it; `None` for ordinary code (including a lifetime's `'`). Both the
    /// brace walker and the code mask consume this one scanner so they cannot
    /// disagree about where a literal ends.
    fn non_code_end(source: &str, start: usize) -> Option<usize> {
        let bytes = source.as_bytes();
        if bytes[start] == b'/' && bytes.get(start + 1) == Some(&b'/') {
            let mut i = start + 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            return Some(i);
        }
        if bytes[start] == b'/' && bytes.get(start + 1) == Some(&b'*') {
            let mut i = start + 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            return Some(i.min(bytes.len()));
        }
        // Raw string: `r"..."`, `r#"..."#`, and the `br`/`cr` forms.
        let raw_at = if bytes[start] == b'r' {
            Some(start + 1)
        } else if matches!(bytes[start], b'b' | b'c') && bytes.get(start + 1) == Some(&b'r') {
            Some(start + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_at {
            let mut hashes = 0usize;
            while bytes.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if bytes.get(j) == Some(&b'"') {
                let mut i = j + 1;
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        let mut tail = i + 1;
                        let mut seen = 0usize;
                        while seen < hashes && bytes.get(tail) == Some(&b'#') {
                            seen += 1;
                            tail += 1;
                        }
                        if seen == hashes {
                            return Some(tail);
                        }
                    }
                    i += 1;
                }
                return Some(bytes.len());
            }
        }
        if bytes[start] == b'"' {
            let mut i = start + 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    return Some(i + 1);
                }
                i += 1;
            }
            return Some(bytes.len());
        }
        if bytes[start] == b'\'' {
            // A lifetime (`'a`, `'static`) is not a char literal.
            let mut after = source[start + 1..].chars();
            let char_like = match after.next() {
                Some('\\') => true,
                Some(_) => after.next() == Some('\''),
                None => false,
            };
            if !char_like {
                return None;
            }
            let mut i = start + 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\'' {
                    return Some(i + 1);
                }
                i += 1;
            }
            return Some(bytes.len());
        }
        None
    }

    /// End of a body starting at its opening `{`, skipping comments, string
    /// and char literals, and raw strings so a brace there cannot truncate
    /// the span and hide a later producer.
    fn body_end(source: &str, open: usize) -> Option<usize> {
        let bytes = source.as_bytes();
        let mut i = open;
        let mut depth = 0usize;
        while i < bytes.len() {
            if let Some(next) = non_code_end(source, i) {
                i = next;
                continue;
            }
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// Byte positions that are Rust code: comments and string/char literals
    /// are `false`, so a guard never mistakes prose or data for an attribute.
    fn code_mask(source: &str) -> Vec<bool> {
        let bytes = source.as_bytes();
        let mut code = vec![true; bytes.len()];
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some(end) = non_code_end(source, i) {
                code[i..end.min(bytes.len())].fill(false);
                i = end;
                continue;
            }
            i += 1;
        }
        code
    }

    /// Production source with every `#[cfg(test)]` item removed, so test
    /// helpers and `mod tests` never count as capture producers. Only a real
    /// attribute in code is stripped; the same text in a comment or a string
    /// is left alone so a stray mention cannot hide live code. Only the exact
    /// `#[cfg(test)]` spelling is matched: `#[cfg(all(test, ...))]` stays in
    /// the production copy and trips the guard loudly, never hides code.
    fn without_cfg_test(source: &str) -> String {
        let code = code_mask(source);
        let mut kept = String::new();
        let mut at = 0usize;
        while let Some(rel) = source[at..].find("#[cfg(test)]") {
            let start = at + rel;
            let end = start + "#[cfg(test)]".len();
            if !code.get(start).copied().unwrap_or(false) {
                kept.push_str(&source[at..end]);
                at = end;
                continue;
            }
            kept.push_str(&source[at..start]);
            let mut open = None;
            let mut semi = None;
            let mut depth = 0usize;
            let mut j = end;
            while j < source.len() {
                if code[j] {
                    match source.as_bytes()[j] {
                        b'(' | b'[' => depth += 1,
                        b')' | b']' => depth = depth.saturating_sub(1),
                        b'{' if depth == 0 => {
                            open = Some(j);
                            break;
                        }
                        b';' if depth == 0 => {
                            semi = Some(j);
                            break;
                        }
                        _ => {}
                    }
                }
                j += 1;
            }
            match (open, semi) {
                (Some(o), _) => at = body_end(source, o).unwrap_or(source.len()),
                (None, Some(s)) => at = s + 1,
                (None, None) => at = source.len(),
            }
        }
        kept.push_str(&source[at..]);
        kept
    }

    /// The opening `{` of the function declared at `offset`, or `None` for a
    /// bodiless declaration. A `;` ends a declaration only at paren/bracket
    /// depth zero, so an array-typed parameter or return (`[u8; 4]`) stays part
    /// of the signature instead of hiding the body that follows it.
    fn function_body_open(source: &str, code: &[bool], offset: usize) -> Option<usize> {
        let bytes = source.as_bytes();
        let mut i = offset;
        let mut depth = 0usize;
        while i < bytes.len() {
            if code.get(i).copied().unwrap_or(false) {
                match bytes[i] {
                    b'(' | b'[' => depth += 1,
                    b')' | b']' => depth = depth.saturating_sub(1),
                    b'{' if depth == 0 => return Some(i),
                    b';' if depth == 0 => return None,
                    _ => {}
                }
            }
            i += 1;
        }
        None
    }

    /// Every function in `source` with the byte span of its body. Depth is
    /// counted from the brace that opens the body and never inferred from
    /// indentation, so `pub(crate) fn`, `async fn` and a nested declaration
    /// are all just functions here.
    fn functions(source: &str) -> Vec<Function<'_>> {
        let code = code_mask(source);
        let mut out = Vec::new();
        let mut offset = 0;
        while offset < source.len() {
            let line_end = source[offset..]
                .find('\n')
                .map(|i| offset + i + 1)
                .unwrap_or(source.len());
            if let Some(name) = declaration(&source[offset..line_end]) {
                if let Some(open) = function_body_open(source, &code, offset) {
                    let signature = &source[offset..open];
                    if let Some(end) = body_end(source, open) {
                        out.push(Function {
                            name,
                            signature,
                            body: &source[open..end],
                            start: offset,
                            end,
                        });
                        offset = end;
                        continue;
                    }
                }
            }
            offset = line_end;
        }
        out
    }

    #[test]
    fn the_brace_walker_ignores_braces_in_literals_and_comments() {
        let synthetic = r##"
fn takes_bitmap(&Admitted) -> Result<Captured, String> {
    let s = "}";
    // }
    /* { nested /* } */ */
    let c = '}';
    let raw = r#"}"#;
    Ok(todo!())
}
fn later() { format!("{}", 1); }
"##;
        let spans = functions(synthetic);
        assert_eq!(spans.len(), 2, "braces in literals and comments");
        assert!(spans[0].body.contains("r#\"}\"#"));
        assert_eq!(spans[1].name, "later");
    }

    #[test]
    fn without_cfg_test_ignores_comment_and_string_mentions() {
        let source = r##"
// #[cfg(test)]
/// #[cfg(test)] doc prose
/* #[cfg(test)] */
const NOTE: &str = "#[cfg(test)]";
fn live() { capture_image(); }
#[cfg(test)]
mod tests {
    #[test]
    fn t() { capture_image(); }
}
"##;
        let production = without_cfg_test(source);
        assert!(production.contains("fn live()"));
        assert!(production.contains("const NOTE"));
        assert!(!production.contains("mod tests"));
        assert!(!production.contains("fn t()"));
    }

    #[test]
    fn without_cfg_test_keeps_other_cfg_spellings() {
        let source = r#"
#[cfg(all(test, feature = "x"))]
mod combo {
    fn helper_all() { capture_image(); }
}
#[cfg(any(test, feature = "x"))]
mod any_combo {
    fn helper_any() { capture_image(); }
}
fn live() { capture_image(); }
"#;
        let production = without_cfg_test(source);
        assert!(production.contains("mod combo"));
        assert!(production.contains("fn helper_all"));
        assert!(production.contains("mod any_combo"));
        assert!(production.contains("fn helper_any"));
        assert!(production.contains("fn live"));
    }

    /// A kept non-exact `cfg` spelling must fail the guard loudly: the test-only
    /// producer stays in the production copy without `&Admitted`, so the guard
    /// reports it instead of silently hiding it.
    #[test]
    fn non_exact_cfg_test_spellings_trip_the_guard() {
        for (spelling, name) in [
            (r#"#[cfg(all(test, feature = "x"))]"#, "helper_all"),
            (r#"#[cfg(any(test, feature = "x"))]"#, "helper_any"),
        ] {
            let source = format!(
                "{spelling}\nmod combo {{\n    fn {name}() {{ capture_image(); }}\n}}\n"
            );
            let error = check_gate("synthetic.rs", &source)
                .expect_err("kept test-only producer must trip the guard");
            assert!(
                error.contains(name) && error.contains("without the capture gate"),
                "unexpected guard report: {error}"
            );
        }
    }

    #[test]
    fn capture_call_with_arguments_still_counts_and_outside_fn_trips_the_guard() {
        let with_arg = r#"
fn live(cap: &Admitted) {
    monitor.capture_image(&mut buf);
}
"#;
        let (producers, grabs) = check_gate("synthetic.rs", with_arg).expect("admitted capture");
        assert_eq!(grabs, 1, "a capture_image call with arguments is still a grab");
        assert_eq!(producers, 1, "a call with arguments still marks its function a producer");

        let ungated_arg = r#"
fn live() {
    monitor.capture_image(&mut buf);
}
"#;
        let error = check_gate("synthetic.rs", ungated_arg)
            .expect_err("an ungated capture_image call with arguments must trip the guard");
        assert!(error.contains("live"), "unexpected guard report: {error}");

        let longer_name = format!(
            "fn live(cap: &Admitted) {{\n    recapture_image();\n    capture_image{}();\n}}\n",
            '\u{00e9}'
        );
        let (producers, grabs) =
            check_gate("synthetic.rs", &longer_name).expect("no real call");
        assert_eq!(producers, 0, "a longer identifier is not a producer");
        assert_eq!(grabs, 0, "a longer identifier is not a grab");

        let outside = r#"
fn live(cap: &Admitted) {}
capture_image();
"#;
        let error = check_gate("synthetic.rs", outside)
            .expect_err("a capture_image call outside any function must trip the guard");
        assert!(
            error.contains("outside any function") && error.contains("byte"),
            "unexpected guard report: {error}"
        );
    }

    #[test]
    fn prose_and_strings_naming_capture_image_do_not_trip_the_guard() {
        let source = r##"
fn live() {
    let note = "capture_image";
    let raw = r#"capture_image"#;
    work(); // wraps capture_image
    // capture_image
    /* capture_image(&mut buf) */
}
"##;
        let (producers, grabs) =
            check_gate("synthetic.rs", source).expect("prose is not a call");
        assert_eq!((producers, grabs), (0, 0));
    }

    #[test]
    fn without_cfg_test_strips_test_items_with_array_typed_parameters() {
        let source = r#"
#[cfg(test)]
fn helper(buf: [u8; 4]) {
    let _ = buf;
}
fn live() { capture_image(); }
"#;
        let production = without_cfg_test(source);
        assert!(!production.contains("fn helper"));
        assert!(!production.contains("let _ = buf"));
        assert!(production.contains("fn live()"));
    }

    #[test]
    fn functions_finds_bodies_after_array_typed_signatures() {
        let synthetic = r#"
fn bodiless(buf: [u8; 4]);
fn grab(buf: &mut [u8; 4]) {
    capture_image();
}
fn returns_array() -> [u8; 4] {
    [0; 4]
}
"#;
        let spans = functions(synthetic);
        let names: Vec<&str> = spans.iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["grab", "returns_array"]);
        assert!(spans[0].body.contains("capture_image()"));
    }

    #[test]
    fn the_window_copy_matches_the_paused_words() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ui/src/components/panel/paused.ts");
        let source = std::fs::read_to_string(&path).expect("read paused.ts");
        let quoted = format!("\"{PAUSED_WORDS}\"");
        assert!(
            source
                .lines()
                .any(|line| line.contains("PAUSED_WORDS") && line.contains(&quoted)),
            "shell/ui/src/components/panel/paused.ts drifted from capture::PAUSED_WORDS"
        );
    }

    /// Byte offsets of every whole code token `capture_image` in `source`: the
    /// token must be code (not a comment or string literal) and stand as a
    /// whole identifier, so `recapture_image()`, `capture_imageé()` and prose
    /// naming the call are skipped while `capture_image(&mut buf)` still
    /// counts. The token check deliberately over-matches the definition, a
    /// `use` import and a bare function reference, treating any of them as a
    /// call so a new ungated reference fails closed.
    fn capture_token_offsets(source: &str) -> Vec<usize> {
        let code = code_mask(source);
        let is_ident = |c: char| c.is_alphanumeric() || c == '_';
        source
            .match_indices("capture_image")
            .filter_map(|(at, _)| {
                if !code.get(at).copied().unwrap_or(false) {
                    return None; // comment or literal, not code
                }
                let before = source[..at].chars().next_back();
                let after = source[at + "capture_image".len()..].chars().next();
                if before.is_some_and(is_ident) || after.is_some_and(is_ident) {
                    return None; // part of a longer name, not the call
                }
                Some(at)
            })
            .collect()
    }

    /// Check one source file against RFC-0017 §4.2: every function that can
    /// take a bitmap must carry `&Admitted` in its signature, and every
    /// `capture_image` call must sit inside such a function. `Ok` returns the
    /// `(producers, grabs)` counts the guard saw. `Err` is the guard's loud
    /// failure: it names the file and the offending function, or the file and
    /// byte offset when a call sits outside any function.
    fn check_gate(file: &str, source: &str) -> Result<(usize, usize), String> {
        let production = without_cfg_test(source);
        let spans = functions(&production);
        let mut producers = 0;
        let mut grabs = 0;
        for function in &spans {
            // A producer either reaches for a bitmap or is one of the
            // `capture_*` entry points that hands one back. The name alone
            // is not enough (`capture_region_commit` returns `()`), and the
            // return type alone is not either (`encode_monitor_image`
            // encodes a bitmap it was handed).
            let takes_bitmap = !capture_token_offsets(function.body).is_empty()
                || function.body.contains("/usr/sbin/screencapture")
                || (function.name.starts_with("capture_")
                    && function.signature.contains("Result<Captured"));
            if takes_bitmap {
                producers += 1;
                if !function.signature.contains("Admitted") {
                    return Err(format!(
                        "{file}: {} takes a bitmap without the capture gate (RFC-0017 §4.2)",
                        function.name
                    ));
                }
            }
        }
        for at in capture_token_offsets(&production) {
            grabs += 1;
            let Some(owner) = spans.iter().find(|f| f.start <= at && at < f.end) else {
                return Err(format!(
                    "{file}: a capture_image call outside any function at byte {at}"
                ));
            };
            if !owner.signature.contains("Admitted") {
                return Err(format!(
                    "{file}: {} captures a bitmap without the capture gate (RFC-0017 §4.2)",
                    owner.name
                ));
            }
        }
        Ok((producers, grabs))
    }

    /// RFC-0017 §4.2: the token is worth only the guard that keeps the next
    /// producer asking for it. This is the test that outlives this PRD's own
    /// author.
    #[test]
    fn no_producer_takes_a_bitmap_without_the_gate() {
        fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("src dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    rust_files(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    out.push(path);
                }
            }
        }

        let src_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src_root, &mut files);
        files.sort();
        assert!(files.len() > 1, "the guard walks every source file");

        let mut producers = 0;
        let mut grabs = 0;
        for path in &files {
            let file = path
                .strip_prefix(&src_root)
                .expect("file under src")
                .to_string_lossy()
                .into_owned();
            let source = std::fs::read_to_string(path).expect("read source");
            let (file_producers, file_grabs) =
                check_gate(&file, &source).unwrap_or_else(|error| panic!("{error}"));
            producers += file_producers;
            grabs += file_grabs;
        }
        assert!(
            producers >= 7,
            "the guard found every producer, not only today's ({producers} found)"
        );
        assert!(
            grabs >= 3,
            "the guard found every bitmap grab, not only today's ({grabs} found)"
        );
    }

    #[test]
    #[ignore = "needs a real display; run explicitly to exercise the live path"]
    fn fullscreen_capture_runs() {
        let admitted = admit(&crate::settings::Settings::default()).expect("unpaused");
        match capture_fullscreen(&admitted, None) {
            Ok(cap) => println!("captured {}x{} png {} bytes", cap.w_px, cap.h_px, cap.png.len()),
            Err(e) => println!("capture error (expected without Screen Recording grant): {e}"),
        }
    }
}
