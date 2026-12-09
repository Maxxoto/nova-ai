//! Draw operations resolved onto the display the capture came from (R3 of
//! `docs/prd/annotate-the-screen.md`).
//!
//! The sidecar hands the shell `draw_ops`: typed shapes whose points are
//! normalised 0..1 against the capture the model was shown
//! (`src/app/interfaces/sidecar/annotations.py`). The model never sees the
//! user's display — it sees a 1568-px-wide resample of a capture that may be a
//! window on any of several screens — so a normalised pair is the only
//! coordinate it can honestly emit, and turning that pair into a screen point
//! is the shell's job.
//!
//! Nothing here paints. This module is the one place a normalised pair becomes
//! an AppKit point: the capture rect is flipped by the same
//! [`flip_cg_to_appkit`] the panel places with, so an op that names the
//! capture's top-left corner lands on that display's top-left corner rather
//! than on the primary screen's, and a label's baseline is moved until its
//! whole box sits inside the display — a label that hangs off the bottom edge
//! is a label nobody reads.

use serde::{Deserialize, Serialize};

use crate::ask::CurrentCapture;
use crate::panel::{flip_cg_to_appkit, Rect};

/// The label type size, in points. One size for every label: the vocabulary
/// has no font field, and a model that could pick a size could pick an
/// unreadable one.
pub const LABEL_SIZE_PT: f64 = 15.0;

/// Ascent and descent as a fraction of [`LABEL_SIZE_PT`] — the vertical budget
/// [`DisplayMap::label_baseline`] keeps inside the display. Close to the system
/// UI font's metrics, and arithmetic the pure-geometry test can reproduce
/// without AppKit.
pub const LABEL_ASCENT_RATIO: f64 = 0.80;
pub const LABEL_DESCENT_RATIO: f64 = 0.20;

/// Mean advance width of one character, as a fraction of the type size: what
/// the horizontal clamp needs to keep a label's last character on-screen.
pub const LABEL_ADVANCE_RATIO: f64 = 0.58;

/// The six shapes the vocabulary allows. Anything else is not drawn — the
/// sidecar's parser refuses it first (`annotations.py`), and this is the
/// shell's own floor so a stale sidecar cannot push a shape it has never seen.
pub const SHAPES: [&str; 6] = ["line", "arrow", "circle", "rect", "label", "spotlight"];

fn default_color() -> String {
    "red".to_string()
}

fn default_width() -> String {
    "medium".to_string()
}

fn default_ttl_ms() -> u64 {
    6000
}

/// One op exactly as the sidecar emits it. These fields are the wire shape, not
/// a second validator: ranges, the vocabulary and the "only this shape's
/// geometry" rule belong to the parser that already applied them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawOp {
    pub shape: String,
    /// A colour token (`red`, `amber`, `green`, `blue`, `white`); R5 resolves it
    /// against `Settings`.
    #[serde(default = "default_color")]
    pub color: String,
    /// A width token (`thin`, `medium`, `thick`); R5 resolves it.
    #[serde(default = "default_width")]
    pub width: String,
    #[serde(default = "default_ttl_ms")]
    pub ttl_ms: u64,
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    #[serde(default)]
    pub end: Option<[f64; 2]>,
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    #[serde(default)]
    pub text: Option<String>,
}

/// One op in AppKit bottom-left screen points — what the layer draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Line {
        start: (f64, f64),
        end: (f64, f64),
    },
    Arrow {
        start: (f64, f64),
        end: (f64, f64),
    },
    Rect {
        start: (f64, f64),
        end: (f64, f64),
    },
    Circle {
        center: (f64, f64),
        radius: f64,
    },
    Spotlight {
        center: (f64, f64),
        radius: f64,
    },
    Label {
        baseline: (f64, f64),
        text: String,
    },
}

/// A [`Geometry`] with the style tokens it was drawn with, still unresolved.
#[derive(Debug, Clone, PartialEq)]
pub struct MappedOp {
    pub geometry: Geometry,
    pub color: String,
    pub width: String,
    pub ttl_ms: u64,
}

/// A capture and the display it came from, both in AppKit bottom-left points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayMap {
    /// The capture rect in AppKit points — the same value and the same flip
    /// `panel::capture_rect_ns` produces for placement, so a drawing and the
    /// panel beside it cannot disagree about where the capture is.
    pub capture: Rect,
    /// The display's own AppKit frame: the bounds a label must stay inside.
    pub display: Rect,
}

/// Whether `capture` was taken from display `screen_number`. A capture from
/// another display, or one whose screen number is unknown (`0`), has no map:
/// drawing it over this screen would point at the wrong thing.
pub fn capture_matches_display(capture: &CurrentCapture, screen_number: u32) -> bool {
    screen_number != 0 && screen_number.to_string() == capture.display_id
}

impl DisplayMap {
    /// From a capture and its display, both described in CG global top-left
    /// logical points.
    pub fn from_cg(capture_cg: Rect, screen_cg: Rect, screen_ns: Rect) -> DisplayMap {
        DisplayMap {
            capture: flip_cg_to_appkit(capture_cg, screen_cg, screen_ns),
            display: screen_ns,
        }
    }

    /// The map for `capture` on `screen_number`, when the capture came from it.
    /// `screen_ns` is that screen's AppKit frame; its CG bounds come from
    /// CoreGraphics, the same source `panel::capture_rect_ns` reads, so both
    /// callers flip against identical numbers.
    #[cfg(target_os = "macos")]
    pub fn for_capture(
        capture: &CurrentCapture,
        screen_number: u32,
        screen_ns: Rect,
    ) -> Option<DisplayMap> {
        if !capture_matches_display(capture, screen_number) {
            return None;
        }
        let bounds = core_graphics::display::CGDisplay::new(screen_number).bounds();
        let screen_cg: Rect = (
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
        Some(DisplayMap::from_cg(capture.cg_rect(), screen_cg, screen_ns))
    }

    /// A normalised point → AppKit points on the capture's display. The pair is
    /// clamped to 0..1 first: the parser refuses a bad op upstream, and a stale
    /// sidecar still must not draw outside the capture.
    pub fn point(&self, point: [f64; 2]) -> (f64, f64) {
        let (x, y, w, h) = self.capture;
        (
            x + clamp_unit(point[0]) * w,
            y + (1.0 - clamp_unit(point[1])) * h,
        )
    }

    /// A normalised radius → points. Scaled by the capture's shorter side, so a
    /// `0.1` circle is the same fraction of what the model was shown whether the
    /// capture was wide or tall.
    pub fn radius(&self, radius: f64) -> f64 {
        let (_, _, w, h) = self.capture;
        clamp_unit(radius) * w.min(h)
    }

    /// `text` named at `at`, with the baseline moved so the whole label stays
    /// inside the display. The op keeps pointing where the model meant, as
    /// close as the screen allows.
    pub fn label_baseline(&self, at: [f64; 2], text: &str) -> (f64, f64) {
        let (raw_x, raw_y) = self.point(at);
        let (dx, dy, dw, dh) = self.display;
        let ascent = LABEL_SIZE_PT * LABEL_ASCENT_RATIO;
        let descent = LABEL_SIZE_PT * LABEL_DESCENT_RATIO;
        let width = label_width(text);

        // Left edge inside the display and the whole run on-screen; when the
        // text is wider than the display, its left edge wins — clipping the end
        // of a label beats starting it off-screen.
        let x = if width >= dw {
            dx
        } else {
            raw_x.clamp(dx, dx + dw - width)
        };

        // `baseline - descent >= dy` and `baseline + ascent <= dy + dh`.
        let low = dy + descent;
        let high = dy + dh - ascent;
        let y = if high < low {
            dy + dh / 2.0
        } else {
            raw_y.clamp(low, high)
        };
        (x, y)
    }

    /// One op → its screen geometry, or `None` when the shape is outside the
    /// vocabulary or the geometry its shape needs is missing.
    pub fn map(&self, op: &DrawOp) -> Option<MappedOp> {
        let geometry = match op.shape.as_str() {
            "line" => Geometry::Line {
                start: self.point(op.start?),
                end: self.point(op.end?),
            },
            "arrow" => Geometry::Arrow {
                start: self.point(op.start?),
                end: self.point(op.end?),
            },
            "rect" => Geometry::Rect {
                start: self.point(op.start?),
                end: self.point(op.end?),
            },
            "circle" => Geometry::Circle {
                center: self.point(op.center?),
                radius: self.radius(op.radius?),
            },
            "spotlight" => Geometry::Spotlight {
                center: self.point(op.center?),
                radius: self.radius(op.radius?),
            },
            "label" => {
                let text = op.text.clone()?;
                Geometry::Label {
                    baseline: self.label_baseline(op.at?, &text),
                    text,
                }
            }
            _ => return None,
        };
        Some(MappedOp {
            geometry,
            color: op.color.clone(),
            width: op.width.clone(),
            ttl_ms: op.ttl_ms,
        })
    }

    /// Every op that can be drawn, in the order the sidecar emitted them — the
    /// order R7 speaks them in.
    pub fn map_ops(&self, ops: &[DrawOp]) -> Vec<MappedOp> {
        ops.iter().filter_map(|op| self.map(op)).collect()
    }
}

/// How wide `text` is drawn, in points, from the mean advance above. An
/// estimate is all the clamp needs: it decides whether the baseline moves, not
/// how the glyphs are shaped.
pub fn label_width(text: &str) -> f64 {
    text.chars().count() as f64 * LABEL_SIZE_PT * LABEL_ADVANCE_RATIO
}

/// A finite 0..1 axis. NaN and a non-finite value read as `0.0`: a capture
/// corner, never an off-screen infinity.
fn clamp_unit(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The annotation layer's own window label. Not [`crate::overlay::OVERLAY_LABEL`]
/// (that window exists for one drag and closes with the capture) and not
/// [`crate::panel::PANEL_LABEL`] (that one takes clicks).
pub const ANNOTATION_LABEL: &str = "annotation";

/// Everything the layer tells AppKit, in one value instead of scattered
/// `msg_send` arguments: [`show_layer`] sends exactly these and
/// `annotation_layer_is_click_through` asserts exactly these, so the promise
/// and the behaviour cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerStyle {
    pub label: &'static str,
    /// `NSWindowLevel` — pop-up-menu, the panel's own level, because a
    /// full-screen app outranks Tauri's floating (3).
    pub level: isize,
    /// `NSWindowCollectionBehavior` — joins every Space including a full-screen
    /// app's own, and stays out of the ⌘⇥ cycle.
    pub collection_behavior: usize,
    /// Bits or'd into the window's `styleMask` — non-activating, so the layer
    /// never becomes the key window and a keystroke never routes to it.
    pub style_mask_or: usize,
    /// `setIgnoresMouseEvents:` — a press goes to whatever the layer is drawn
    /// over, never to the layer.
    pub ignores_mouse_events: bool,
    /// Built focusable? No.
    pub focusable: bool,
    /// A click that lands on the layer must not first activate it and only then
    /// reach the app underneath: with the mouse ignored there is nothing to
    /// accept, and the press arrives at the app at once.
    pub accepts_first_mouse: bool,
    /// Built focused? No. Nothing in the shell calls `set_focus` on it either.
    pub focused: bool,
    /// Stays put when another app activates — hiding would take the drawing
    /// away in the middle of the sentence it illustrates.
    pub hides_on_deactivate: bool,
}

/// The layer's window style (R4 of `docs/prd/annotate-the-screen.md`): a
/// drawing over the user's screen, never a window in front of it.
///
/// The panel is allowed to take clicks and is allowed to be the key window for
/// the length of an ask (`README.md:48` only promises it never takes keyboard
/// focus *from what you are doing*); the layer is stricter, because it covers
/// the whole display: it would swallow every press under it, so it takes
/// neither the mouse nor the keyboard.
pub const fn layer_style() -> LayerStyle {
    LayerStyle {
        label: ANNOTATION_LABEL,
        level: crate::panel::NS_POPUP_MENU_WINDOW_LEVEL,
        collection_behavior: crate::panel::NS_COLL_CAN_JOIN_ALL_SPACES
            | crate::panel::NS_COLL_IGNORES_CYCLE
            | crate::panel::NS_COLL_FULLSCREEN_AUXILIARY,
        style_mask_or: crate::panel::NS_STYLE_NONACTIVATING,
        ignores_mouse_events: true,
        focusable: false,
        accepts_first_mouse: false,
        focused: false,
        hides_on_deactivate: false,
    }
}

/// Shows the layer over the display the current capture came from — the same
/// display R3 maps a normalised point onto. Idempotent: the window is built
/// once and then re-styled, so the second answer does not stack a second
/// window on top of the first.
#[cfg(target_os = "macos")]
pub fn show_layer(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;

    let style = layer_style();
    let win = match app.get_webview_window(style.label) {
        Some(win) => win,
        None => tauri::WebviewWindowBuilder::new(
            app,
            style.label,
            tauri::WebviewUrl::App("index.html?view=annotation".into()),
        )
        .title("Ruoxi annotation")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(style.focused)
        .focusable(style.focusable)
        .accept_first_mouse(style.accepts_first_mouse)
        // Shown by the style application below, once its level and frame are
        // set: a window ordered in at the floating level would flash under the
        // full-screen app it is meant to draw on.
        .visible(false)
        .build()
        .map_err(|e| format!("annotation: window build failed: {e}"))?,
    };

    app.run_on_main_thread(move || {
        // `setLevel:` asserts off the main thread (it crashed the shell on
        // 2026-09-21), so the whole style is applied on one.
        let Some(display) = layer_display_ns() else {
            eprintln!("ruoxi: annotation layer: no display to draw on");
            return;
        };
        apply_layer_style(&win, display);
    })
    .map_err(|e| format!("annotation: main-thread show failed: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn show_layer(_app: &tauri::AppHandle) -> Result<(), String> {
    Err("annotation: unsupported on this platform".to_string())
}

/// Hides the layer without destroying it — the next answer re-styles the same
/// window. Alpha, not ordering out: the panel hides the same way, because the
/// window keeps its Space membership that way.
#[cfg(target_os = "macos")]
pub fn hide_layer(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(win) = app.get_webview_window(ANNOTATION_LABEL) else {
        return;
    };
    let _ = app.run_on_main_thread(move || {
        let Ok(raw) = win.ns_window() else {
            return;
        };
        let ns_win = raw as *mut objc2::runtime::AnyObject;
        if objc2::MainThreadMarker::new().is_none() {
            return;
        }
        unsafe {
            let result = objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
                let (): () = objc2::msg_send![&*ns_win, setAlphaValue: 0.0f64];
                // Hidden layers stay click-through: a window that is invisible
                // but swallowing presses is the worst of both.
                let (): () = objc2::msg_send![&*ns_win, setIgnoresMouseEvents: true];
            }));
            if let Err(e) = result {
                eprintln!("ruoxi: annotation layer hide caught ObjC exception: {e:?}");
            }
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn hide_layer(_app: &tauri::AppHandle) {}

/// Applies [`layer_style`] to the window and lays it over `display` — one
/// display's AppKit frame in points, so an op R3 mapped onto that display is
/// drawn on the screen the user is looking at. Main thread only.
#[cfg(target_os = "macos")]
fn apply_layer_style(win: &tauri::WebviewWindow, display: Rect) {
    let Ok(raw) = win.ns_window() else {
        return;
    };
    let ns_win = raw as *mut objc2::runtime::AnyObject;
    let style = layer_style();
    if objc2::MainThreadMarker::new().is_none() {
        eprintln!("ruoxi: annotation layer style skipped off the main thread");
        return;
    }
    unsafe {
        let result = objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
            let mask: usize = objc2::msg_send![&*ns_win, styleMask];
            let (): () = objc2::msg_send![&*ns_win, setStyleMask: mask | style.style_mask_or];
            let (): () =
                objc2::msg_send![&*ns_win, setCollectionBehavior: style.collection_behavior];
            let (): () =
                objc2::msg_send![&*ns_win, setHidesOnDeactivate: style.hides_on_deactivate];
            let (): () = objc2::msg_send![&*ns_win, setLevel: style.level];
            let (): () = objc2::msg_send![
                &*ns_win,
                setFrame: objc2_foundation::NSRect {
                    origin: objc2_foundation::NSPoint::new(display.0, display.1),
                    size: objc2_foundation::NSSize::new(display.2, display.3),
                },
                display: false
            ];
            let (): () = objc2::msg_send![&*ns_win, setAlphaValue: 1.0f64];
            let (): () =
                objc2::msg_send![&*ns_win, setIgnoresMouseEvents: style.ignores_mouse_events];
            let (): () = objc2::msg_send![&*ns_win, orderFrontRegardless];
        }));
        if let Err(e) = result {
            eprintln!("ruoxi: annotation layer show caught ObjC exception: {e:?}");
        }
    }
}

/// The AppKit frame of the display the current capture was taken from; failing
/// that, of the display under the cursor; failing that, the primary. The same
/// preference `panel::show_panel_style` places by, so a drawing and the panel
/// describing it land on one screen. Main thread only.
#[cfg(target_os = "macos")]
fn layer_display_ns() -> Option<Rect> {
    let mtm = objc2::MainThreadMarker::new()?;
    let screens = objc2_app_kit::NSScreen::screens(mtm);
    let capture = crate::ask::current_capture();
    let wanted = capture
        .as_ref()
        .map(|c| c.display_id.clone())
        .unwrap_or_default();
    let mouse = objc2_app_kit::NSEvent::mouseLocation();
    let chosen = screens
        .iter()
        .find(|screen| {
            !wanted.is_empty() && crate::panel::screen_number(screen).to_string() == wanted
        })
        .or_else(|| {
            screens.iter().find(|screen| {
                let frame = screen.frame();
                mouse.x >= frame.origin.x
                    && mouse.x <= frame.origin.x + frame.size.width
                    && mouse.y >= frame.origin.y
                    && mouse.y <= frame.origin.y + frame.size.height
            })
        })
        .or_else(|| screens.iter().next())?;
    let frame = chosen.frame();
    Some((
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    ))
}

/// Shows the layer over the capture's display. The shell's own entry point: a
/// run that renders ops calls this, and `dismiss_annotations` clears it.
#[tauri::command]
pub fn show_annotations(app: tauri::AppHandle) -> Result<(), String> {
    show_layer(&app)
}

#[tauri::command]
pub fn dismiss_annotations(app: tauri::AppHandle) {
    hide_layer(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3024 × 1964-point display at the origin: CG and AppKit agree on the
    /// origin, so only the capture's own offset and the y flip move anything.
    const SCREEN_CG: Rect = (0.0, 0.0, 3024.0, 1964.0);
    const SCREEN_NS: Rect = (0.0, 0.0, 3024.0, 1964.0);

    fn arrow(start: [f64; 2], end: [f64; 2]) -> DrawOp {
        DrawOp {
            shape: "arrow".to_string(),
            color: default_color(),
            width: default_width(),
            ttl_ms: default_ttl_ms(),
            start: Some(start),
            end: Some(end),
            center: None,
            radius: None,
            at: None,
            text: None,
        }
    }

    #[test]
    fn annotation_ops_map_to_display_points() {
        // A window capture, not the whole display: 400 × 300 points whose CG
        // top-left is (100, 200). Its AppKit rect is the flip the panel already
        // does — the capture's bottom edge sits `cg_y + cg_h` below the screen
        // top, which is `h - cg_y - cg_h` above the screen bottom.
        let capture_cg: Rect = (100.0, 200.0, 400.0, 300.0);
        let map = DisplayMap::from_cg(capture_cg, SCREEN_CG, SCREEN_NS);
        assert_eq!(map.capture, (100.0, 1464.0, 400.0, 300.0));
        assert_eq!(map.display, SCREEN_NS);

        // [0, 0] is the capture's top-left corner and [1, 1] its bottom-right,
        // in AppKit bottom-left points: the drawing lands on the capture, not
        // on the screen's corner.
        assert_eq!(map.point([0.0, 0.0]), (100.0, 1764.0));
        assert_eq!(map.point([1.0, 1.0]), (500.0, 1464.0));
        assert_eq!(map.point([0.5, 0.5]), (300.0, 1614.0));

        let drawn = map
            .map(&arrow([0.0, 0.0], [1.0, 1.0]))
            .expect("an arrow maps");
        assert_eq!(
            drawn.geometry,
            Geometry::Arrow {
                start: (100.0, 1764.0),
                end: (500.0, 1464.0),
            }
        );
        assert_eq!(drawn.color, "red");
        assert_eq!(drawn.width, "medium");
        assert_eq!(drawn.ttl_ms, 6000);

        // The same op on a display placed above the primary: CG y is negative
        // there, AppKit y is positive, and a full-screen capture of it still
        // maps onto exactly its own rect.
        let above_cg: Rect = (0.0, -1440.0, 2560.0, 1440.0);
        let above_ns: Rect = (0.0, 900.0, 2560.0, 1440.0);
        let above = DisplayMap::from_cg(above_cg, above_cg, above_ns);
        assert_eq!(above.capture, above_ns);
        assert_eq!(above.point([0.0, 0.0]), (0.0, 2340.0));
        assert_eq!(above.point([1.0, 1.0]), (2560.0, 900.0));

        // A circle's normalised radius scales by the capture's shorter side:
        // 0.1 of a 400 × 300 capture is 30 points, and can never exceed the
        // capture it annotates.
        let circle = DrawOp {
            shape: "circle".to_string(),
            center: Some([0.5, 0.5]),
            radius: Some(0.1),
            ..arrow([0.0, 0.0], [1.0, 1.0])
        };
        match map.map(&circle).expect("a circle maps").geometry {
            Geometry::Circle { center, radius } => {
                assert_eq!(center, (300.0, 1614.0));
                assert!((radius - 30.0).abs() < 1e-9, "radius was {radius}");
            }
            other => panic!("expected a circle, got {other:?}"),
        }

        // A label named at the display's very bottom-right corner keeps its
        // whole box inside the display: the baseline moves up and left, and it
        // never leaves the display bounds.
        let full = DisplayMap::from_cg(SCREEN_CG, SCREEN_CG, SCREEN_NS);
        let text = "hypotenuse";
        let width = label_width(text);
        let ascent = LABEL_SIZE_PT * LABEL_ASCENT_RATIO;
        let descent = LABEL_SIZE_PT * LABEL_DESCENT_RATIO;
        assert!(width > 0.0 && width < SCREEN_NS.2);

        let (bx, by) = full.label_baseline([1.0, 1.0], text);
        assert!(bx >= SCREEN_NS.0, "left edge {bx} is off-screen");
        assert!(
            bx + width <= SCREEN_NS.0 + SCREEN_NS.2,
            "the label runs {bx} + {width} past the right edge"
        );
        assert!(by - descent >= SCREEN_NS.1, "baseline {by} is below the display");
        assert!(
            by + ascent <= SCREEN_NS.1 + SCREEN_NS.3,
            "the ascent of {by} rises past the display top"
        );

        // And one named at the top edge does not rise above it either.
        let (_, ty) = full.label_baseline([0.5, 0.0], text);
        assert!(ty + ascent <= SCREEN_NS.1 + SCREEN_NS.3, "ascender {ty} is above the screen");
        assert!(ty - descent >= SCREEN_NS.1);

        // A label away from the edges is left where the model put it.
        let inside = full.label_baseline([0.5, 0.5], text);
        assert_eq!(inside, (1512.0, 982.0));

        // A shape outside the vocabulary maps to nothing, and a shape missing
        // the geometry it needs does not become a zero-length line.
        let unknown = DrawOp {
            shape: "triangle".to_string(),
            ..arrow([0.0, 0.0], [1.0, 1.0])
        };
        assert_eq!(full.map(&unknown), None);
        let incomplete = DrawOp {
            shape: "line".to_string(),
            end: None,
            ..arrow([0.0, 0.0], [1.0, 1.0])
        };
        assert_eq!(full.map(&incomplete), None);

        // The map only exists for the display the capture came from.
        let capture = CurrentCapture {
            id: "01JTEST".to_string(),
            scope: "window".to_string(),
            width: 800,
            height: 600,
            origin_x: 100.0,
            origin_y: 200.0,
            scale: 2.0,
            display_id: "69733248".to_string(),
            target_pid: None,
        };
        assert!(capture_matches_display(&capture, 69_733_248));
        assert!(!capture_matches_display(&capture, 0));
        assert!(!capture_matches_display(&capture, 1));
    }

    /// R4: the layer is a drawing over the user's screen, not a window in front
    /// of it. Every promise here is a window property `show_layer` sends to
    /// AppKit, so the assertion and the behaviour cannot drift.
    #[test]
    fn annotation_layer_is_click_through() {
        let style = layer_style();

        // Above a full-screen app: pop-up-menu level (the panel's own), not the
        // floating 3 Tauri gives `always_on_top`, and the two collection bits
        // that let a window join a fullscreen app's own Space at all.
        assert_eq!(style.level, crate::panel::NS_POPUP_MENU_WINDOW_LEVEL);
        assert!(
            style.level > 3,
            "level {} would be drawn under a fullscreen app",
            style.level
        );
        assert_ne!(style.collection_behavior & crate::panel::NS_COLL_CAN_JOIN_ALL_SPACES, 0);
        assert_ne!(style.collection_behavior & crate::panel::NS_COLL_FULLSCREEN_AUXILIARY, 0);
        // On every Space and in no window cycle: ⌘⇥ must not offer a drawing.
        assert_ne!(style.collection_behavior & crate::panel::NS_COLL_IGNORES_CYCLE, 0);

        // Click-through: the window never consumes the press, and it never
        // becomes the window a click would activate, so the press reaches the
        // app the annotation is drawn over.
        assert!(style.ignores_mouse_events);
        assert!(!style.accepts_first_mouse);

        // Never takes keyboard focus: non-activating, not focusable, built
        // unfocused — and a keystroke is never routed to it by activation
        // because it hides on no deactivation.
        assert_ne!(style.style_mask_or & crate::panel::NS_STYLE_NONACTIVATING, 0);
        assert!(!style.focusable);
        assert!(!style.focused);
        assert!(!style.hides_on_deactivate);

        // Its own window: not the capture overlay, which exists for one drag,
        // and not the panel, which does take clicks.
        assert_eq!(style.label, ANNOTATION_LABEL);
        assert_ne!(style.label, crate::overlay::OVERLAY_LABEL);
        assert_ne!(style.label, crate::panel::PANEL_LABEL);
    }
}
