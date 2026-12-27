//! Annotation geometry (R3 of `docs/prd/annotate-the-screen.md`), the style
//! the drawings are painted in (R5), and their lifetime and dismissal (R6).
//!
//! The sidecar emits draw operations in normalised 0..1 coordinates against
//! the capture the question was about — the model sees a downscaled frame, so
//! pixel coordinates from it would point at the wrong place on a Retina or
//! secondary display. The shell owns the mapping: a capture's CG top-left
//! rect is flipped to AppKit bottom-left with the same `flip_cg_to_appkit`
//! the panel placement uses (`panel.rs:163`), then each normalised point lands
//! inside that flipped rect. Labels are clamped so their baseline stays inside
//! the display bounds the capture came from.

use serde::{Deserialize, Serialize};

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
/// Conservative average glyph width, in logical points, for keeping a label's
/// right edge inside the display when it is anchored near the right side.
pub const LABEL_GLYPH_WIDTH: f64 = 8.0;
/// Breathing room kept between a label baseline and the display edge.
pub const LABEL_PADDING: f64 = 4.0;

/// The parser's default colour token (`annotations.py` `DrawOp.color`), used
/// when the person's own settings carry nothing and as the shell's default.
/// An op that omitted `color` is told apart by the field being `None` — an
/// explicit `red` is a choice and survives the person's configured colour.
pub const DEFAULT_COLOR_TOKEN: &str = "red";

/// The parser's default width token (`annotations.py` `DrawOp.width`); an op
/// that omitted `width` arrives with the field unset.
pub const DEFAULT_WIDTH_TOKEN: &str = "medium";

/// The lifetime the parser defaults to, and the same bounds it enforces: a
/// copy of `annotations.py`'s `DEFAULT_TTL_MS` / `MIN_TTL_MS` / `MAX_TTL_MS`,
/// so the shell's settings can never ask for a lifetime the sidecar refuses.
pub const DEFAULT_TTL_MS: u64 = 6000;
pub const MIN_TTL_MS: u64 = 500;
pub const MAX_TTL_MS: u64 = 30_000;

fn default_color() -> String {
    DEFAULT_COLOR_TOKEN.to_string()
}

fn default_width() -> String {
    DEFAULT_WIDTH_TOKEN.to_string()
}

fn default_ttl_ms() -> u64 {
    DEFAULT_TTL_MS
}

/// One colour from the fixed palette, in NSColor's own 0..1 channels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl AnnotationColor {
    /// The same colour as a CSS `rgb(...)` string — what the layer's own page
    /// paints with, so a token resolves to one value for both renderers.
    pub fn css(&self) -> String {
        let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "rgb({}, {}, {})",
            channel(self.red),
            channel(self.green),
            channel(self.blue)
        )
    }
}

/// R1's five colour tokens and the only colours the layer draws (R5). A token
/// this table does not hold is refused rather than approximated, so nothing
/// outside it — no hex string, no picked RGB — can reach the screen.
pub const PALETTE: [(&str, AnnotationColor); 5] = [
    (
        "red",
        AnnotationColor {
            red: 0.902,
            green: 0.200,
            blue: 0.188,
        },
    ),
    (
        "amber",
        AnnotationColor {
            red: 0.980,
            green: 0.694,
            blue: 0.125,
        },
    ),
    (
        "green",
        AnnotationColor {
            red: 0.220,
            green: 0.780,
            blue: 0.361,
        },
    ),
    (
        "blue",
        AnnotationColor {
            red: 0.196,
            green: 0.541,
            blue: 0.980,
        },
    ),
    (
        "white",
        AnnotationColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
        },
    ),
];

/// R1's three width tokens and the stroke they draw, in points. Thin enough to
/// underline, thick enough to see from a chair: the vocabulary stays at three
/// so a width is a choice and not a number the model invents.
pub const STROKE_WIDTHS: [(&str, f64); 3] = [("thin", 1.5), ("medium", 3.0), ("thick", 5.5)];

/// The palette entry for `token`, or `None` when the token is not in it.
pub fn palette_color(token: &str) -> Option<AnnotationColor> {
    PALETTE
        .iter()
        .find(|(name, _)| *name == token)
        .map(|(_, colour)| *colour)
}

/// The stroke width for `token`, or `None` when it is not one of the three.
pub fn stroke_width_pt(token: &str) -> Option<f64> {
    STROKE_WIDTHS
        .iter()
        .find(|(name, _)| *name == token)
        .map(|(_, width)| *width)
}

/// One op's style resolved against the person's settings: what the layer
/// actually paints, instead of the tokens the model asked in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedStyle {
    pub color: AnnotationColor,
    pub width_pt: f64,
    pub ttl_ms: u64,
}

/// The annotation style the person configured — `annotation` in
/// `settings.json` (R5 of `docs/prd/annotate-the-screen.md`).
///
/// R1 lets the model name a colour, a width and a lifetime, and the parser
/// fills in `red` / `medium` / 6000 ms when it does not. Those three defaults
/// are the tokens that mean "no choice", so they are exactly what the person's
/// settings replace: an answer that draws in the default red draws in the
/// configured colour instead, which is the fix for a red line nobody can see
/// on their own editor theme. A token the model did choose is honoured.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnnotationSettings {
    /// A colour token from [`PALETTE`]; anything else reads as the default.
    #[serde(default = "default_color")]
    pub color: String,
    /// A width token from [`STROKE_WIDTHS`]; anything else reads as the
    /// default.
    #[serde(default = "default_width")]
    pub width: String,
    /// How long a drawing stays, in ms, kept inside the sidecar's own bounds.
    #[serde(default = "default_ttl_ms")]
    pub ttl_ms: u64,
}

impl Default for AnnotationSettings {
    fn default() -> Self {
        Self {
            color: default_color(),
            width: default_width(),
            ttl_ms: default_ttl_ms(),
        }
    }
}

impl AnnotationSettings {
    /// Resets a token that is not in the palette/width table to its default
    /// and keeps the lifetime inside the bounds the sidecar enforces, so a
    /// hand-edited `settings.json` cannot configure a colour that does not
    /// exist or a drawing that never expires.
    pub fn normalize(&mut self) {
        if palette_color(&self.color).is_none() {
            self.color = default_color();
        }
        if stroke_width_pt(&self.width).is_none() {
            self.width = default_width();
        }
        self.ttl_ms = self.ttl_ms.clamp(MIN_TTL_MS, MAX_TTL_MS);
    }

    /// The style one op is drawn in: the person's colour, width and lifetime
    /// where the op omitted the field, the model's own choice where it named
    /// one (including the token that happens to equal the default), and the
    /// configured style for a token the palette cannot resolve.
    pub fn resolve(&self, op: &DrawOp) -> ResolvedStyle {
        let colour_token = op.color.as_deref().unwrap_or(&self.color);
        let color = palette_color(colour_token)
            .or_else(|| palette_color(&self.color))
            .unwrap_or(PALETTE[0].1);

        let width_token = op.width.as_deref().unwrap_or(&self.width);
        let width_pt = stroke_width_pt(width_token)
            .or_else(|| stroke_width_pt(&self.width))
            .unwrap_or(STROKE_WIDTHS[1].1);

        let ttl_ms = op
            .ttl_ms
            .unwrap_or(self.ttl_ms)
            .clamp(MIN_TTL_MS, MAX_TTL_MS);

        ResolvedStyle {
            color,
            width_pt,
            ttl_ms,
        }
    }
}

/// One draw operation as the sidecar emits it (`annotations.py`). Only the
/// fields the shape uses are populated; the parser has already validated the
/// vocabulary and ranges before this reaches the shell. Unknown fields are
/// refused so the shell's schema stays as closed as the parser's.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DrawOp {
    pub shape: String,
    /// `None` when the model did not choose a colour; an explicit token
    /// (even `red`) is kept so it survives the person's settings.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub width: Option<String>,
    #[serde(default)]
    pub ttl_ms: Option<u64>,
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
/// every other point, then clamped so the text (including its rightward
/// extent and the ascent above the baseline) stays inside the display bounds.
pub fn label_baseline(
    text: &str,
    at: NormalisedPoint,
    capture_cg: Rect,
    display: DisplayBounds,
) -> Point {
    let (x, y) = map_point(at, capture_cg, display);
    let (sx, sy, sw, sh) = display.screen_ns;
    let text_width = text.chars().count() as f64 * LABEL_GLYPH_WIDTH;
    let min_x = sx + LABEL_PADDING;
    let max_x = (sx + sw - LABEL_PADDING - text_width).max(min_x);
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
        "label" => {
            let text = op.text.clone()?;
            Some(MappedOp::Label {
                baseline: label_baseline(&text, op.at?, capture_cg, display),
                text,
            })
        }
        _ => None,
    }
}

/// How long the tail of an op's lifetime is spent fading to zero, in ms. The
/// op is drawn at full opacity until this window, then ramps linearly to zero
/// and is removed at its `ttl_ms`.
pub const FADE_MS: u64 = 300;

/// One op the layer is holding, with the clock reading when it was drawn and
/// the lifetime resolved from its style (R5).
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledOp {
    pub op: MappedOp,
    pub style: ResolvedStyle,
    pub born_ms: u64,
    pub ttl_ms: u64,
}

/// What the layer paints for one frame: an op still alive with the opacity its
/// remaining lifetime gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedOp {
    pub op: MappedOp,
    pub style: ResolvedStyle,
    pub opacity: f64,
}

/// One frame of the annotation layer. `cleared` is true on the frame where the
/// last op expires (or on `clear`), so the layer takes itself down instead of
/// leaving an empty window over the user's screen.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerFrame {
    pub ops: Vec<RenderedOp>,
    pub cleared: bool,
}

/// Opacity of an op at `elapsed_ms` into its `ttl_ms`: full until the final
/// `FADE_MS`, then linear to zero at the deadline, and gone at/after it.
pub fn op_opacity(elapsed_ms: u64, ttl_ms: u64) -> f64 {
    if elapsed_ms >= ttl_ms {
        return 0.0;
    }
    let remaining = ttl_ms - elapsed_ms;
    if remaining >= FADE_MS {
        1.0
    } else {
        remaining as f64 / FADE_MS as f64
    }
}

/// The layer's lifetime state: ops carry their ttl, fade over the final
/// `FADE_MS`, are removed at the deadline, and the layer reports cleared once
/// nothing is left; `clear` drops everything immediately (R6).
#[derive(Debug, Clone, Default)]
pub struct AnnotationLayerState {
    ops: Vec<ScheduledOp>,
    now_ms: u64,
}

impl AnnotationLayerState {
    pub fn new(now_ms: u64) -> Self {
        Self {
            ops: Vec::new(),
            now_ms,
        }
    }

    /// Schedules an op at the layer's current clock reading.
    pub fn add(&mut self, op: MappedOp, style: ResolvedStyle) {
        self.add_at(op, style, self.now_ms);
    }

    /// Schedules an op with an explicit birth time, clamped to the same bounds
    /// the parser and settings enforce.
    pub fn add_at(&mut self, op: MappedOp, style: ResolvedStyle, born_ms: u64) {
        let ttl_ms = style.ttl_ms.clamp(MIN_TTL_MS, MAX_TTL_MS);
        self.ops.push(ScheduledOp {
            op,
            style,
            born_ms,
            ttl_ms,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Advances the layer clock to `now_ms`, drops every op whose lifetime has
    /// elapsed, and returns the frame still visible with its fade opacity.
    /// `cleared` is true only on the frame that empties the layer, so a caller
    /// hides the window once instead of on every later tick.
    pub fn advance(&mut self, now_ms: u64) -> LayerFrame {
        self.now_ms = now_ms;
        let before = self.ops.len();
        self.ops
            .retain(|scheduled| now_ms.saturating_sub(scheduled.born_ms) < scheduled.ttl_ms);
        let ops = self
            .ops
            .iter()
            .map(|scheduled| {
                let elapsed = now_ms.saturating_sub(scheduled.born_ms);
                RenderedOp {
                    op: scheduled.op.clone(),
                    style: scheduled.style,
                    opacity: op_opacity(elapsed, scheduled.ttl_ms),
                }
            })
            .collect();
        let cleared = before > 0 && self.ops.is_empty();
        LayerFrame { ops, cleared }
    }

    /// Clears every op immediately, the ⌥⇧D path: no fade, no waiting for the
    /// ttl, and the returned frame tells the caller the layer is now empty.
    pub fn clear(&mut self) -> LayerFrame {
        self.ops.clear();
        LayerFrame {
            ops: Vec::new(),
            cleared: true,
        }
    }
}

/// Clears the annotation layer immediately (⌥⇧D): tells the layer's page to
/// drop every op and hides the window so nothing is left over the screen.
pub fn clear_layer(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::{Emitter, Manager};
    if let Some(win) = app.get_webview_window(ANNOTATION_LAYER_LABEL) {
        let _ = app.emit_to(
            ANNOTATION_LAYER_LABEL,
            "annotations:clear",
            serde_json::json!({}),
        );
        win.hide()
            .map_err(|e| format!("annotations: hide layer: {e}"))?;
    }
    Ok(())
}

fn parse_display_id(raw: &str) -> Option<u32> {
    raw.trim().parse::<u32>().ok()
}

#[cfg(target_os = "macos")]
fn capture_monitor() -> Result<xcap::Monitor, String> {
    let wanted = crate::ask::CURRENT_CAPTURE
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().and_then(|c| parse_display_id(&c.display_id)));
    if let Some(id) = wanted {
        if let Ok(monitors) = xcap::Monitor::all() {
            if let Some(monitor) = monitors.into_iter().find(|m| m.id().ok() == Some(id)) {
                return Ok(monitor);
            }
        }
    }
    let (cx, cy) = crate::capture::cursor_point();
    xcap::Monitor::from_point(cx, cy).map_err(|e| format!("annotations: no display: {e}"))
}

/// Builds (or raises) the annotation layer window on the display the capture
/// came from, or the cursor's display when no capture is held. It is
/// transparent, above full-screen apps, click-through and never focused —
/// `LayerWindow` is the single description the builder reads.
#[cfg(target_os = "macos")]
pub fn show_layer(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    // R3: the layer belongs on the display the capture came from, not
    // whichever display the pointer happens to be on now. Fall back to the
    // cursor display when no capture is held (or its id is not a display).
    // `Monitor` geometry comes from macOS `CGDisplayBounds`, so x/y/width/
    // height are already the AppKit logical points the window builder takes.
    let monitor = capture_monitor()?;
    let x = monitor.x().map_err(|e| e.to_string())? as f64;
    let y = monitor.y().map_err(|e| e.to_string())? as f64;
    let w = monitor.width().map_err(|e| e.to_string())? as f64;
    let h = monitor.height().map_err(|e| e.to_string())? as f64;

    let spec = ANNOTATION_LAYER_WINDOW;
    if let Some(win) = app.get_webview_window(ANNOTATION_LAYER_LABEL) {
        win.set_position(tauri::LogicalPosition::new(x, y))
            .map_err(|e| format!("annotations: layer move: {e}"))?;
        win.set_size(tauri::LogicalSize::new(w, h))
            .map_err(|e| format!("annotations: layer resize: {e}"))?;
        crate::panel::raise_above_fullscreen(app, &win, ANNOTATION_LAYER_LABEL, None);
        return Ok(());
    }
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

/// What the read-aloud path says for one answer while its drawing is up (R7),
/// or `None` when there is nothing to say.
///
/// The explanation is the sentence, and a label is the drawing's own word for
/// the thing the sentence just pointed at, so the labels are spoken after the
/// explanation **in the order the ops are drawn** — the eye reads them in that
/// order, so the voice may not reorder them by shape or by position. Only a
/// label the layer will actually draw is narrated: a shape with no text says
/// nothing the sentence does not already say, a label without a point to sit at
/// is refused by [`map_op`], and a shape outside the vocabulary is refused too
/// — the voice names what is on the screen and nothing else.
///
/// `read_aloud` is the setting, passed in rather than loaded, so the whole plan
/// is one pure function a test can call on a machine with no audio.
pub fn speech_for(read_aloud: bool, answer: &str, ops: &[DrawOp]) -> Option<String> {
    if !read_aloud {
        return None;
    }
    let prose = answer.trim();
    let labels: Vec<&str> = ops
        .iter()
        .filter(|op| op.shape == "label" && op.at.is_some())
        .filter_map(|op| op.text.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect();
    match (prose.is_empty(), labels.is_empty()) {
        (true, true) => None,
        (false, true) => Some(prose.to_string()),
        (true, false) => Some(sentence_run(&labels)),
        (false, false) => Some(format!("{prose}\n{}", sentence_run(&labels))),
    }
}

/// One phrase per label, in the order given, as the speech path reads it: a
/// full stop after each, so the drawing's words are not run into each other.
fn sentence_run(labels: &[&str]) -> String {
    let mut said = String::new();
    for label in labels {
        if !said.is_empty() {
            said.push(' ');
        }
        said.push_str(label);
        said.push('.');
    }
    said
}

/// Speaks a completed answer, naming its drawing in draw order (R7). This is
/// the read-aloud path the panel already used — the settings gate and
/// [`crate::tts::speak_text`] — with the sentence the drawing belongs to
/// instead of the sentence alone.
pub fn speak_answer(app: &tauri::AppHandle, answer: &str, ops: &[DrawOp]) {
    let settings = crate::settings::load(app);
    if let Some(said) = speech_for(settings.read_aloud, answer, ops) {
        crate::tts::speak_text(app, &said);
    }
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
        // The capture sits at the display's top-left corner (CG 100,100) and
        // is 200×300pt. Its bottom edge is 300pt below the screen's CG top
        // (the screen itself starts at CG y=100); through the panel's flip
        // that edge lands at AppKit y 700.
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
        let top = label_baseline("the hypotenuse", [0.5, 0.0], full_capture_cg, display);
        let bottom = label_baseline("the hypotenuse", [0.5, 1.0], full_capture_cg, display);
        assert!(top.0 >= 100.0 && top.0 <= 1540.0);
        assert!(top.1 >= 100.0 && top.1 + LABEL_ASCENT <= 1000.0);
        assert!(bottom.0 >= 100.0 && bottom.0 <= 1540.0);
        assert!(bottom.1 >= 100.0 && bottom.1 + LABEL_ASCENT <= 1000.0);

        // A long label anchored at the right edge is clamped leftward by its
        // estimated width, not only by its baseline point, so the text still
        // fits on the display.
        let long = "this label is long enough to run off the right edge of the display";
        let right = label_baseline(long, [1.0, 0.5], full_capture_cg, display);
        assert!(
            right.0 + long.chars().count() as f64 * LABEL_GLYPH_WIDTH
                <= 100.0 + 1440.0 - LABEL_PADDING + 1e-9,
            "label extends past the display's right edge"
        );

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
    fn draw_ops_refuse_unknown_fields() {
        // The sidecar's parser uses `extra="forbid"`; the shell refuses the
        // same payloads so an extra key cannot slip past one schema only.
        let valid: Result<DrawOp, _> = serde_json::from_value(serde_json::json!({
            "shape": "arrow",
            "start": [0.1, 0.2],
            "end": [0.8, 0.9]
        }));
        assert!(valid.is_ok());

        let unknown: Result<DrawOp, _> = serde_json::from_value(serde_json::json!({
            "shape": "arrow",
            "start": [0.1, 0.2],
            "end": [0.8, 0.9],
            "svg": "<svg/>"
        }));
        assert!(unknown.is_err(), "an unknown field is refused");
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

    /// R5: the person chooses the colour, the stroke width and the lifetime;
    /// they survive a trip through `settings.json`; and every token R1 can emit
    /// maps to a real value. A line the user cannot see against their own theme
    /// is a line that is not there.
    #[test]
    fn annotation_style_round_trips_through_settings() {
        use crate::settings::Settings;

        // Defaults: red, medium, six seconds — the same three values the
        // sidecar's parser fills in, so an unconfigured profile draws exactly
        // what the model asked for.
        let defaults = Settings::default();
        assert_eq!(
            defaults.annotation,
            AnnotationSettings {
                color: "red".to_string(),
                width: "medium".to_string(),
                ttl_ms: 6_000,
            }
        );
        assert_eq!(defaults.annotation.color, DEFAULT_COLOR_TOKEN);
        assert_eq!(defaults.annotation.width, DEFAULT_WIDTH_TOKEN);
        assert_eq!(defaults.annotation.ttl_ms, DEFAULT_TTL_MS);

        // What the settings window wrote comes back unchanged.
        let mut configured = Settings::default();
        configured.annotation = AnnotationSettings {
            color: "amber".to_string(),
            width: "thick".to_string(),
            ttl_ms: 9_000,
        };
        let text = serde_json::to_string(&configured).unwrap();
        assert!(
            text.contains("\"annotation\""),
            "the style is persisted: {text}"
        );
        let mut back: Settings = serde_json::from_str(&text).unwrap();
        back.normalize();
        assert_eq!(back.annotation, configured.annotation);

        // A settings.json written before the key existed loads with the
        // defaults, not as `Settings::default()` that loses every other
        // choice.
        let legacy: Settings =
            serde_json::from_str(r#"{"theme":"night","read_aloud":true}"#).unwrap();
        assert_eq!(legacy.theme, "night");
        assert!(legacy.read_aloud);
        assert_eq!(legacy.annotation, AnnotationSettings::default());

        // A token that is not in the palette, or a width that is not one of
        // three, reads as the default instead of a colour the layer cannot
        // paint; a lifetime outside the sidecar's bounds is clamped, not kept.
        let mut nonsense = Settings::default();
        nonsense.annotation = AnnotationSettings {
            color: "chartreuse".to_string(),
            width: "hairline".to_string(),
            ttl_ms: 5,
        };
        nonsense.normalize();
        assert_eq!(nonsense.annotation.color, "red");
        assert_eq!(nonsense.annotation.width, "medium");
        assert_eq!(nonsense.annotation.ttl_ms, MIN_TTL_MS);
        nonsense.annotation.ttl_ms = u64::MAX;
        nonsense.normalize();
        assert_eq!(nonsense.annotation.ttl_ms, MAX_TTL_MS);

        // Every colour token R1 can emit maps to a real colour, and the
        // palette is closed: nothing outside it resolves.
        for token in ["red", "amber", "green", "blue", "white"] {
            let colour = palette_color(token).expect("a token R1 emits is in the palette");
            assert!((0.0..=1.0).contains(&colour.red), "{token} red is in range");
            assert!((0.0..=1.0).contains(&colour.green), "{token} green is in range");
            assert!((0.0..=1.0).contains(&colour.blue), "{token} blue is in range");
            assert!(colour.css().starts_with("rgb("), "{token} paints as CSS");
        }
        assert_eq!(palette_color("red").unwrap().css(), "rgb(230, 51, 48)");
        assert_eq!(palette_color("chartreuse"), None);
        assert_eq!(palette_color(""), None);
        assert_eq!(stroke_width_pt("thin"), Some(1.5));
        assert_eq!(stroke_width_pt("medium"), Some(3.0));
        assert_eq!(stroke_width_pt("thick"), Some(5.5));
        assert_eq!(stroke_width_pt("hairline"), None);

        // An op carrying the parser's defaults is drawn in the person's
        // style — that is what makes the setting do anything at all.
        let style = AnnotationSettings {
            color: "amber".to_string(),
            width: "thick".to_string(),
            ttl_ms: 9_000,
        };
        let default_op = op(serde_json::json!({
            "shape": "arrow",
            "start": [0.1, 0.2],
            "end": [0.8, 0.9]
        }));
        assert_eq!(
            style.resolve(&default_op),
            ResolvedStyle {
                color: palette_color("amber").unwrap(),
                width_pt: 5.5,
                ttl_ms: 9_000,
            }
        );

        // A token the model did choose is honoured as asked — including an
        // explicit default red, which the wire keeps distinct from omission.
        let chosen = DrawOp {
            color: Some("blue".to_string()),
            width: Some("thin".to_string()),
            ttl_ms: Some(4_000),
            ..default_op.clone()
        };
        assert_eq!(
            style.resolve(&chosen),
            ResolvedStyle {
                color: palette_color("blue").unwrap(),
                width_pt: 1.5,
                ttl_ms: 4_000,
            }
        );

        // Choosing the value that happens to equal the parser's default is
        // still a choice: an explicit `red` or 6000 survives the settings.
        let explicit_default = op(serde_json::json!({
            "shape": "arrow",
            "start": [0.1, 0.2],
            "end": [0.8, 0.9],
            "color": "red",
            "width": "medium",
            "ttl_ms": 6_000
        }));
        assert_eq!(
            style.resolve(&explicit_default),
            ResolvedStyle {
                color: palette_color("red").unwrap(),
                width_pt: 3.0,
                ttl_ms: 6_000,
            }
        );

        // An unconfigured profile draws the op exactly as it asked.
        assert_eq!(
            defaults.annotation.resolve(&default_op),
            ResolvedStyle {
                color: palette_color("red").unwrap(),
                width_pt: 3.0,
                ttl_ms: 6_000,
            }
        );

        let explicit_red = DrawOp {
            color: Some("red".to_string()),
            ..default_op.clone()
        };
        assert_eq!(
            style.resolve(&explicit_red).color,
            palette_color("red").unwrap(),
            "an explicit red is the model's choice, not an omitted colour"
        );

        // A stale sidecar's unknown token is the configured style, not a
        // drawing the layer cannot paint, and an out-of-bounds lifetime is
        // clamped to the bound the parser would have enforced.
        let stale = DrawOp {
            color: Some("magenta".to_string()),
            width: Some("fat".to_string()),
            ttl_ms: Some(1),
            ..default_op
        };
        assert_eq!(
            style.resolve(&stale),
            ResolvedStyle {
                color: palette_color("amber").unwrap(),
                width_pt: 5.5,
                ttl_ms: MIN_TTL_MS,
            }
        );
    }

    /// R6: an op fades out over the tail of its lifetime and is removed at its
    /// deadline; the layer reports cleared when the last one goes so the empty
    /// window comes down; ⌥⇧D drops everything immediately.
    #[test]
    fn annotations_expire_after_their_ttl() {
        let display = DisplayBounds {
            screen_cg: (0.0, 0.0, 1440.0, 900.0),
            screen_ns: (0.0, 0.0, 1440.0, 900.0),
        };
        let capture_cg = (0.0, 0.0, 1440.0, 900.0);
        let style = |ttl_ms| ResolvedStyle {
            color: palette_color("red").unwrap(),
            width_pt: 3.0,
            ttl_ms,
        };
        let arrow = map_op(
            &op(serde_json::json!({
                "shape": "arrow",
                "start": [0.1, 0.1],
                "end": [0.9, 0.9]
            })),
            capture_cg,
            display,
        )
        .expect("an arrow maps");
        let label = map_op(
            &op(serde_json::json!({
                "shape": "label",
                "at": [0.5, 0.5],
                "text": "the hypotenuse"
            })),
            capture_cg,
            display,
        )
        .expect("a label maps");

        let mut layer = AnnotationLayerState::new(0);
        layer.add_at(arrow.clone(), style(1_000), 0);
        layer.add_at(label.clone(), style(2_000), 0);

        // Both ops are painted at full opacity when they arrive.
        let start = layer.advance(0);
        assert_eq!(start.ops.len(), 2);
        assert!(start.ops.iter().all(|rendered| rendered.opacity == 1.0));
        assert!(!start.cleared);

        // Before the fade window opens, both are still at full opacity.
        let steady = layer.advance(1_000 - FADE_MS - 1);
        assert_eq!(steady.ops.len(), 2);
        assert!(steady.ops.iter().all(|rendered| rendered.opacity == 1.0));

        // Inside the fade window the shorter-lived op ramps toward zero while
        // the longer-lived one is still at full opacity.
        let fading = layer.advance(1_000 - FADE_MS / 2);
        let fading_arrow = fading
            .ops
            .iter()
            .find(|rendered| rendered.op == arrow)
            .expect("the arrow is still fading");
        assert!(fading_arrow.opacity > 0.0 && fading_arrow.opacity < 1.0);
        let steady_label = fading
            .ops
            .iter()
            .find(|rendered| rendered.op == label)
            .expect("the label is still alive");
        assert_eq!(steady_label.opacity, 1.0);

        // At its ttl the first op is gone; the layer is not cleared while the
        // second still has time left.
        let after_first = layer.advance(1_000);
        assert_eq!(after_first.ops.len(), 1);
        assert_eq!(after_first.ops[0].op, label);
        assert!(!after_first.cleared);

        // When the last op's lifetime elapses the frame is empty and reports
        // cleared, so the layer takes itself down instead of leaving an empty
        // window over the user's screen.
        let after_last = layer.advance(2_000);
        assert!(after_last.ops.is_empty());
        assert!(after_last.cleared);
        assert!(layer.is_empty());

        // ⌥⇧D clears every op immediately, without waiting for any ttl.
        assert_eq!(
            crate::hotkeys::DISMISS_ACCELERATOR,
            "Alt+Shift+D",
            "the clear shortcut is ⌥⇧D"
        );
        let mut layer = AnnotationLayerState::new(0);
        layer.add_at(arrow, style(1_000), 0);
        let cleared = layer.clear();
        assert!(cleared.ops.is_empty());
        assert!(cleared.cleared);
        assert!(layer.is_empty());
    }

    /// R7: the voice follows the drawing. The explanation is spoken through the
    /// read-aloud path, and every label is named in the order its op is drawn,
    /// so the audio cannot disagree with the picture about sequence — and an op
    /// the layer would not draw is not narrated either.
    #[test]
    fn annotations_speak_in_draw_order() {
        let arrow = op(serde_json::json!({
            "shape": "arrow",
            "start": [0.0, 0.0],
            "end": [1.0, 1.0]
        }));
        let label = |text: &str, at: Option<[f64; 2]>| DrawOp {
            shape: "label".to_string(),
            at,
            text: Some(text.to_string()),
            ..arrow.clone()
        };
        let answer = "It is the side opposite the right angle.";
        // A label, a shape with nothing to say, then a second label: the order
        // the sidecar emitted them in, which is the order they appear.
        let ops = vec![
            label("hypotenuse", Some([0.2, 0.3])),
            arrow.clone(),
            label("shortest side", Some([0.6, 0.7])),
        ];

        // Read-aloud off says nothing, however good the drawing is.
        assert_eq!(speech_for(false, answer, &ops), None);

        // On: the explanation first, then each label in draw order — the later
        // label is never spoken before the earlier one, and nothing is sorted
        // by shape or by where it sits on the screen.
        let said = speech_for(true, answer, &ops).expect("read-aloud on says the answer");
        assert!(said.starts_with(answer), "the explanation comes first: {said}");
        let first = said.find("hypotenuse").expect("the first label is named");
        let second = said.find("shortest side").expect("the second label is named");
        assert!(first < second, "labels are spoken out of draw order: {said}");
        assert_eq!(said, format!("{answer}\nhypotenuse. shortest side."));

        // A shape with no text is drawn, not narrated: the drawing says nothing
        // the explanation does not already say.
        assert_eq!(
            speech_for(true, answer, &[arrow.clone()]).as_deref(),
            Some(answer)
        );

        // An op the layer refuses is not narrated: a shape outside the
        // vocabulary, and a label with no point to sit at, add nothing to the
        // voice because neither adds anything to the screen.
        let undrawn = vec![
            DrawOp {
                shape: "triangle".to_string(),
                text: Some("not a shape".to_string()),
                ..arrow.clone()
            },
            label("nowhere", None),
        ];
        assert_eq!(
            speech_for(true, answer, &undrawn).as_deref(),
            Some(answer)
        );

        // Words with no explanation still name the drawing, without a separator
        // left over from the sentence that is not there.
        let labels_only = vec![
            label("hypotenuse", Some([0.2, 0.3])),
            label("shortest side", Some([0.6, 0.7])),
        ];
        assert_eq!(
            speech_for(true, "  ", &labels_only).as_deref(),
            Some("hypotenuse. shortest side.")
        );
        // And nothing at all to say is silence, not an empty utterance.
        assert_eq!(speech_for(true, "", &[arrow]), None);
    }

    #[test]
    fn capture_display_id_selects_the_capture_monitor() {
        // R3: the layer follows the capture's display; an absent or malformed
        // id falls back to the cursor display.
        assert_eq!(parse_display_id("1"), Some(1));
        assert_eq!(parse_display_id(" 2 "), Some(2));
        assert_eq!(parse_display_id(""), None);
        assert_eq!(parse_display_id("display-1"), None);
    }
}
