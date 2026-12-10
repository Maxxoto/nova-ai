//! Draw operations resolved onto the display the capture came from (R3 of
//! `docs/prd/annotate-the-screen.md`), and the style they are drawn in (R5).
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

/// The colour token the sidecar's parser fills in when the model does not
/// choose one (`annotations.py` `DrawOp.color`). It is therefore also the
/// token that means "no choice", which is what R5's configured colour replaces.
pub const DEFAULT_COLOR_TOKEN: &str = "red";

/// The width token the parser fills in — `DrawOp.width` in `annotations.py`.
pub const DEFAULT_WIDTH_TOKEN: &str = "medium";

/// The lifetime the parser fills in, and the same bounds it enforces: a copy
/// of `annotations.py`'s `DEFAULT_TTL_MS` / `MIN_TTL_MS` / `MAX_TTL_MS`, so the
/// shell's settings can never ask for a lifetime the sidecar refuses.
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
    /// where the op carries the parser's default token, the model's own choice
    /// where it named one, and the default palette entry for a token the
    /// palette cannot resolve.
    pub fn resolve(&self, op: &DrawOp) -> ResolvedStyle {
        let colour_token = if op.color == DEFAULT_COLOR_TOKEN {
            &self.color
        } else {
            &op.color
        };
        let color = palette_color(colour_token)
            .or_else(|| palette_color(&self.color))
            .unwrap_or(PALETTE[0].1);

        let width_token = if op.width == DEFAULT_WIDTH_TOKEN {
            &self.width
        } else {
            &op.width
        };
        let width_pt = stroke_width_pt(width_token)
            .or_else(|| stroke_width_pt(&self.width))
            .unwrap_or(STROKE_WIDTHS[1].1);

        let ttl_ms = if op.ttl_ms == DEFAULT_TTL_MS {
            self.ttl_ms
        } else {
            op.ttl_ms
        }
        .clamp(MIN_TTL_MS, MAX_TTL_MS);

        ResolvedStyle {
            color,
            width_pt,
            ttl_ms,
        }
    }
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

/// How long an op takes to fade once its lifetime is nearly over, in
/// milliseconds. The op is drawn at full strength until `ttl_ms - FADE_MS`,
/// then its alpha falls in a straight line to nothing at `ttl_ms`: a drawing
/// that disappears between two frames reads as a glitch, not as an answer that
/// has had its time.
pub const FADE_MS: u64 = 450;

/// The longest the fade driver sleeps between two alpha steps while something
/// is fading — 30 alpha steps a second, expensive enough to notice and short
/// enough that the fade is a fade.
pub const FADE_FRAME_MS: u64 = 33;

/// One op with the instant it stops being drawn: `expires_at_ms` on the same
/// clock the driver counts with, never a duration the driver has to hold.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedOp {
    pub op: MappedOp,
    /// `shown_at_ms + ttl_ms` — the op is gone at this instant.
    pub expires_at_ms: u64,
}

/// What the layer is drawing, and when each op stops (R6 of
/// `docs/prd/annotate-the-screen.md`).
///
/// The state owns no clock: every question takes `now_ms`, so one test steps a
/// whole lifetime without sleeping, and the driver that owns the window asks
/// the same questions with [`now_ms`]. A permanent scrawl over the user's own
/// screen is the failure this type exists to make impossible.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveAnnotations {
    ops: Vec<TimedOp>,
    /// Set by [`LiveAnnotations::clear`] — ⌥⇧D — so a drawing is gone even
    /// when the clock says it still had time left.
    cleared: bool,
}

impl LiveAnnotations {
    /// The ops a run draws now, each timed from its own lifetime. The lifetime
    /// is clamped to the bounds the sidecar's parser enforces, so a stale op
    /// cannot ask for a lifetime of zero or of a week.
    pub fn shown(ops: Vec<MappedOp>, now_ms: u64) -> LiveAnnotations {
        LiveAnnotations {
            ops: ops
                .into_iter()
                .map(|op| TimedOp {
                    expires_at_ms: now_ms
                        + op.ttl_ms.clamp(MIN_TTL_MS, MAX_TTL_MS),
                    op,
                })
                .collect(),
            cleared: false,
        }
    }

    /// The ops still being drawn, in the order the sidecar emitted them.
    pub fn ops(&self) -> &[TimedOp] {
        &self.ops
    }

    /// Nothing left to draw: cleared, or every op's lifetime has elapsed. This
    /// is the point the layer is hidden instead of left as a transparent window
    /// over the screen.
    pub fn is_empty_at(&self, now_ms: u64) -> bool {
        self.cleared || self.ops.iter().all(|timed| now_ms >= timed.expires_at_ms)
    }

    /// The layer's own alpha at `now_ms`: full while every op is still inside
    /// its lifetime, then the strongest op's fading alpha — an op that has
    /// already gone does not make the layer transparent while a later one is
    /// still being read.
    pub fn opacity_at(&self, now_ms: u64) -> f64 {
        if self.cleared {
            return 0.0;
        }
        self.ops
            .iter()
            .map(|timed| op_opacity(timed.expires_at_ms, now_ms))
            .fold(0.0, f64::max)
    }

    /// Milliseconds the driver may sleep before the layer's alpha changes
    /// again: until the next op starts fading, or one fading frame while
    /// something is already fading. `0` means nothing is left — hide, stop.
    pub fn next_frame_ms(&self, now_ms: u64) -> u64 {
        if self.is_empty_at(now_ms) {
            return 0;
        }
        self.ops
            .iter()
            .filter(|timed| now_ms < timed.expires_at_ms)
            .map(|timed| {
                let fade_start = timed.expires_at_ms.saturating_sub(FADE_MS);
                if now_ms < fade_start {
                    fade_start - now_ms
                } else {
                    FADE_FRAME_MS
                }
            })
            .min()
            .unwrap_or(0)
            .max(1)
    }

    /// ⌥⇧D: gone at once, without waiting out a lifetime the person does not
    /// want to look at.
    pub fn clear(&mut self) {
        self.ops.clear();
        self.cleared = true;
    }
}

/// One op's alpha: opaque until its fade starts, then a straight line to zero
/// at its expiry, and zero from then on.
fn op_opacity(expires_at_ms: u64, now_ms: u64) -> f64 {
    if now_ms >= expires_at_ms {
        return 0.0;
    }
    let left = expires_at_ms - now_ms;
    if left >= FADE_MS {
        1.0
    } else {
        left as f64 / FADE_MS as f64
    }
}

/// The clock the layer's lifetimes are measured on: wall-clock milliseconds,
/// the same unit the op's `ttl_ms` is written in.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or(0)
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
/// is refused by [`DisplayMap::map`], and a shape outside [`SHAPES`] is refused
/// too — the voice names what is on the screen and nothing else.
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

/// One phrase per label, in the order given, as the sentence `say` reads: a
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

/// The ops the layer is drawing right now. One value for the whole process,
/// because the layer is one window: a second answer replaces the first instead
/// of drawing a second set underneath it.
static LIVE: std::sync::Mutex<Option<LiveAnnotations>> = std::sync::Mutex::new(None);

/// Which answer is being drawn. Every [`present`] and every [`clear_now`]
/// bumps it, so a fade driver left over from the previous answer notices it has
/// been superseded and stops instead of hiding a layer a newer answer just
/// showed.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn live() -> std::sync::MutexGuard<'static, Option<LiveAnnotations>> {
    LIVE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Shows `ops` on the layer and starts their lifetime (R6). The window appears
/// at full alpha and the driver below fades it as the ops expire, hiding it the
/// moment nothing is left. Replaces whatever was drawn before.
pub fn present(app: &tauri::AppHandle, ops: Vec<MappedOp>) -> Result<(), String> {
    let generation = GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    *live() = Some(LiveAnnotations::shown(ops, now_ms()));
    show_layer(app)?;
    spawn_driver(app.clone(), generation);
    Ok(())
}

/// ⌥⇧D: clear the layer now, whatever lifetime the ops still had. Wired to the
/// dismiss hotkey beside the panel, because a drawing with time left on it is
/// still something the person may want off their screen immediately.
pub fn clear_now(app: &tauri::AppHandle) {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(state) = live().as_mut() {
        state.clear();
    }
    hide_layer(app);
}

/// The fade driver: one thread per answer that owns nothing but the questions
/// «is there anything left to draw, and at what alpha». It sleeps until the next
/// alpha change, which is why a six-second answer costs a handful of wake-ups
/// rather than a spinner.
fn spawn_driver(app: tauri::AppHandle, generation: u64) {
    std::thread::spawn(move || loop {
        if GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return;
        }
        let now = now_ms();
        let (empty, alpha, wait) = match live().as_ref() {
            None => (true, 0.0, 0),
            Some(state) => (
                state.is_empty_at(now),
                state.opacity_at(now),
                state.next_frame_ms(now),
            ),
        };
        if empty {
            // Nothing left: the layer is hidden, not left as an invisible
            // window over the screen.
            set_layer_alpha(&app, 0.0);
            hide_layer(&app);
            return;
        }
        set_layer_alpha(&app, alpha);
        std::thread::sleep(std::time::Duration::from_millis(wait));
    });
}

/// The layer window's alpha, applied on the main thread — `setAlphaValue:` is
/// AppKit's, and the fade is a line of these calls.
#[cfg(target_os = "macos")]
fn set_layer_alpha(app: &tauri::AppHandle, alpha: f64) {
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
                let (): () = objc2::msg_send![&*ns_win, setAlphaValue: alpha];
            }));
            if let Err(e) = result {
                eprintln!("ruoxi: annotation layer alpha caught ObjC exception: {e:?}");
            }
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn set_layer_alpha(_app: &tauri::AppHandle, _alpha: f64) {}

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

    /// R5: the person chooses the colour, the stroke width and the lifetime;
    /// they survive a trip through `settings.json`; and every token R1 can emit
    /// map to a real value. A line the user cannot see against their own theme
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
        let default_op = arrow([0.1, 0.2], [0.8, 0.9]);
        assert_eq!(
            style.resolve(&default_op),
            ResolvedStyle {
                color: palette_color("amber").unwrap(),
                width_pt: 5.5,
                ttl_ms: 9_000,
            }
        );

        // A token the model did choose is honoured as asked.
        let chosen = DrawOp {
            color: "blue".to_string(),
            width: "thin".to_string(),
            ttl_ms: 4_000,
            ..arrow([0.1, 0.2], [0.8, 0.9])
        };
        assert_eq!(
            style.resolve(&chosen),
            ResolvedStyle {
                color: palette_color("blue").unwrap(),
                width_pt: 1.5,
                ttl_ms: 4_000,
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

        // A stale sidecar's unknown token is the configured style, not a
        // drawing the layer cannot paint, and an out-of-bounds lifetime is
        // clamped to the bound the parser would have enforced.
        let stale = DrawOp {
            color: "magenta".to_string(),
            width: "fat".to_string(),
            ttl_ms: 1,
            ..arrow([0.1, 0.2], [0.8, 0.9])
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

    /// R6: a drawing has a lifetime and then it is gone; ⌥⇧D takes it away
    /// before that. The whole lifetime is stepped here on a caller-supplied
    /// clock, so the test proves the fade and the clear without sleeping and
    /// without a window.
    #[test]
    fn annotations_expire_after_their_ttl() {
        let map = DisplayMap::from_cg(SCREEN_CG, SCREEN_CG, SCREEN_NS);
        let op = |ttl_ms: u64| MappedOp {
            geometry: Geometry::Arrow {
                start: (100.0, 100.0),
                end: (900.0, 700.0),
            },
            color: DEFAULT_COLOR_TOKEN.to_string(),
            width: DEFAULT_WIDTH_TOKEN.to_string(),
            ttl_ms,
        };
        let now = 1_000_000;

        // One six-second arrow: opaque while it has time, then a straight fade
        // over the last FADE_MS, then nothing at all.
        let live =
            LiveAnnotations::shown(vec![map.map(&arrow([0.1, 0.2], [0.8, 0.9])).unwrap()], now);
        assert_eq!(live.ops().len(), 1);
        assert!(!live.is_empty_at(now));
        assert_eq!(live.opacity_at(now), 1.0);
        assert_eq!(live.opacity_at(now + DEFAULT_TTL_MS / 2), 1.0);
        // The last millisecond still draws; the deadline itself does not.
        assert!(!live.is_empty_at(now + DEFAULT_TTL_MS - 1));
        assert_eq!(live.opacity_at(now + DEFAULT_TTL_MS - 1), 1.0 / FADE_MS as f64);
        // Halfway through the fade is half the alpha — the fade is a line, not
        // a switch that flips the drawing off.
        let half = live.opacity_at(now + DEFAULT_TTL_MS - FADE_MS / 2);
        assert!((half - 0.5).abs() < 1e-9, "halfway through the fade drew {half}");
        assert!(
            live.opacity_at(now + DEFAULT_TTL_MS - FADE_MS + FADE_FRAME_MS)
                < live.opacity_at(now + DEFAULT_TTL_MS - FADE_MS),
            "alpha falls as the deadline approaches"
        );
        // The lifetime elapsing clears the layer rather than leaving a window
        // over the screen: empty, transparent, and the driver told to stop.
        assert!(live.is_empty_at(now + DEFAULT_TTL_MS));
        assert_eq!(live.opacity_at(now + DEFAULT_TTL_MS), 0.0);
        assert_eq!(live.next_frame_ms(now + DEFAULT_TTL_MS), 0);
        assert!(live.is_empty_at(now + DEFAULT_TTL_MS + 60_000));

        // The driver's sleep is a frame at a time while fading and as long as
        // nothing is happening before that: a timeout never arrives late.
        assert_eq!(live.next_frame_ms(now), DEFAULT_TTL_MS - FADE_MS);
        assert_eq!(live.next_frame_ms(now + DEFAULT_TTL_MS), 0);

        // Two ops with different lifetimes: the short one going does not take
        // the long one off the screen, and the layer lives exactly as long as
        // the last of them.
        let two = LiveAnnotations::shown(vec![op(2_000), op(9_000)], now);
        assert!(!two.is_empty_at(now + 3_000), "the nine-second op is still up");
        assert_eq!(two.opacity_at(now + 3_000), 1.0);
        assert_eq!(two.next_frame_ms(now), 2_000 - FADE_MS);
        assert!(two.is_empty_at(now + 9_000));
        assert_eq!(two.opacity_at(now + 9_000), 0.0);

        // A lifetime the parser would never emit is clamped to its bounds, so
        // a stale sidecar cannot draw something that never leaves.
        let stale = LiveAnnotations::shown(vec![op(0), op(u64::MAX)], now);
        assert!(stale.is_empty_at(now + MAX_TTL_MS));

        // ⌥⇧D: gone at once, whatever lifetime was left — the state is empty on
        // the same clock that said the drawing still had seconds to live.
        let mut replaced = LiveAnnotations::shown(vec![op(2_000)], now);
        assert!(!replaced.is_empty_at(now));
        replaced.clear();
        assert!(replaced.is_empty_at(now));
        assert_eq!(replaced.opacity_at(now), 0.0);
        assert!(replaced.ops().is_empty());
        assert_eq!(replaced.next_frame_ms(now), 0);
    }

    /// R7: the voice follows the drawing. The explanation is spoken through the
    /// read-aloud path, and every label is named in the order its op is drawn,
    /// so the audio cannot disagree with the picture about sequence — and an op
    /// the layer would not draw is not narrated either.
    #[test]
    fn annotations_speak_in_draw_order() {
        let label = |text: &str, at: Option<[f64; 2]>| DrawOp {
            shape: "label".to_string(),
            at,
            text: Some(text.to_string()),
            ..arrow([0.0, 0.0], [1.0, 1.0])
        };
        let answer = "It is the side opposite the right angle.";
        // A label, a shape with nothing to say, then a second label: the order
        // the sidecar emitted them in, which is the order they appear.
        let ops = vec![
            label("hypotenuse", Some([0.2, 0.3])),
            arrow([0.1, 0.1], [0.9, 0.9]),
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

        // A shape with no text is drawn, not narrated: the drawing says nothing
        // the explanation does not already say.
        let shapes_only = vec![arrow([0.1, 0.1], [0.9, 0.9])];
        assert_eq!(speech_for(true, answer, &shapes_only).as_deref(), Some(answer));

        // An op the layer refuses is not narrated: a shape outside the
        // vocabulary, and a label with no point to sit at, add nothing to the
        // voice because neither adds anything to the screen.
        let undrawn = vec![
            DrawOp {
                shape: "triangle".to_string(),
                text: Some("not a shape".to_string()),
                ..arrow([0.0, 0.0], [1.0, 1.0])
            },
            label("nowhere", None),
        ];
        assert_eq!(speech_for(true, answer, &undrawn).as_deref(), Some(answer));

        // Words with no explanation still name the drawing, without a separator
        // left over from the sentence that is not there.
        assert_eq!(
            speech_for(true, "  ", &ops).as_deref(),
            Some("hypotenuse. shortest side.")
        );
        // And nothing at all to say is silence, not an empty utterance.
        assert_eq!(speech_for(true, "", &shapes_only), None);
    }
}
