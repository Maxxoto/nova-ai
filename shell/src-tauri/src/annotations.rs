//! Annotation geometry (R3 of `docs/prd/annotate-the-screen.md`).
//!
//! The sidecar emits draw operations in normalised 0..1 coordinates against
//! the capture the question was about — the model sees a downscaled frame, so
//! pixel coordinates from it would point at the wrong place on a Retina or
//! secondary display. The shell owns the mapping: a capture's CG top-left
//! rect is flipped to AppKit bottom-left with the same `flip_cg_to_appkit`
//! the panel placement uses (`panel.rs:163`), then each normalised point lands
//! inside that flipped rect. Labels are clamped so their baseline stays inside
//! the display bounds the capture came from.

use serde::Deserialize;

use crate::panel::Rect;

/// The window label the annotation overlay is built under.
pub const ANNOTATION_LAYER_LABEL: &str = "annotations";

/// What R4 means to AppKit: the annotation layer is a drawing, never a
/// control. It sits above ordinary and full-screen windows, passes every
/// mouse event through to the app underneath, and never takes the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerWindow {
    pub label: &'static str,
    pub always_on_top: bool,
    pub joins_fullscreen_spaces: bool,
    pub takes_focus: bool,
    pub click_through: bool,
}

pub const ANNOTATION_LAYER_WINDOW: LayerWindow = LayerWindow {
    label: ANNOTATION_LAYER_LABEL,
    always_on_top: true,
    joins_fullscreen_spaces: true,
    takes_focus: false,
    click_through: true,
};

/// One normalised point against the capture: `[x, y]`, both 0..1, top-left
/// origin (the model's view of the screenshot).
pub type NormalisedPoint = [f64; 2];

/// A point in AppKit bottom-left logical screen coordinates.
pub type Point = (f64, f64);

/// The display a capture came from: its `CGDisplayBounds` in CG top-left
/// coordinates and its `NSScreen.frame` in AppKit bottom-left coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayBounds {
    pub screen_cg: Rect,
    pub screen_ns: Rect,
}

/// Space above the label baseline for the rendered text, in logical points.
/// Used only to keep a baseline at the display's top edge from being clamped
/// to the very pixel the text would spill above.
pub const LABEL_ASCENT: f64 = 14.0;
/// Breathing room kept between a label baseline and the display edge.
pub const LABEL_PADDING: f64 = 4.0;

/// One draw operation as the sidecar emits it (`annotations.py`). Only the
/// fields the shape uses are populated; the parser has already validated the
/// vocabulary and ranges before this reaches the shell.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct DrawOp {
    pub shape: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub width: String,
    #[serde(default)]
    pub ttl_ms: u64,
    #[serde(default)]
    pub start: Option<NormalisedPoint>,
    #[serde(default)]
    pub end: Option<NormalisedPoint>,
    #[serde(default)]
    pub center: Option<NormalisedPoint>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub at: Option<NormalisedPoint>,
    #[serde(default)]
    pub text: Option<String>,
}

/// A draw operation after its coordinates have been mapped into the AppKit
/// logical screen space of the capture's display.
#[derive(Debug, Clone, PartialEq)]
pub enum MappedOp {
    Line { start: Point, end: Point },
    Arrow { start: Point, end: Point },
    Rect { start: Point, end: Point },
    Circle { center: Point, radius: f64 },
    Spotlight { center: Point, radius: f64 },
    Label { baseline: Point, text: String },
}

fn clamp01(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The capture rect flipped into AppKit bottom-left logical coordinates on
/// the display it came from.
pub fn capture_in_appkit(capture_cg: Rect, display: DisplayBounds) -> Rect {
    crate::panel::flip_cg_to_appkit(capture_cg, display.screen_cg, display.screen_ns)
}

/// Maps one normalised capture point to AppKit logical screen coordinates on
/// the display the capture came from, clamped to the display bounds.
pub fn map_point(point: NormalisedPoint, capture_cg: Rect, display: DisplayBounds) -> Point {
    let (cx, cy, cw, ch) = capture_in_appkit(capture_cg, display);
    let x = cx + clamp01(point[0]) * cw;
    // Normalised y runs down from the capture's CG top; AppKit runs up from
    // its bottom, so the fraction is taken from the flipped rect's bottom.
    let y = cy + (1.0 - clamp01(point[1])) * ch;
    let (sx, sy, sw, sh) = display.screen_ns;
    (
        x.clamp(sx, sx + sw.max(0.0)),
        y.clamp(sy, sy + sh.max(0.0)),
    )
}

/// The baseline of a label anchored at `at`: mapped through the same flip as
/// every other point, then clamped so the baseline (and the text above it)
/// stays inside the display bounds.
pub fn label_baseline(at: NormalisedPoint, capture_cg: Rect, display: DisplayBounds) -> Point {
    let (x, y) = map_point(at, capture_cg, display);
    let (sx, sy, sw, sh) = display.screen_ns;
    let min_x = sx + LABEL_PADDING;
    let max_x = (sx + sw - LABEL_PADDING).max(min_x);
    let min_y = sy + LABEL_PADDING;
    // Keep the baseline low enough that the text above it also fits inside
    // the display's top edge.
    let max_y = (sy + sh - LABEL_ASCENT - LABEL_PADDING).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Maps a parsed draw operation into AppKit logical screen points. Returns
/// `None` when the shape is unknown or is missing the geometry its shape uses;
/// such an op is never drawn.
pub fn map_op(op: &DrawOp, capture_cg: Rect, display: DisplayBounds) -> Option<MappedOp> {
    let point = |normalised: Option<NormalisedPoint>| {
        normalised.map(|p| map_point(p, capture_cg, display))
    };
    let capture = capture_in_appkit(capture_cg, display);
    let radius = |normalised: Option<f64>| {
        let r = normalised?;
        if !r.is_finite() || r <= 0.0 {
            return None;
        }
        // A normalised radius is a fraction of the capture's shorter side, the
        // same scale on every display density.
        Some(clamp01(r) * capture.2.abs().min(capture.3.abs()))
    };
    match op.shape.as_str() {
        "line" => Some(MappedOp::Line {
            start: point(op.start)?,
            end: point(op.end)?,
        }),
        "arrow" => Some(MappedOp::Arrow {
            start: point(op.start)?,
            end: point(op.end)?,
        }),
        "rect" => Some(MappedOp::Rect {
            start: point(op.start)?,
            end: point(op.end)?,
        }),
        "circle" => Some(MappedOp::Circle {
            center: point(op.center)?,
            radius: radius(op.radius)?,
        }),
        "spotlight" => Some(MappedOp::Spotlight {
            center: point(op.center)?,
            radius: radius(op.radius)?,
        }),
        "label" => Some(MappedOp::Label {
            baseline: label_baseline(op.at?, capture_cg, display),
            text: op.text.clone()?,
        }),
        _ => None,
    }
}

/// Builds (or raises) the annotation layer window on the display under the
/// cursor. It is transparent, above full-screen apps, click-through and never
/// focused — `LayerWindow` is the single description the builder reads.
#[cfg(target_os = "macos")]
pub fn show_layer(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(ANNOTATION_LAYER_LABEL) {
        crate::panel::raise_above_fullscreen(app, &win, ANNOTATION_LAYER_LABEL, None);
        return Ok(());
    }

    let (cx, cy) = crate::capture::cursor_point();
    let monitor = xcap::Monitor::from_point(cx, cy)
        .map_err(|e| format!("annotations: no display: {e}"))?;
    let x = monitor.x().map_err(|e| e.to_string())? as f64;
    let y = monitor.y().map_err(|e| e.to_string())? as f64;
    let w = monitor.width().map_err(|e| e.to_string())? as f64;
    let h = monitor.height().map_err(|e| e.to_string())? as f64;

    let spec = ANNOTATION_LAYER_WINDOW;
    let built = WebviewWindowBuilder::new(
        app,
        spec.label,
        WebviewUrl::App("index.html?view=annotations".into()),
    )
    .title("Ruoxi annotations")
    .transparent(true)
    .decorations(false)
    .always_on_top(spec.always_on_top)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .position(x, y)
    .inner_size(w, h)
    .focused(spec.takes_focus)
    .accept_first_mouse(false)
    .visible(true)
    .build();

    match built {
        Ok(win) => {
            if spec.click_through {
                win.set_ignore_cursor_events(true)
                    .map_err(|e| format!("annotations: click-through: {e}"))?;
            }
            if spec.joins_fullscreen_spaces {
                crate::panel::raise_above_fullscreen(app, &win, spec.label, None);
            }
            Ok(())
        }
        Err(e) => Err(format!("annotations: layer build failed: {e}")),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn show_layer(_app: &tauri::AppHandle) -> Result<(), String> {
    Err("annotations: unsupported on this platform".to_string())
}

#[tauri::command]
pub fn show_annotation_layer(app: tauri::AppHandle) -> Result<(), String> {
    show_layer(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(value: serde_json::Value) -> DrawOp {
        serde_json::from_value(value).expect("a draw op")
    }

    #[test]
    fn annotation_ops_map_to_display_points() {
        let display = DisplayBounds {
            screen_cg: (100.0, 100.0, 1440.0, 900.0),
            screen_ns: (100.0, 100.0, 1440.0, 900.0),
        };
        // The capture is 100pt over, 100pt down, 200×300pt in CG top-left
        // coordinates. Through the panel's flip its bottom edge is 400pt below
        // the screen's CG top, so AppKit y is 500.
        let capture_cg = (100.0, 100.0, 200.0, 300.0);

        let arrow = op(serde_json::json!({
            "shape": "arrow",
            "start": [0.25, 0.25],
            "end": [0.75, 0.75]
        }));
        assert_eq!(
            map_op(&arrow, capture_cg, display),
            Some(MappedOp::Arrow {
                start: (150.0, 925.0),
                end: (250.0, 775.0),
            })
        );

        let rect = op(serde_json::json!({
            "shape": "rect",
            "start": [0.0, 0.0],
            "end": [1.0, 1.0]
        }));
        assert_eq!(
            map_op(&rect, capture_cg, display),
            Some(MappedOp::Rect {
                start: (100.0, 1000.0),
                end: (300.0, 700.0),
            })
        );

        let circle = op(serde_json::json!({
            "shape": "circle",
            "center": [0.5, 0.5],
            "radius": 0.1
        }));
        assert_eq!(
            map_op(&circle, capture_cg, display),
            Some(MappedOp::Circle {
                center: (200.0, 850.0),
                // The radius is normalised against the capture's shorter side.
                radius: 20.0,
            })
        );

        let spotlight = op(serde_json::json!({
            "shape": "spotlight",
            "center": [0.5, 0.5],
            "radius": 0.2
        }));
        assert_eq!(
            map_op(&spotlight, capture_cg, display),
            Some(MappedOp::Spotlight {
                center: (200.0, 850.0),
                radius: 40.0,
            })
        );

        let label = op(serde_json::json!({
            "shape": "label",
            "at": [0.5, 0.0],
            "text": "the hypotenuse"
        }));
        let Some(MappedOp::Label { baseline, text }) = map_op(&label, capture_cg, display) else {
            panic!("the label maps");
        };
        assert_eq!(text, "the hypotenuse");
        assert_eq!(baseline.0, 200.0);
        assert!(
            baseline.1 + LABEL_ASCENT <= 1000.0,
            "label baseline stays inside the display, not above its top edge"
        );

        // A label at the very top/bottom edge of a full-display capture is
        // clamped onto the display bounds, including room for its text above
        // the baseline.
        let full_capture_cg = (100.0, 100.0, 1440.0, 900.0);
        let top = label_baseline([0.5, 0.0], full_capture_cg, display);
        let bottom = label_baseline([0.5, 1.0], full_capture_cg, display);
        assert!(top.0 >= 100.0 && top.0 <= 1540.0);
        assert!(top.1 >= 100.0 && top.1 + LABEL_ASCENT <= 1000.0);
        assert!(bottom.0 >= 100.0 && bottom.0 <= 1540.0);
        assert!(bottom.1 >= 100.0 && bottom.1 + LABEL_ASCENT <= 1000.0);

        // A capture on a secondary display still flips against that display's
        // own CG bounds and AppKit frame, not the primary's.
        let secondary = DisplayBounds {
            screen_cg: (1440.0, 0.0, 1920.0, 1080.0),
            screen_ns: (1440.0, -180.0, 1920.0, 1080.0),
        };
        let secondary_capture = (1540.0, 100.0, 200.0, 300.0);
        assert_eq!(
            map_point([0.25, 0.25], secondary_capture, secondary),
            (1590.0, 725.0)
        );
    }

    #[test]
    fn annotation_layer_is_click_through() {
        // Above ordinary windows and tagged onto a full-screen app's Space.
        assert!(ANNOTATION_LAYER_WINDOW.always_on_top);
        assert!(ANNOTATION_LAYER_WINDOW.joins_fullscreen_spaces);
        // Never the keyboard: the answer is already being spoken and typed
        // nowhere; the layer is read only.
        assert!(!ANNOTATION_LAYER_WINDOW.takes_focus);
        // Click-through: a press on the drawing reaches the app underneath.
        assert!(ANNOTATION_LAYER_WINDOW.click_through);
        assert_eq!(ANNOTATION_LAYER_WINDOW.label, ANNOTATION_LAYER_LABEL);

        // The one shared show path applies that per-window: the annotation
        // layer ignores mouse events, while the panel keeps taking clicks.
        assert!(crate::panel::ignores_mouse_events(
            ANNOTATION_LAYER_WINDOW.label
        ));
        assert!(!crate::panel::ignores_mouse_events(crate::panel::PANEL_LABEL));
    }
}
