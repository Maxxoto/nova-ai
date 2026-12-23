//! Capture-scoped voice ask (M2, RFC-0002 §4.4): while the result panel is
//! visible, push-to-talk asks about the capture on screen instead of opening
//! a fresh global question. Owns the one microphone slot both routes record
//! through — the global PTT consumer and the panel's ask commands — so the
//! input device can never be opened twice, plus the capture the panel shows.
//!
//! Event contract (Rust → UI): `panel:listening` when the ask recording
//! starts, `panel:transcribing` on release, `panel:transcript` with the STT
//! text just before `session.ask`, and `panel:ask_cancelled` whenever the ask
//! is dropped (Esc, hide, or empty speech).

use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::capture_store::CaptureRecord;

/// What a person sees when the engine itself declined the take. It says what
/// happened in their terms — the words were not heard — instead of naming a
/// log-probability they cannot act on, and it does not pretend the recording
/// was silent.
pub(crate) const GAVE_UP: &str =
    "I couldn't make out the words in that recording — try again, closer to the microphone.";

/// The capture the panel is showing; the ask is scoped to it. `scope` uses
/// the wire labels (`region` | `window` | `screen`), not the store's
/// `fullscreen` spelling.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentCapture {
    pub id: String,
    pub scope: String,
    /// Physical pixel size (the store's `w_px`/`h_px`).
    pub width: u32,
    pub height: u32,
    /// Capture origin in **CG global top-left** logical points — the space
    /// `CGDisplayBounds` and window bounds report. The flip to AppKit's
    /// bottom-up coords happens at the placement boundary in `panel.rs`
    /// (`flip_cg_to_appkit`); the two spaces are never mixed in between.
    pub origin_x: f64,
    pub origin_y: f64,
    /// Pixels per point at capture time; the on-screen (logical) extent is
    /// `width / scale` — see [`CurrentCapture::cg_rect`].
    pub scale: f64,
    pub display_id: String,
    /// The captured window's process id — the application this ask's answer
    /// would be written back into. `None` when the capture path never learned
    /// one (region, fullscreen, the system picker) or the record predates it.
    pub target_pid: Option<u32>,
    /// The box the user dragged, in physical pixels of the stored frame, when
    /// this is a region capture stored as the whole display with the selection
    /// marked. `None` for window/fullscreen captures and the system picker.
    pub selection: Option<crate::capture_store::Selection>,
    /// `true` when a capture hotkey, the region overlay or the system picker
    /// put this capture here, so the person chose it and the next unboxed ask
    /// asks about it. `false` when an unboxed ask took it: that capture answered
    /// the ask that took it, and the next ask must look at the screen again
    /// rather than answer about a frame from before the last question.
    pub held_by_user: bool,
}

impl CurrentCapture {
    fn safe_scale(&self) -> f64 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// The rect the person captured in CG global top-left logical points: the
    /// boxed selection inside a marked region frame, otherwise the whole stored
    /// frame (origin plus the physical size divided by the capture scale). The
    /// panel's "near" placement anchors against this. A degenerate scale
    /// (0/NaN from a corrupted sidecar) reads as 1× instead of producing
    /// infinities.
    pub fn cg_rect(&self) -> (f64, f64, f64, f64) {
        let scale = self.safe_scale();
        if let Some(selection) = self.selection {
            if selection.w > 0 && selection.h > 0 {
                return (
                    self.origin_x + selection.x as f64 / scale,
                    self.origin_y + selection.y as f64 / scale,
                    selection.w as f64 / scale,
                    selection.h as f64 / scale,
                );
            }
        }
        (
            self.origin_x,
            self.origin_y,
            self.width as f64 / scale,
            self.height as f64 / scale,
        )
    }
}

/// The capture the next ask attaches, set next to the `panel:capture` emit
/// and cleared by `panel::hide` so a dismissed panel never scopes an ask to a
/// stale id.
pub static CURRENT_CAPTURE: Mutex<Option<CurrentCapture>> = Mutex::new(None);

/// Shared recorder owner: `Some` while a recording (ask or global PTT) is in
/// flight, `None` otherwise. Both PTT routes take and stop through this slot.
pub static ASK_RECORDER: Mutex<Option<crate::voice::Recording>> = Mutex::new(None);

/// Explicit ask lifecycle. `Transcribing` covers `recording.stop()` + the
/// whisper call — the window where a cancel must suppress a late result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Recording,
    Transcribing,
}

/// What the next push-to-talk take starts (`docs/prd/research-from-the-panel.md`).
/// The mode lives beside the ask phase, defaults to Ask on launch and is never
/// persisted: a hidden saved Research mode would turn a later ordinary ask
/// into a 12-step research job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskMode {
    Ask,
    Research,
}

impl AskMode {
    fn parse(mode: &str) -> Result<Self, String> {
        match mode {
            "ask" => Ok(Self::Ask),
            "research" => Ok(Self::Research),
            other => Err(format!("unknown ask mode: {other}")),
        }
    }
}

/// Pure routing for a Research-mode transcript: the sidecar method and its
/// exact params. Ask mode never calls this helper; `finish_ask` keeps its
/// existing capture-scoped `unboxed_ask_for` path.
pub fn research_request(transcript: &str) -> (&'static str, Value) {
    ("research.start", json!({ "question": transcript }))
}

#[derive(Debug, Clone, Copy)]
struct AskState {
    phase: Phase,
    generation: u64,
    mode: AskMode,
    /// The mode captured when the current take was claimed and used on release,
    /// so choosing another mode while recording cannot change the finished take.
    take_mode: AskMode,
}

/// One mutex guards phase + generation + mode, so the PTT release, the Esc tap,
/// the hide path and the commands all read a single consistent value (the old
/// separate `ASK_ACTIVE` atomic allowed a release/cancel TOCTOU).
static ASK_STATE: Mutex<AskState> = Mutex::new(AskState {
    phase: Phase::Idle,
    generation: 0,
    mode: AskMode::Ask,
    take_mode: AskMode::Ask,
});

fn ask_slot() -> std::sync::MutexGuard<'static, AskState> {
    // A poisoned lock still owns a usable state; recover instead of panic.
    ASK_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `true` while an ask recording or transcription is in flight — the gate the
/// PTT release path and the Esc tap read.
pub fn is_active() -> bool {
    ask_slot().phase != Phase::Idle
}

/// Updates the mode the next take uses. Accepts only the two wire labels the
/// panel sends; anything else is refused and leaves the current mode alone.
pub fn set_ask_mode(mode: &str) -> Result<(), String> {
    let parsed = AskMode::parse(mode)?;
    ask_slot().mode = parsed;
    Ok(())
}

pub mod commands {
    /// Tauri boundary for the panel's Ask/Research choice. The command keeps the
    /// wire name `set_ask_mode` with `{ mode: "ask" | "research" }`.
    #[tauri::command]
    pub fn set_ask_mode(mode: String) -> Result<(), String> {
        super::set_ask_mode(&mode)
    }
}

/// Idle → Recording, bumping the generation. Pure, so tests pin the
/// cancel/finish interplay without a microphone or an app handle.
fn claim_ask(state: &mut AskState) -> Result<u64, String> {
    if state.phase != Phase::Idle {
        return Err("an ask is already in flight".to_string());
    }
    state.generation = state.generation.wrapping_add(1);
    state.phase = Phase::Recording;
    state.take_mode = state.mode;
    Ok(state.generation)
}

/// Recording → Transcribing; `Err` when no recording was claimed.
fn begin_transcribing(state: &mut AskState) -> Result<u64, String> {
    if state.phase != Phase::Recording {
        return Err("no active voice ask".to_string());
    }
    state.phase = Phase::Transcribing;
    Ok(state.generation)
}

/// Cancel/discard: bump the generation so an in-flight finish suppresses
/// itself, and report whether an ask was actually in flight.
fn cancel_state(state: &mut AskState) -> bool {
    let was_active = state.phase != Phase::Idle;
    state.generation = state.generation.wrapping_add(1);
    state.phase = Phase::Idle;
    was_active
}

/// Set Idle only when `generation` is still live, so a stale finish never
/// clobbers a newer ask.
fn settle(state: &mut AskState, generation: u64) {
    if state.generation == generation {
        state.phase = Phase::Idle;
    }
}

/// Whether the finish that owns `generation` may still emit its result.
fn generation_live(generation: u64) -> bool {
    ask_slot().generation == generation
}

/// Store-scope → wire-scope: the capture store says `fullscreen`, the panel
/// event contract says `screen`. Other scopes pass through unchanged.
pub fn scope_label(store_scope: &str) -> &str {
    match store_scope {
        "fullscreen" => "screen",
        other => other,
    }
}

/// R1: the capture an unboxed ask takes, from the scope the Settings switch
/// names. `None` when the person already holds a capture — one they took with
/// a capture hotkey, the region overlay or the picker — because that capture is
/// this ask's context. A capture an earlier ask took is not "held" here: the
/// next ask means "look at the screen now", so it takes a fresh one. Pure: the
/// loaded settings are an argument, and no store or screen is touched, so both
/// mappings are a unit test. `settings::load` normalises every other string to
/// `window` (`settings.rs`), so the fallback here is the stored default rather
/// than a third, unscoped branch.
pub fn unboxed_capture(
    settings: &crate::settings::Settings,
    held: bool,
) -> Option<crate::capture_store::Scope> {
    if held {
        return None;
    }
    Some(match settings.default_scope.as_str() {
        "fullscreen" => crate::capture_store::Scope::Fullscreen,
        _ => crate::capture_store::Scope::Window,
    })
}

/// R2: the capture an unboxed ask takes. Plans through [`unboxed_capture`],
/// takes the planned scope through `source` — the same `capture_window` /
/// `capture_fullscreen` pair the capture hotkeys call — inserts it under the
/// settings' retention policy in the store the capture worker uses, and makes
/// it the ask's capture, so `ask_params` carries exactly its id and the
/// caller's `panel:capture` carries [`capture_event`]'s row.
///
/// Both edges are arguments, so a test drives a `Captured` it built and a
/// `CaptureStore::open` on a temp directory instead of a screen, a permission
/// grant or an app handle. A refused grab returns `None` rather than an error:
/// the ask is still sent, unscoped.
pub fn take_unboxed_capture(
    settings: &crate::settings::Settings,
    source: &dyn Fn(
        crate::capture_store::Scope,
    ) -> Result<crate::capture::Captured, crate::capture::CaptureError>,
    store: &crate::capture_store::CaptureStore,
) -> Option<CaptureRecord> {
    // RFC-0017 R4: the switch gates the picture, never the question. A paused
    // ask carries no capture even when one was held before the flip.
    if crate::capture::admit(settings).is_err() {
        return None;
    }
    // R3: a live watch already holds the frames this ask answers from, so the
    // ask takes no screen capture of its own and writes no store row.
    if current_watch().is_some_and(|watch| !watch.frames.is_empty()) {
        return None;
    }
    let held = current_capture().is_some_and(|capture| capture.held_by_user);
    let scope = unboxed_capture(settings, held)?;
    let captured = match source(scope) {
        Ok(captured) => captured,
        Err(e) => {
            eprintln!("ruoxi: unboxed ask capture refused ({e}); asking unscoped");
            // A capture an earlier ask took is older than this question; it
            // must not scope an ask whose fresh grab was refused, or the answer
            // describes the frame from before the last question.
            drop_stale_capture();
            return None;
        }
    };
    // The origin travels beside the record (the store schema has no x/y), the
    // same way the capture worker carries it to the panel's placement.
    let origin = (captured.origin_x, captured.origin_y);
    // The policy is read per capture, so a tighter cap saved in Settings
    // bounds the very next insert — the capture worker's own rule.
    store.set_policy(settings.retention_policy());
    match store.insert(&crate::capture::to_new_capture(captured)) {
        Ok(outcome) => {
            set_capture(&outcome.record, origin, false);
            Some(outcome.record)
        }
        Err(e) => {
            eprintln!("ruoxi: unboxed ask capture store error: {e}");
            drop_stale_capture();
            None
        }
    }
}

/// Drops the capture a failed retake leaves behind, but never one the person
/// chose: a hotkey capture needs no store to be named, so a store problem must
/// not cost the ask its context.
fn drop_stale_capture() {
    if current_capture().is_some_and(|capture| !capture.held_by_user) {
        clear_current_capture();
    }
}

/// R1 on every route: the ask a voiced utterance sends, whichever PTT path
/// recorded it. The panel-hidden tray recording and the panel-visible one both
/// end here, so the default scope is applied to every ask instead of only to
/// the route that happens to have no panel on screen. At launch the mini panel
/// is already visible, so the panel route is the normal one — and it used to
/// build its payload straight from [`ask_params`], answering blind while the
/// switch said otherwise.
///
/// The rule is [`unboxed_capture`]'s: take the scope the settings name unless a
/// capture is already held, in which case that capture is this ask's context
/// and is not retaken. This is the only public way in: `unboxed_ask` below is
/// private, so a caller cannot shape an ask around the deployed policy
/// (PR #122 review, finding 6).
pub fn voiced_ask(
    settings: &crate::settings::Settings,
    transcript: &str,
    source: &dyn Fn(
        crate::capture_store::Scope,
    ) -> Result<crate::capture::Captured, crate::capture::CaptureError>,
    store: Option<&crate::capture_store::CaptureStore>,
) -> UnboxedAsk {
    unboxed_ask(settings, transcript, source, store)
}

/// R3: one unboxed ask, assembled from the settings it began with.
///
/// `unboxed_ask` hands it back so the caller can emit the record's
/// `panel:capture` and send `params` without rebuilding either.
pub struct UnboxedAsk {
    /// The `session.ask` params: transcript, this ask's `capture_ids`, the
    /// answer length, and the selection when there is one.
    pub params: Value,
    /// The capture this ask took; `None` when one was already held or the
    /// grab was refused (the ask is then sent unscoped).
    pub capture: Option<CaptureRecord>,
    /// Why this ask carries no capture (RFC-0017 R4): `Some(Paused)` while the
    /// capture switch is on, so the shell can tell the panel to name the pause
    /// instead of drawing a context row for a picture that was never taken.
    pub skipped: Option<crate::capture::CaptureRefusal>,
}

/// R3: builds an unboxed ask from settings the caller loaded *when the ask
/// begins*, not at app start — `run_ptt_transcription` calls
/// `settings::load(&handle)` inside its non-empty-transcript arm and passes
/// the result here, so a scope saved in Settings applies to this ask with no
/// relaunch, and a test can pass two settings and get two plans.
///
/// The capture half is [`take_unboxed_capture`] (R2); the payload half is
/// [`ask_params`] (which now reads the capture just taken) plus this ask's
/// length, so the route that has the panel hidden sends the same shape the
/// panel route does.
///
/// R4: a capture already held is asked about and not retaken — the plan is
/// `None`, so `source` is never called and no row is written, while the
/// payload still names the held capture. The store is `Option` because it is
/// only where a *taken* capture goes: a store that cannot open removes the
/// capture, never the answer, and never a capture the ask already holds.
///
/// Private on purpose: [`voiced_ask`] is the entry point every route shares,
/// and two public names for one ask would let a caller reach past it.
fn unboxed_ask(
    settings: &crate::settings::Settings,
    transcript: &str,
    source: &dyn Fn(
        crate::capture_store::Scope,
    ) -> Result<crate::capture::Captured, crate::capture::CaptureError>,
    store: Option<&crate::capture_store::CaptureStore>,
) -> UnboxedAsk {
    // RFC-0017 R4: read the switch at the ask itself. A paused switch refuses
    // the capture half before the source is reached, so no bitmap and no store
    // row exist; the question still leaves without any capture id.
    let skipped = crate::capture::admit(settings).err();
    // R2/R5: while live context is on and holds frames, an ask with no capture
    // the person chose is answered from the buffer. Taking an automatic
    // capture there would also write a row to the capture store the person did
    // not ask for, which is exactly what R5 forbids.
    let user_held = current_capture().is_some_and(|capture| capture.held_by_user);
    // Decide whether the buffer answers and snapshot its newest frames under
    // one lock read, so the pump cannot change the answer between the two
    // checks (PR #140 review finding 5). A buffer that is off, paused or
    // power-closed yields None and never leaks stale frames into an ask
    // (finding 1); a capture the person chose always wins (finding 3), and a
    // paused capture switch refuses both a fresh capture and the live buffer.
    let live_frames = if skipped.is_some() || user_held {
        None
    } else {
        crate::live_context::ask_snapshot(settings.live_context.enabled)
    };
    let live_ready = live_frames.is_some();
    let capture = if skipped.is_some() {
        None
    } else if live_ready {
        drop_stale_capture();
        None
    } else {
        match store {
            Some(store) => take_unboxed_capture(settings, source, store),
            None => {
                // No store cannot retake, so an ask-taken capture from an earlier
                // question must not be shipped again; a capture the person chose
                // still scopes this ask even without a store.
                drop_stale_capture();
                None
            }
        }
    };
    let mut params = with_answer_length(ask_params(transcript), &settings.answer_length);
    if skipped.is_some() {
        params["capture_ids"] = json!([]);
    }
    // R2: an ask that names no capture travels with the held live buffer, so
    // the sidecar can ground the answer in what the person was looking at.
    if let Some(frames) = live_frames {
        crate::live_context::attach_frames(&mut params, frames);
    }
    UnboxedAsk {
        params,
        capture,
        skipped,
    }
}

fn px_dim(value: i64) -> u32 {
    value.clamp(0, u32::MAX as i64) as u32
}

/// The exact `panel:capture` payload (contract-frozen keys): the record's id
/// and timestamp plus the scope and pixel size the ask route needs. For a
/// marked region the pixel size is the boxed selection's footprint, not the
/// stored whole-display frame's size.
pub fn capture_event(record: &CaptureRecord) -> Value {
    // A marked region frame spans the whole display, but the person boxed a
    // selection; the panel's context row names what they pointed at, not the
    // dimmed field around it.
    let (width, height) = match record.selection {
        Some(selection) if selection.w > 0 && selection.h > 0 => (selection.w, selection.h),
        _ => (record.w_px, record.h_px),
    };
    json!({
        "id": &record.capture_id,
        "at_ms": record.ts,
        "scope": scope_label(&record.scope),
        "width": px_dim(width),
        "height": px_dim(height),
    })
}

fn capture_slot() -> std::sync::MutexGuard<'static, Option<CurrentCapture>> {
    // A poisoned lock still owns a usable `Option`; recover instead of panic.
    CURRENT_CAPTURE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Remembers a capture the person chose — a capture hotkey, the region overlay
/// or the system picker — as the capture the panel is asking about. `origin` is
/// the capture's top-left in CG global top-left logical points (see
/// [`CurrentCapture`]); paths that cannot produce one pass `(0.0, 0.0)` and
/// the panel's centred fallback covers it.
pub fn set_current_capture(record: &CaptureRecord, origin: (f64, f64)) {
    set_capture(record, origin, true);
}

/// The one writer of [`CURRENT_CAPTURE`]. `held_by_user` says whether the
/// person chose this capture (see [`CurrentCapture::held_by_user`]).
fn set_capture(record: &CaptureRecord, origin: (f64, f64), held_by_user: bool) {
    *capture_slot() = Some(CurrentCapture {
        id: record.capture_id.clone(),
        scope: scope_label(&record.scope).to_string(),
        width: px_dim(record.w_px),
        height: px_dim(record.h_px),
        origin_x: origin.0,
        origin_y: origin.1,
        scale: record.scale,
        display_id: record.display_id.clone(),
        target_pid: record.target_pid,
        selection: record.selection,
        held_by_user,
    });
}

pub fn clear_current_capture() {
    // The selection a rewrite would replace belongs to this capture; a
    // dismissed panel must not leave a range for the next answer to overwrite,
    // and the span ⌘Z would select belongs to it just as much.
    crate::insert::clear_pending_selection();
    crate::insert::clear_undo_point();
    *capture_slot() = None;
}

pub fn current_capture() -> Option<CurrentCapture> {
    capture_slot().clone()
}

/// The frames of a live watch: the window the person nominated and the last few
/// seconds of it the watcher holds. This is what a coach ask answers from — a
/// question about a game does not get its own screenshot, because by the time
/// one could be drawn the moment is gone.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchedAsk {
    pub target: crate::watcher::WatchTarget,
    pub frames: Vec<crate::watcher::WatchedFrame>,
}

static WATCH_SLOT: Mutex<Option<WatchedAsk>> = Mutex::new(None);

/// Serializes every test that touches the process-global capture or watch
/// slots, so a watcher test and an ask test cannot start from each other's
/// half-finished state.
#[cfg(test)]
pub(crate) static WATCH_TEST_LOCK: Mutex<()> = Mutex::new(());

fn watch_slot() -> std::sync::MutexGuard<'static, Option<WatchedAsk>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    WATCH_SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Publishes the frames the running watch holds. The watch loop calls this on
/// every tick it captures, so the ask always reads the newest buffer rather
/// than a copy taken when the watch opened.
pub fn set_watch(target: crate::watcher::WatchTarget, frames: Vec<crate::watcher::WatchedFrame>) {
    *watch_slot() = Some(WatchedAsk { target, frames });
}

/// Forgets the watch and its frames, so the next ask goes back to the capture
/// path instead of answering about a window nobody is watching.
pub fn clear_watch() {
    *watch_slot() = None;
}

pub fn current_watch() -> Option<WatchedAsk> {
    watch_slot().clone()
}

/// `session.ask` params: the current capture id when one is set, `[]` when
/// the panel has none (RFC-0002: an unscoped ask is still a valid ask).
///
/// While a window is being watched the buffered frames win over any capture:
/// the coach ask is answered from the last few seconds the watch already holds,
/// with no screen capture and no crop step of its own (R3 of
/// `docs/prd/coach-the-game.md`).
pub fn ask_params(transcript: &str) -> Value {
    if let Some(watch) = current_watch() {
        if !watch.frames.is_empty() {
            return watch_ask_params(transcript, &watch);
        }
    }
    // R4: what the user has selected in the captured app is this ask's context,
    // and the range the answer will replace. A read that fails costs the
    // rewrite, not the ask.
    let selection = current_capture()
        .as_ref()
        .and_then(crate::insert::read_selection_for_ask);
    ask_params_with_selection(
        transcript,
        selection.as_ref().map(|selected| selected.text.as_str()),
    )
}

/// The coach ask's wire shape: the question, the window it is about, and the
/// watched frames inline as base64 PNGs, oldest first. `capture_ids` is empty
/// on purpose — a buffered frame is in memory, not in the capture store, so
/// nothing is looked up, resampled from disk, or cropped on the way out.
pub fn watch_ask_params(transcript: &str, watch: &WatchedAsk) -> Value {
    let frames: Vec<Value> = watch
        .frames
        .iter()
        .map(|frame| {
            json!({
                "png_b64": crate::timeline::base64_encode(&frame.png),
                "w_px": frame.w_px,
                "h_px": frame.h_px,
                "at_ms": frame.at_ms,
            })
        })
        .collect();
    json!({
        "transcript": transcript,
        "capture_ids": [],
        "watch": {
            "pid": watch.target.pid,
            "app": watch.target.app,
            "title": watch.target.title,
        },
        "frames": frames,
    })
}

/// The same params with the selection passed in, so the shape is pinned without
/// a second application on screen.
pub fn ask_params_with_selection(transcript: &str, selection: Option<&str>) -> Value {
    let capture_ids: Vec<String> = current_capture().map(|c| vec![c.id]).unwrap_or_default();
    let mut params = json!({ "transcript": transcript, "capture_ids": capture_ids });
    if let Some(selection) = selection {
        params["selection"] = json!(selection);
    }
    params
}

/// R1: the answer length the person picked, set on the params a send site has
/// already built. `capture_ids` and `selection` are never rewritten here — this
/// only adds the one field. A stored value that is neither `short` nor `normal`
/// leaves as `short`, the shell's default, so a hand-edited `settings.json`
/// cannot send the brain a length it does not know.
pub fn with_answer_length(params: Value, length: &str) -> Value {
    let mut params = params;
    params["answer_length"] = json!(if length == "normal" { "normal" } else { "short" });
    params
}

fn recorder_slot() -> std::sync::MutexGuard<'static, Option<crate::voice::Recording>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    ASK_RECORDER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens the shared microphone. Starting while a recording already exists is
/// refused with an error string — never a second stream, never a panic.
pub fn start_recording() -> Result<(), String> {
    start_recording_with(false)
}

fn start_recording_with(auto: bool) -> Result<(), String> {
    let mut slot = recorder_slot();
    if slot.is_some() {
        return Err("microphone is already recording".to_string());
    }
    *slot = Some(if auto {
        crate::voice::Recording::start_auto()?
    } else {
        crate::voice::Recording::start()?
    });
    Ok(())
}

pub fn take_recording() -> Option<crate::voice::Recording> {
    recorder_slot().take()
}

/// Drops a recording without transcribing it. The stream teardown (up to 2 s)
/// runs on a scratch thread so the Esc tap and window threads never block.
pub fn discard_recording() {
    if let Some(recording) = take_recording() {
        std::thread::spawn(move || {
            let _ = recording.stop();
        });
    }
}

fn emit(app: &AppHandle, event: &str, payload: Value) {
    if let Err(e) = app.emit(event, payload) {
        eprintln!("ruoxi: {event} emit failed: {e}");
    }
}

/// What the panel hears when `BrainLink::send` refuses an ask (RFC-0016 §5,
/// R4 of `bring-the-brain-back.md`): the exact refusal as `panel:error`, which
/// the panel recognizes as the link's own (`isLinkRefusal`) instead of blaming
/// the model and leaving the transcribing state on screen forever.
pub(crate) fn refused_ask_event(error: &str) -> (&'static str, Value) {
    ("panel:error", json!({ "message": error }))
}

/// PTT press while the panel is visible (and `voice_ask_start`): claim the
/// ask lifecycle, then start the recording and announce it. The phase flips
/// to `Recording` before the microphone opens, and the state lock is held
/// across the open, so a release racing the press cannot miss the recording.
pub fn begin_ask(app: &AppHandle) -> Result<(), String> {
    begin_ask_inner(app, false)
}

/// Hands-free ask (capture flow): the mic opens without a hotkey and a
/// watcher thread finishes the ask when the trailing-silence rule ends the
/// take. Esc still cancels; the generation check makes a late watcher run
/// a no-op after a cancel.
pub fn begin_ask_auto(app: &AppHandle) -> Result<(), String> {
    begin_ask_inner(app, true)?;
    let watcher = app.clone();
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(34);
        while std::time::Instant::now() < deadline {
            let done = recorder_slot()
                .as_ref()
                .map(crate::voice::Recording::is_done)
                .unwrap_or(true);
            if done {
                let _ = finish_ask(&watcher);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    Ok(())
}

fn begin_ask_inner(app: &AppHandle, auto: bool) -> Result<(), String> {
    let mut state = ask_slot();
    claim_ask(&mut state)?;
    if let Err(e) = start_recording_with(auto) {
        state.phase = Phase::Idle;
        state.generation = state.generation.wrapping_add(1);
        return Err(e);
    }
    drop(state);
    emit(app, "panel:listening", json!({}));
    Ok(())
}

/// PTT release on the ask path: transcribe the recording, surface the text,
/// then hand the question to the brain scoped to the current capture. Once a
/// cancel has bumped the generation, every late emit/send is suppressed.
pub fn finish_ask(app: &AppHandle) -> Result<(), String> {
    let (generation, mode) = {
        let mut state = ask_slot();
        let generation = begin_transcribing(&mut state)?;
        (generation, state.take_mode)
    };
    let Some(recording) = take_recording() else {
        settle(&mut ask_slot(), generation);
        return Err("no active voice ask recording".to_string());
    };
    emit(app, "panel:transcribing", json!({}));
    let samples = recording.stop();
    eprintln!(
        "ruoxi: ask captured {} samples ({:.1}s) rms={:.4}",
        samples.len(),
        samples.len() as f64 / crate::voice::TARGET_RATE as f64,
        crate::voice::rms(&samples)
    );

    // The take is the only evidence of what the engine was handed, and the one
    // thing that cannot be reconstructed after a bad transcript (
    // `avg_logprobs = -5.06` on a 1.7 s clip left nothing to re-run with another
    // model or without flash attention). Opt-in, so a normal run writes nothing:
    // `RUOXI_STT_CORPUS_DIR=/tmp/corpus`.
    if let Some(dir) = crate::voice::corpus_dir() {
        match crate::voice::write_corpus_wav(&dir, &samples) {
            Ok(path) => eprintln!("ruoxi: corpus wrote {}", path.display()),
            Err(e) => eprintln!("ruoxi: corpus write failed: {e}"),
        }
    }

    if !generation_live(generation) {
        eprintln!("ruoxi: ask {generation} cancelled while recording; dropping samples");
        return Ok(());
    }
    if samples.is_empty() {
        let mut state = ask_slot();
        if state.generation != generation {
            eprintln!("ruoxi: ask {generation} cancelled while recording; dropping samples");
            return Ok(());
        }
        eprintln!("ruoxi: ask: no speech detected");
        emit(app, "panel:ask_cancelled", json!({}));
        settle(&mut state, generation);
        return Ok(());
    }
    let transcription = crate::voice::transcribe_utterance(app, &samples);
    // The result leaves under the state lock: a cancel either lands before
    // this block (nothing goes out) or after the ask was already sent, so a
    // re-check followed by an unlocked emit cannot lose an Esc race.
    let mut state = ask_slot();
    if state.generation != generation {
        eprintln!("ruoxi: ask {generation} cancelled during transcription; dropping result");
        return Ok(());
    }
    match transcription {
        // The engine rated this decode as failed and kept it anyway
        // (`avg_logprob < -1.00` and it is not silence). Sending it asks a
        // question nobody asked: it becomes a search query, a paid completion
        // and something read aloud in the wrong language.
        Ok(utterance) if !utterance.text.is_empty() && utterance.gave_up => {
            eprintln!(
                "ruoxi: ask: whisper gave up on this take ({}); not sending it as a question",
                utterance.line()
            );
            emit(
                app,
                "panel:error",
                json!({ "message": GAVE_UP }),
            );
            emit(app, "panel:ask_cancelled", json!({}));
        }
        Ok(utterance) if utterance.usable() => {
            eprintln!("ruoxi: ask transcript: {}", utterance.text);
            emit(app, "panel:transcript", json!({ "text": utterance.text }));
            let brain = app.state::<crate::brain::BrainLink>();
            let sent = match mode {
                // A research take sends only the spoken question: no capture
                // is taken, attached or stored for a research job.
                AskMode::Research => {
                    crate::brain::send_research(&brain, utterance.text.clone())
                }
                AskMode::Ask => {
                    // The capture plan is not the panel-hidden route's alone: at
                    // launch the mini panel is already on screen, so this is the
                    // route most push-to-talk presses take. `unboxed_ask_for`
                    // reads the settings now, takes the planned capture when
                    // none is held, and emits the row — the same call the hidden
                    // route makes.
                    let asked = crate::unboxed_ask_for(app, &utterance.text);
                    brain.send("session.ask", asked.params)
                }
            };
            if let Err(e) = sent {
                eprintln!("ruoxi: ask send failed: {e}");
                let (event, payload) = refused_ask_event(&e);
                emit(app, event, payload);
            }
        }
        Ok(_) => {
            eprintln!("ruoxi: ask: no speech detected");
            emit(app, "panel:ask_cancelled", json!({}));
        }
        Err(e) => {
            eprintln!("ruoxi: ask transcription: {e}");
            emit(app, "panel:error", json!({ "message": e }));
        }
    }
    settle(&mut state, generation);
    Ok(())
}

/// Cancels an in-flight ask: bump the generation, drop the recording without
/// transcribing, and tell the panel exactly once. The panel stays visible.
pub fn cancel_ask(app: &AppHandle) {
    let was_active = cancel_state(&mut ask_slot());
    discard_recording();
    if was_active {
        eprintln!("ruoxi: ask cancelled");
        emit(app, "panel:ask_cancelled", json!({}));
    } else {
        eprintln!("ruoxi: ask cancel ignored (idle)");
    }
}

/// Panel hide: drop any ask in flight without emitting. The bumped
/// generation makes a late `finish_ask` a logged no-op.
pub fn discard_ask() {
    cancel_state(&mut ask_slot());
    discard_recording();
}

/// Starts the capture-scoped ask for the panel's mic button. Refuses with a
/// human-readable error when the microphone is denied or the STT model the
/// transcriber resolves is missing, instead of failing silently later.
#[tauri::command(async)]
pub fn voice_ask_start(app: AppHandle) -> Result<(), String> {
    let permissions = crate::permissions::permissions_status()?;
    if matches!(permissions.microphone.as_str(), "denied" | "restricted") {
        return Err("microphone permission denied — grant it in System Settings → \
                    Privacy & Security → Microphone"
            .to_string());
    }
    crate::voice::resolve_model_path(&app)?;
    begin_ask(&app)
}

/// Stops the ask recording, transcribes it, and sends the scoped ask. Runs on
/// the sync threadpool: whisper blocks, and the app must not stall meanwhile.
#[tauri::command(async)]
pub fn voice_ask_stop(app: AppHandle) -> Result<(), String> {
    finish_ask(&app)
}

/// Stops and discards the ask recording without sending anything.
#[tauri::command]
pub fn voice_ask_cancel(app: AppHandle) {
    cancel_ask(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The statics are process-global; serialize the tests that touch the
    /// capture slot or the ask phase.
    use super::WATCH_TEST_LOCK as LOCK;

    fn record(scope: &str, w_px: i64, h_px: i64) -> CaptureRecord {
        CaptureRecord {
            capture_id: "cap_test".to_string(),
            ts: 42,
            day: "1970-01-01".to_string(),
            scope: scope.to_string(),
            display_id: "1".to_string(),
            app: None,
            window_title: None,
            path: "captures/1970/01/01/cap_test.png".to_string(),
            w_px,
            h_px,
            scale: 1.0,
            sha256: "deadbeef".to_string(),
            retention: "default".to_string(),
            auto: false,
            selection: None,
            target_pid: None,
            insertion: None,
        }
    }

    #[test]
    fn capture_event_carries_the_extended_payload() {
        let event = capture_event(&record("region", 640, 480));
        assert_eq!(event["id"], json!("cap_test"));
        assert_eq!(event["at_ms"], json!(42));
        assert_eq!(event["scope"], json!("region"));
        assert_eq!(event["width"], json!(640));
        assert_eq!(event["height"], json!(480));
    }

    #[test]
    fn degenerate_selection_falls_back_to_the_whole_frame() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();

        let cases: [(i64, i64); 4] = [(0, 300), (400, 0), (-1, 300), (400, -1)];
        for (w, h) in cases {
            let mut marked = record("region", 3024, 1964);
            marked.scale = 2.0;
            marked.selection = Some(crate::capture_store::Selection {
                x: 400,
                y: 300,
                w,
                h,
            });

            let event = capture_event(&marked);
            assert_eq!(
                event["width"],
                json!(3024),
                "a degenerate selection ({w}x{h}) reports the frame width"
            );
            assert_eq!(
                event["height"],
                json!(1964),
                "a degenerate selection ({w}x{h}) reports the frame height"
            );

            set_current_capture(&marked, (100.0, 200.0));
            let capture = current_capture().expect("capture is set");
            assert_eq!(
                capture.cg_rect(),
                (100.0, 200.0, 1512.0, 982.0),
                "a degenerate selection ({w}x{h}) anchors the whole marked frame"
            );
        }

        clear_current_capture();
    }

    #[test]
    fn capture_event_reports_the_selection_footprint_for_a_marked_region() {
        let mut marked = record("region", 3024, 1964);
        marked.selection = Some(crate::capture_store::Selection {
            x: 400,
            y: 300,
            w: 400,
            h: 300,
        });
        let event = capture_event(&marked);
        assert_eq!(event["width"], json!(400));
        assert_eq!(event["height"], json!(300));
    }

    #[test]
    fn the_switch_names_the_capture_to_take() {
        let mut window = crate::settings::Settings::default();
        window.default_scope = "window".to_string();
        assert_eq!(
            unboxed_capture(&window, false),
            Some(crate::capture_store::Scope::Window),
            "\"window\" plans a window capture"
        );

        let mut fullscreen = crate::settings::Settings::default();
        fullscreen.default_scope = "fullscreen".to_string();
        assert_eq!(
            unboxed_capture(&fullscreen, false),
            Some(crate::capture_store::Scope::Fullscreen),
            "\"fullscreen\" plans a whole-screen capture"
        );

        // A capture already held is the context: the planner takes no second one.
        assert_eq!(unboxed_capture(&window, true), None);
        assert_eq!(unboxed_capture(&fullscreen, true), None);
    }

    /// A `Captured` whose pixels are a tiny PNG, so two captures get different
    /// sha256s without a screen or a permission grant.
    fn captured_with(scope: crate::capture_store::Scope, fill: u8) -> crate::capture::Captured {
        crate::capture::Captured {
            scope,
            png: crate::capture::encode_png(&[fill; 4 * 4 * 4], 4, 4).expect("small png"),
            w_px: 4,
            h_px: 4,
            scale: 2.0,
            app: Some("Terminal".to_string()),
            title: Some("zsh".to_string()),
            display_id: Some(1),
            origin_x: 100.0,
            origin_y: 50.0,
            selection: None,
            target_pid: Some(4242),
        }
    }

    #[test]
    fn an_unboxed_ask_carries_the_capture_it_took() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        // "window": the record the plan takes is a store row, the panel's
        // capture, and the one id `session.ask` carries.
        let mut window = crate::settings::Settings::default();
        window.default_scope = "window".to_string();
        window.retention_days = Some(3);
        let window_source = |scope: crate::capture_store::Scope|
            -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            assert_eq!(scope, crate::capture_store::Scope::Window);
            Ok(captured_with(scope, 0x11))
        };
        let record = take_unboxed_capture(&window, &window_source, &store)
            .expect("a window capture");
        assert_eq!(record.scope, "window");
        assert_eq!((record.w_px, record.h_px), (4, 4));
        assert!(
            store.lookup(&record.capture_id).expect("lookup").is_some(),
            "the capture is stored, not only shipped"
        );
        assert_eq!(
            store.policy(),
            window.retention_policy(),
            "the insert trims under the settings' retention policy"
        );
        assert_eq!(
            current_capture().expect("the ask's capture").id,
            record.capture_id
        );
        assert_eq!(capture_event(&record)["id"], json!(record.capture_id));
        assert_eq!(
            ask_params("why is this failing?")["capture_ids"],
            json!([record.capture_id.clone()])
        );

        // "fullscreen": a second ask under the other setting takes its own row.
        clear_current_capture();
        let mut fullscreen = crate::settings::Settings::default();
        fullscreen.default_scope = "fullscreen".to_string();
        let fullscreen_source = |scope: crate::capture_store::Scope|
            -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            assert_eq!(scope, crate::capture_store::Scope::Fullscreen);
            Ok(captured_with(scope, 0x22))
        };
        let second = take_unboxed_capture(&fullscreen, &fullscreen_source, &store)
            .expect("a fullscreen capture");
        assert_eq!(second.scope, "fullscreen");
        assert_ne!(second.capture_id, record.capture_id);
        assert_eq!(capture_event(&second)["scope"], json!("screen"));
        assert_eq!(
            ask_params("and now?")["capture_ids"],
            json!([second.capture_id.clone()])
        );

        clear_current_capture();
    }

    /// R1 on the route the user actually presses: at launch the mini panel is
    /// already on screen, so a push-to-talk ask is the panel-visible one — and
    /// it used to skip the capture plan entirely, answering blind. With no
    /// capture held, that route must take the scope the switch names just as
    /// the panel-hidden one does.
    #[test]
    fn the_panel_route_takes_the_capture_when_none_is_held() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        let mut settings = crate::settings::Settings::default();
        settings.default_scope = "fullscreen".to_string();
        let source = |scope: crate::capture_store::Scope|
            -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            assert_eq!(scope, crate::capture_store::Scope::Fullscreen);
            Ok(captured_with(scope, 0x33))
        };
        let asked = voiced_ask(&settings, "what does this error mean?", &source, Some(&store));

        let record = asked
            .capture
            .expect("the panel-visible route takes its own capture");
        assert_eq!(record.scope, "fullscreen");
        assert!(
            store
                .lookup(&record.capture_id)
                .expect("lookup")
                .is_some(),
            "the capture is stored, so the panel's context row and the timeline can read it"
        );
        assert_eq!(
            asked.params["capture_ids"],
            json!([record.capture_id.clone()]),
            "session.ask names exactly the capture this ask took"
        );

        clear_current_capture();
    }

    /// R4: a paused unboxed ask still sends its words, carries no bitmap or
    /// capture id, writes no store row, and reports why the picture is gone.
    #[test]
    fn a_paused_ask_keeps_its_words_and_loses_the_picture() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        // A capture held before the pause flip is not carried by the ask either.
        set_current_capture(&record("window", 10, 20), (0.0, 0.0));

        let mut settings = crate::settings::Settings::default();
        settings.pause_captures = true;
        let calls = std::cell::Cell::new(0);
        let source = |_scope: crate::capture_store::Scope|
            -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            calls.set(calls.get() + 1);
            panic!("a paused ask must not grab a bitmap");
        };
        let asked = voiced_ask(&settings, "why is this failing?", &source, Some(&store));

        assert_eq!(asked.skipped, Some(crate::capture::CaptureRefusal::Paused));
        assert_eq!(
            asked.skipped.expect("skipped").words(),
            crate::capture::PAUSED_WORDS,
            "the panel is told the switch's own words"
        );
        assert!(asked.capture.is_none(), "no capture is attached");
        assert_eq!(calls.get(), 0, "no bitmap is taken");
        assert_eq!(
            asked.params["capture_ids"],
            json!([]),
            "no capture id rides the ask"
        );
        assert_eq!(asked.params["transcript"], "why is this failing?");
        assert_eq!(asked.params["answer_length"], settings.answer_length);
        assert_eq!(
            crate::capture_store::today_count(dir.path()).expect("count"),
            0,
            "no store row is written"
        );

        // The shell's entry point emits the skipped reason for the panel.
        let lib = include_str!("lib.rs");
        assert!(
            lib.contains("panel:capture_skipped"),
            "the shell tells the panel the picture was skipped"
        );
        assert!(
            lib.contains("refusal.words()"),
            "the event carries the switch's own words as the reason"
        );

        clear_current_capture();
    }

    /// The reported bug: the first push-to-talk ask took a capture, and every
    /// later ask reused it — a second press answered about the frame from before
    /// the last question. An ask-taken capture scopes the ask that took it; the
    /// next ask takes the screen again, while a capture the person chose with a
    /// hotkey stays as that ask's context (R4).
    #[test]
    fn the_next_ask_recaptures_the_screen() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        let mut settings = crate::settings::Settings::default();
        settings.default_scope = "window".to_string();
        let calls = std::cell::Cell::new(0u8);
        let source = |scope: crate::capture_store::Scope| {
            let n = calls.get() + 1;
            calls.set(n);
            Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x40 + n))
        };

        let first = voiced_ask(&settings, "what is this?", &source, Some(&store));
        let first_record = first.capture.expect("the first ask takes a capture");

        let second = voiced_ask(&settings, "and now?", &source, Some(&store));
        let second_record = second
            .capture
            .expect("the next ask looks at the screen again");
        assert_eq!(calls.get(), 2, "each ask takes its own capture");
        assert_ne!(
            first_record.capture_id, second_record.capture_id,
            "the second ask is not scoped to the first frame"
        );
        assert_eq!(
            second.params["capture_ids"],
            json!([second_record.capture_id.clone()])
        );

        // A capture the person chose is still the context: the switch does not
        // replace what a hotkey just took.
        set_current_capture(&second_record, (0.0, 0.0));
        let chosen = voiced_ask(&settings, "what about this?", &source, Some(&store));
        assert_eq!(calls.get(), 2, "a chosen capture is asked about, not retaken");
        assert!(chosen.capture.is_none());
        assert_eq!(
            chosen.params["capture_ids"],
            json!([second_record.capture_id.clone()])
        );

        clear_current_capture();
    }

    /// A retake that is refused must not ship the frame it was replacing: the
    /// person asked about the screen now, and a stale id would answer about a
    /// screen the question was not about. R5's unscoped ask is the outcome.
    #[test]
    fn a_refused_retake_asks_unscoped() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        let mut settings = crate::settings::Settings::default();
        settings.default_scope = "window".to_string();
        let takes = std::cell::Cell::new(false);
        let source = |scope: crate::capture_store::Scope| {
            if takes.replace(true) {
                return Err(crate::capture::CaptureError::NoTarget);
            }
            Ok(captured_with(scope, 0x60))
        };

        let first = voiced_ask(&settings, "what is this?", &source, Some(&store));
        assert!(first.capture.is_some(), "the first ask takes a capture");
        assert!(current_capture().is_some());

        let second = voiced_ask(&settings, "and now?", &source, Some(&store));
        assert!(second.capture.is_none(), "the refused retake takes nothing");
        assert_eq!(
            second.params["capture_ids"],
            json!([]),
            "the old frame does not scope the new question"
        );
        assert!(
            current_capture().is_none(),
            "nothing stale is left for the ask after this one"
        );

        clear_current_capture();
    }

    /// PR #122 review, finding 1: an item's outer attributes belong to the item
    /// below them, so inserting a function between `unboxed_ask_store`'s doc and
    /// its `#[cfg(target_os = "macos")]` moved both onto the new function — the
    /// store lost its platform gate and its doc, and the entry point became
    /// macOS-only while `finish_ask` (no `cfg` anywhere in ask.rs) calls it on
    /// every platform. Nothing on this host can see that: the misplacement
    /// compiles on macOS, and only the other three builds break. So it is pinned
    /// where it lives, the way `tts.rs` pins its call sites.
    #[test]
    fn the_shared_capture_entry_point_keeps_its_own_doc_and_gate() {
        let source = include_str!("lib.rs");
        let head = |item: &str| -> &str {
            let at = source
                .find(item)
                .unwrap_or_else(|| panic!("{item} is not in lib.rs any more"));
            // An item's head runs from the line after the previous item closes.
            let from = source[..at].rfind("\n}\n").map(|i| i + 3).unwrap_or(0);
            &source[from..at]
        };

        // Only an attribute line counts: the docs themselves name the cfg to
        // say why it is gone.
        let gated = |head: &str| {
            head.lines()
                .any(|line| line.trim_start().starts_with("#[cfg(target_os"))
        };

        let store = head("fn unboxed_ask_store");
        assert!(
            store.contains("disables the capture and never the ask"),
            "the store keeps its own doc instead of lending it to the function above"
        );
        assert!(
            !gated(store),
            "nothing re-gates the store: ask::finish_ask reaches it on every platform"
        );

        let entry = head("fn unboxed_ask_for");
        assert!(
            entry.contains("entry point both PTT routes use"),
            "the entry point carries its own doc"
        );
        assert!(
            !gated(entry),
            "the entry point is not macOS-only: ask::finish_ask has no cfg to match it"
        );
    }

    /// PR #122 review, finding 4: `the_panel_route_takes_the_capture_when_none_is_held`
    /// drives `voiced_ask`, so reverting `finish_ask` to building its payload from
    /// `ask_params` would leave that test green while the regression it guards
    /// came back. `finish_ask` needs a live `AppHandle`, which no unit test here
    /// has, so the call site is pinned instead:
    #[test]
    fn the_panel_route_asks_through_the_shared_capture_entry_point() {
        let source = include_str!("ask.rs");
        let start = source
            .find("pub fn finish_ask")
            .expect("finish_ask is not in this file any more");
        let rest = &source[start..];
        let end = rest
            .find("pub fn cancel_ask")
            .expect("cancel_ask no longer closes finish_ask");
        let finish = &rest[..end];
        assert!(
            finish.contains("crate::unboxed_ask_for(app"),
            "the panel-visible route sends its ask through the shared entry point"
        );
        assert!(
            !finish.contains("ask_params("),
            "the panel-visible route never builds session.ask from ask_params alone"
        );
    }

    /// R3: the settings an ask begins with decide that ask. Two settings read
    /// at two ask times give two plans, so a switch moved in Settings applies
    /// to the next unboxed ask with no relaunch — the ask holds no copy taken
    /// at startup.
    #[test]
    fn the_scope_is_read_at_ask_time() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        // What Settings holds when the first ask begins.
        let mut before = crate::settings::Settings::default();
        before.default_scope = "window".to_string();
        before.answer_length = "short".to_string();
        let first_planned = std::cell::RefCell::new(None);
        let first = unboxed_ask(
            &before,
            "why is this failing?",
            &|scope| {
                *first_planned.borrow_mut() = Some(scope);
                Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x33))
            },
            Some(&store),
        );

        // The person moves the switch and the length; nothing restarts.
        clear_current_capture();
        let mut after = crate::settings::Settings::default();
        after.default_scope = "fullscreen".to_string();
        after.answer_length = "normal".to_string();
        let second_planned = std::cell::RefCell::new(None);
        let second = unboxed_ask(
            &after,
            "and now?",
            &|scope| {
                *second_planned.borrow_mut() = Some(scope);
                Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x44))
            },
            Some(&store),
        );

        assert_eq!(
            *first_planned.borrow(),
            Some(crate::capture_store::Scope::Window),
            "the first ask plans from the settings it began with"
        );
        assert_eq!(
            *second_planned.borrow(),
            Some(crate::capture_store::Scope::Fullscreen),
            "the next ask plans from the settings saved after it"
        );
        assert_eq!(first.params["answer_length"], json!("short"));
        assert_eq!(second.params["answer_length"], json!("normal"));
        assert_ne!(
            first.params["capture_ids"],
            second.params["capture_ids"],
            "each ask carries its own capture, not the first one's"
        );
        clear_current_capture();
    }

    /// R4: a capture already held is this ask's context. The plan is `None`,
    /// the source is never asked for a second screenshot, no row is written,
    /// and the payload names the held capture — with or without a store,
    /// because the store is only where a *taken* capture goes.
    #[test]
    fn a_held_capture_is_not_recaptured() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");
        assert_eq!(
            crate::capture_store::today_count(dir.path()).expect("count"),
            0,
            "the store starts empty"
        );

        let held = record("window", 640, 400);
        set_current_capture(&held, (10.0, 20.0));

        let calls = std::cell::Cell::new(0);
        let source = |scope: crate::capture_store::Scope| {
            calls.set(calls.get() + 1);
            Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x55))
        };

        // The switch says "fullscreen"; the held capture still wins.
        let mut settings = crate::settings::Settings::default();
        settings.default_scope = "fullscreen".to_string();

        let asked = unboxed_ask(&settings, "what does this say?", &source, Some(&store));
        assert_eq!(calls.get(), 0, "a held capture is asked about, not retaken");
        assert!(asked.capture.is_none(), "the plan is None");
        assert_eq!(
            asked.params["capture_ids"],
            json!(["cap_test"]),
            "the payload names the held capture"
        );
        assert_eq!(
            crate::capture_store::today_count(dir.path()).expect("count"),
            0,
            "no row is inserted for an ask that took no capture"
        );

        // A store that cannot open is no reason to drop a capture already
        // held: naming it needs no store, so the same ask still carries it.
        let without_store = unboxed_ask(&settings, "and this?", &source, None);
        assert_eq!(calls.get(), 0, "no store never means a capture either");
        assert!(without_store.capture.is_none());
        assert_eq!(without_store.params["capture_ids"], json!(["cap_test"]));

        // With nothing held, no store means an unscoped ask — the answer is
        // still sent, exactly as before this PRD.
        clear_current_capture();
        let unscoped = unboxed_ask(&settings, "nothing held?", &source, None);
        assert_eq!(calls.get(), 0);
        assert_eq!(unscoped.params["capture_ids"], json!([]));

        clear_current_capture();
    }

    /// R5: a refused capture never becomes a failed ask. The source returns
    /// the error a missing Screen Recording grant or a frontmost window that
    /// is gone produces; the ask is still built with no capture named, no row
    /// is written, and nothing is remembered as the panel's capture — which is
    /// what makes the caller skip `panel:capture`. A store that cannot open is
    /// refused the same way without even attempting the grab.
    #[test]
    fn a_refused_capture_still_asks() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");

        let mut settings = crate::settings::Settings::default();
        settings.default_scope = "window".to_string();
        settings.answer_length = "normal".to_string();

        let calls = std::cell::Cell::new(0);
        let refused = |_: crate::capture_store::Scope|
         -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            calls.set(calls.get() + 1);
            Err(crate::capture::CaptureError::NoTarget)
        };

        let asked = unboxed_ask(
            &settings,
            "why is this test failing?",
            &refused,
            Some(&store),
        );
        assert_eq!(calls.get(), 1, "the plan was attempted, so the refusal is real");
        assert!(asked.capture.is_none(), "a refusal takes no capture");
        assert_eq!(
            asked.params["capture_ids"],
            json!([]),
            "the ask is still sent, unscoped"
        );
        assert_eq!(
            asked.params["transcript"], "why is this test failing?",
            "no error replaces the question"
        );
        assert_eq!(asked.params["answer_length"], "normal");
        assert!(
            current_capture().is_none(),
            "nothing is remembered, so the caller emits no panel:capture"
        );
        assert_eq!(
            crate::capture_store::today_count(dir.path()).expect("count"),
            0,
            "a refused capture writes no row"
        );

        // A store that cannot open is the same refusal one edge earlier: no
        // grab is attempted, no record exists, and the question still leaves.
        let unopenable = unboxed_ask(&settings, "and this?", &refused, None);
        assert_eq!(calls.get(), 1, "no store means no grab is attempted");
        assert!(unopenable.capture.is_none());
        assert_eq!(unopenable.params["capture_ids"], json!([]));
        assert_eq!(unopenable.params["transcript"], "and this?");
        clear_current_capture();
    }

    #[test]
    fn fullscreen_scope_maps_to_the_wire_screen_label() {
        assert_eq!(scope_label("fullscreen"), "screen");
        assert_eq!(scope_label("window"), "window");
        assert_eq!(scope_label("region"), "region");
    }

    #[test]
    fn negative_dimensions_clamp_to_zero() {
        assert_eq!(px_dim(-3), 0);
        assert_eq!(px_dim(i64::MAX), u32::MAX);
    }

    #[test]
    fn current_capture_scopes_the_ask_and_clears() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        assert_eq!(ask_params("hi")["capture_ids"], json!([]));

        set_current_capture(&record("window", 10, 20), (4.0, 8.0));
        assert_eq!(ask_params("hi")["capture_ids"], json!(["cap_test"]));
        let capture = current_capture().expect("capture is set");
        assert_eq!(capture.scope, "window");
        assert_eq!((capture.width, capture.height), (10, 20));
        assert_eq!((capture.origin_x, capture.origin_y), (4.0, 8.0));

        clear_current_capture();
        assert!(current_capture().is_none());
        assert_eq!(ask_params("hi")["capture_ids"], json!([]));
    }

    #[test]
    fn current_capture_carries_the_target_pid() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();

        let mut window = record("window", 100, 50);
        window.target_pid = Some(777);
        set_current_capture(&window, (0.0, 0.0));
        assert_eq!(
            current_capture().expect("capture is set").target_pid,
            Some(777),
            "an ask addresses the pid the capture recorded"
        );

        // A capture with no window behind it keeps `None` all the way here, so
        // the write path has to refuse instead of falling back to frontmost.
        set_current_capture(&record("region", 1, 1), (0.0, 0.0));
        assert_eq!(current_capture().expect("capture is set").target_pid, None);

        clear_current_capture();
    }

    #[test]
    fn poisoned_capture_slot_is_recovered_not_panicked() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let _ = std::panic::catch_unwind(|| {
            let _slot = CURRENT_CAPTURE.lock().unwrap();
            panic!("poison the lock on purpose");
        });
        set_current_capture(&record("region", 1, 1), (0.0, 0.0));
        assert_eq!(ask_params("hi")["capture_ids"], json!(["cap_test"]));
        clear_current_capture();
    }

    /// The coach ask: while a window is being watched, the hotkey question is
    /// answered from the frames the watch already holds. Nothing is captured for
    /// it and no region is drawn, so the ask costs no screen capture and no crop
    /// — the two things that made asking about a live game unusable.
    #[test]
    fn ask_uses_the_buffered_frames() {
        use std::cell::Cell;

        use crate::watcher::{
            FrameBudget, Step, WatchTarget, WatchedFrame, Watcher, DEFAULT_FRAME_INTERVAL_MS,
        };

        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        clear_watch();

        let target = WatchTarget {
            pid: 4321,
            app: "League of Legends".to_string(),
            title: "Game".to_string(),
        };
        let mut watcher = Watcher::new(target, FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        // Every frame a different PNG, so the ask's payload can be matched back
        // to the buffer entry it came from instead of to "some" frame.
        let ticks = Cell::new(0u64);
        let captures = Cell::new(0u32);
        for tick in 0..=40u64 {
            let step = watcher.step(tick * 100, |_target| {
                captures.set(captures.get() + 1);
                ticks.set(tick);
                Ok(WatchedFrame {
                    png: vec![0x89, b'P', b'N', b'G', tick as u8],
                    w_px: 1920,
                    h_px: 1080,
                    at_ms: 0,
                })
            });
            assert!(matches!(step, Step::Captured(_) | Step::Dropped(_)));
        }
        let _ = ticks.get();
        assert_eq!(
            watcher.buffer().len(),
            3,
            "four seconds on a two-second budget is three buffered frames"
        );
        let buffered = watcher.buffer().snapshot();
        let captures_before_ask = captures.get();

        set_watch(watcher.target().clone(), watcher.buffer().snapshot());
        let params = ask_params("what just happened?");

        assert_eq!(
            captures.get(),
            captures_before_ask,
            "the ask captures nothing: the frames it answers from are already in memory"
        );
        assert_eq!(
            params["capture_ids"],
            json!([]),
            "no stored capture is involved, so there is no crop step to run"
        );
        let frames = params["frames"].as_array().expect("frames travel inline");
        assert_eq!(frames.len(), buffered.len(), "every buffered frame travels");
        for (sent, held) in frames.iter().zip(buffered.iter()) {
            assert_eq!(
                sent["png_b64"].as_str().expect("png travels as base64"),
                crate::timeline::base64_encode(&held.png),
                "the frame sent is the frame the watch buffered, not a fresh capture"
            );
            assert_eq!(sent["at_ms"], json!(held.at_ms), "the frame keeps its tick");
            assert_eq!(sent["w_px"], json!(held.w_px));
            assert_eq!(sent["h_px"], json!(held.h_px));
        }
        assert_eq!(
            params["watch"],
            json!({ "pid": 4321, "app": "League of Legends", "title": "Game" }),
            "the answer is scoped to the window being watched"
        );

        // The real ask route also skips its unboxed capture while frames are
        // buffered: no screen capture, no store row, no crop.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");
        let source_calls = Cell::new(0u32);
        let source = |scope: crate::capture_store::Scope| {
            source_calls.set(source_calls.get() + 1);
            Ok(captured_with(scope, 0x22))
        };
        let settings = crate::settings::Settings::default();
        let asked = voiced_ask(&settings, "what just happened?", &source, Some(&store));
        assert_eq!(
            source_calls.get(),
            0,
            "a watched ask takes no screen capture of its own"
        );
        assert!(asked.capture.is_none(), "and writes no capture row to the store");
        assert_eq!(asked.params["frames"].as_array().map(Vec::len), Some(3));

        clear_watch();
        assert_eq!(
            ask_params("hi")["capture_ids"],
            json!([]),
            "with nothing watched the ask falls back to the capture path"
        );
    }

    #[test]
    fn cg_rect_divides_physical_pixels_by_scale() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();

        let mut retina = record("region", 640, 400);
        retina.scale = 2.0;
        set_current_capture(&retina, (10.0, 20.0));
        let capture = current_capture().expect("capture is set");
        assert_eq!(capture.cg_rect(), (10.0, 20.0, 320.0, 200.0));

        // A corrupted 0 scale reads as 1× instead of producing infinities.
        let mut broken = record("region", 640, 400);
        broken.scale = 0.0;
        set_current_capture(&broken, (0.0, 0.0));
        let capture = current_capture().expect("capture is set");
        assert_eq!(capture.cg_rect(), (0.0, 0.0, 640.0, 400.0));

        clear_current_capture();
    }

    #[test]
    fn region_panel_anchor_follows_the_selection_not_the_whole_marked_frame() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();

        let mut marked = record("region", 3024, 1964);
        marked.scale = 2.0;
        marked.selection = Some(crate::capture_store::Selection {
            x: 400,
            y: 300,
            w: 400,
            h: 300,
        });
        set_current_capture(&marked, (100.0, 200.0));
        let capture = current_capture().expect("capture is set");
        assert_eq!(
            capture.cg_rect(),
            (300.0, 350.0, 200.0, 150.0),
            "the panel anchors beside the boxed region, not the whole marked display"
        );

        clear_current_capture();
    }

    fn fresh_state() -> AskState {
        AskState {
            phase: Phase::Idle,
            generation: 0,
            mode: AskMode::Ask,
            take_mode: AskMode::Ask,
        }
    }

    #[test]
    fn set_ask_mode_accepts_ask_and_research_and_rejects_other() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *ask_slot() = fresh_state();
        assert_eq!(ask_slot().mode, AskMode::Ask);
        assert_eq!(set_ask_mode("research"), Ok(()));
        assert_eq!(ask_slot().mode, AskMode::Research);
        assert!(set_ask_mode("deep").is_err());
        assert_eq!(
            ask_slot().mode,
            AskMode::Research,
            "a bad mode leaves the selected mode alone"
        );
        assert_eq!(set_ask_mode("ask"), Ok(()));
        assert_eq!(ask_slot().mode, AskMode::Ask);
    }

    /// R2: a Research-mode take routes its transcript to `research.start` with
    /// no capture or session.ask, while Ask mode keeps the capture-scoped
    /// `session.ask` route. The release uses the mode captured at claim time.
    #[test]
    fn research_mode_sends_research_start_and_ask_still_sends_session_ask() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        *ask_slot() = fresh_state();
        set_ask_mode("research").expect("research mode");
        claim_ask(&mut ask_slot()).expect("claim research take");
        set_ask_mode("ask").expect("next take is ask");
        assert_eq!(
            ask_slot().take_mode,
            AskMode::Research,
            "release uses the mode the take was claimed with"
        );
        cancel_state(&mut ask_slot());

        let (method, params) = research_request("why did the build fail?");
        assert_eq!(method, "research.start");
        assert_eq!(params, json!({ "question": "why did the build fail?" }));

        let link = crate::brain::BrainLink::new();
        link.set_online(true);
        crate::brain::send_research(&link, "why did the build fail?".to_string())
            .expect("research sent");
        let mut rx = link.take_receiver().expect("receiver");
        let research = rx.try_recv().expect("research.start queued");
        assert_eq!(research.method, "research.start");
        assert_eq!(
            research.params,
            json!({ "question": "why did the build fail?" })
        );
        assert!(
            rx.try_recv().is_err(),
            "a research take queues no session.ask"
        );

        let mut settings = crate::settings::Settings::default();
        settings.live_context.enabled = false;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");
        let source = |scope: crate::capture_store::Scope| {
            Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x5a))
        };
        let asked = voiced_ask(&settings, "what is this?", &source, Some(&store));
        let capture_id = asked
            .capture
            .as_ref()
            .expect("the ask takes a capture")
            .capture_id
            .clone();
        assert_eq!(asked.params["capture_ids"], json!([capture_id]));
        link.send("session.ask", asked.params).expect("ask sent");
        let ask = rx.try_recv().expect("session.ask queued");
        assert_eq!(ask.method, "session.ask");
        assert_eq!(ask.params["transcript"], "what is this?");
        assert_eq!(ask.params["capture_ids"], json!([capture_id]));

        let source = include_str!("ask.rs");
        let start = source.find("pub fn finish_ask").expect("finish_ask present");
        let rest = &source[start..];
        let end = rest.find("pub fn cancel_ask").expect("cancel_ask after finish_ask");
        let finish = &rest[..end];
        assert!(finish.contains("AskMode::Research"));
        assert!(finish.contains("crate::brain::send_research"));
        assert!(finish.contains("crate::unboxed_ask_for(app"));

        clear_current_capture();
    }

    #[test]
    fn claim_refuses_a_second_ask_and_finish_needs_a_recording() {
        let mut state = fresh_state();
        assert_eq!(claim_ask(&mut state), Ok(1));
        assert_eq!(state.phase, Phase::Recording);
        assert!(
            claim_ask(&mut state).is_err(),
            "a second claim must be refused"
        );
        assert_eq!(begin_transcribing(&mut state), Ok(1));
        assert!(
            begin_transcribing(&mut state).is_err(),
            "finishing twice must be refused"
        );
    }

    #[test]
    fn cancel_suppresses_a_late_finish_and_a_stale_settle() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *ask_slot() = fresh_state();

        let generation = claim_ask(&mut ask_slot()).expect("claim");
        assert_eq!(begin_transcribing(&mut ask_slot()), Ok(generation));

        assert!(cancel_state(&mut ask_slot()), "an in-flight ask cancels");
        assert!(!generation_live(generation), "a late finish must not emit");
        assert!(!is_active());

        settle(&mut ask_slot(), generation);
        assert_eq!(ask_slot().phase, Phase::Idle);

        let newer = claim_ask(&mut ask_slot()).expect("newer claim");
        assert_eq!(newer, generation + 2);
        settle(&mut ask_slot(), generation);
        assert_eq!(
            ask_slot().phase,
            Phase::Recording,
            "a stale settle must not clobber the newer ask"
        );
        assert!(cancel_state(&mut ask_slot()));
    }

    #[test]
    fn cancel_is_idempotent_and_the_generation_keeps_moving() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *ask_slot() = fresh_state();
        assert!(
            !cancel_state(&mut ask_slot()),
            "idle cancel reports nothing to cancel"
        );

        let first = claim_ask(&mut ask_slot()).expect("claim");
        assert!(cancel_state(&mut ask_slot()));
        assert!(
            !cancel_state(&mut ask_slot()),
            "a second cancel has nothing left to cancel"
        );
        let second = claim_ask(&mut ask_slot()).expect("re-claim");
        assert!(second > first);
        assert!(cancel_state(&mut ask_slot()));
    }

    #[test]
    fn answer_length_rides_on_the_site_payload_without_touching_it() {
        let payload = json!({ "transcript": "why did it fail", "capture_ids": ["cap_1"] });
        let with_length = with_answer_length(payload, "normal");
        assert_eq!(with_length["answer_length"], "normal");
        assert_eq!(with_length["transcript"], "why did it fail");
        assert_eq!(with_length["capture_ids"], json!(["cap_1"]));
    }

    #[test]
    fn answer_length_reads_an_unknown_stored_value_as_short() {
        let payload = json!({ "transcript": "why did it fail", "capture_ids": [] });
        let with_length = with_answer_length(payload, "verbose");
        assert_eq!(with_length["answer_length"], "short");
    }

    /// R1: the shared voiced-ask entry point used by the voice button and both
    /// push-to-talk routes reads the saved answer length and sends `normal`
    /// through, while an unknown stored value leaves as `short`.
    #[test]
    fn the_shared_voiced_ask_carries_the_saved_answer_length() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let source = |_: crate::capture_store::Scope|
         -> Result<crate::capture::Captured, crate::capture::CaptureError> {
            Err(crate::capture::CaptureError::NoTarget)
        };
        let mut settings = crate::settings::Settings::default();
        settings.live_context.enabled = false;

        settings.answer_length = "normal".to_string();
        let normal = voiced_ask(&settings, "why does it fail?", &source, None);
        assert_eq!(normal.params["answer_length"], json!("normal"));
        assert_eq!(normal.params["transcript"], json!("why does it fail?"));

        settings.answer_length = "verbose".to_string();
        let unknown = voiced_ask(&settings, "and now?", &source, None);
        assert_eq!(unknown.params["answer_length"], json!("short"));
        clear_current_capture();
    }

    #[test]
    fn is_active_tracks_recording_and_transcribing() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *ask_slot() = fresh_state();
        assert!(!is_active());
        claim_ask(&mut ask_slot()).expect("claim");
        assert!(is_active());
        begin_transcribing(&mut ask_slot()).expect("transcribing");
        assert!(is_active(), "transcription is still an in-flight ask");
        assert!(cancel_state(&mut ask_slot()));
        assert!(!is_active());
    }

    /// The refusal a person sees when the engine declined the take says what
    /// happened in their terms. It must not repeat the engine's vocabulary back
    /// at them: `avg_logprob` and `no_speech` are for the log, not the panel.
    #[test]
    fn the_gave_up_message_is_for_a_person_not_a_log() {
        assert!(
            GAVE_UP.contains("couldn't make out"),
            "it says what went wrong: {GAVE_UP}"
        );
        assert!(
            GAVE_UP.contains("try again"),
            "it says what to do next: {GAVE_UP}"
        );
        assert!(
            !GAVE_UP.contains("logprob") && !GAVE_UP.contains("no_speech"),
            "no engine vocabulary reaches the panel: {GAVE_UP}"
        );
        // Silence is not this message: a silent take is "no speech detected",
        // and telling a person the model misheard nothing would be a lie.
        assert!(
            !GAVE_UP.contains("silence") && !GAVE_UP.contains("no speech"),
            "a failed decode is not reported as silence: {GAVE_UP}"
        );
    }

    /// R4 of `bring-the-brain-back.md`: a refused voice ask tells the panel the
    /// link's own refusal as `panel:error`, the exact message `App.tsx` reads
    /// as `isLinkRefusal`, so the panel leaves `transcribing` for the resting
    /// banner instead of blaming the model or sitting there forever.
    #[test]
    fn a_refused_voice_ask_reports_the_links_own_refusal() {
        let (event, payload) = refused_ask_event("brain offline");
        assert_eq!(event, "panel:error");
        assert_eq!(payload, json!({ "message": "brain offline" }));
    }
    /// PR #140 review finding 1: the shell's ask payload has to carry the
    /// live buffer's frames, and while the buffer is answering an unboxed ask
    /// the shell must not also take and store a capture the person did not
    /// save (R5).
    #[test]
    fn a_live_buffer_answers_an_unboxed_ask_without_taking_a_capture() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_current_capture();
        let mut settings = crate::settings::Settings::default();
        settings.live_context.enabled = true;
        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&settings);
        crate::live_context::admit_shared(
            &crate::live_context::LiveWindow {
                pid: 5,
                app: "Terminal".to_string(),
                title: "make test".to_string(),
            },
            crate::live_context::LiveFrame {
                png: vec![1, 2, 3],
                w_px: 1,
                h_px: 1,
                at_ms: 1_500,
            },
        )
        .expect("admitted");

        let calls = std::cell::Cell::new(0);
        let source = |scope: crate::capture_store::Scope| {
            calls.set(calls.get() + 1);
            Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x11))
        };
        let asked = unboxed_ask(&settings, "why did that fail?", &source, None);
        assert_eq!(calls.get(), 0, "the buffer answers instead of a new capture");
        assert!(asked.capture.is_none());
        assert_eq!(asked.params["capture_ids"], json!([]));
        assert_eq!(
            asked.params["live_context"][0]["app"], "Terminal",
            "the ask carries the buffer's newest frame"
        );
        assert_eq!(asked.params["live_context"][0]["at_ms"], 1_500);
        assert_eq!(
            asked.params["live_context"][0]["image"],
            crate::timeline::base64_encode(&[1, 2, 3])
        );

        // An ask that already names a capture does not also carry the buffer:
        // R2 is about an ask the person made without capturing anything.
        let mut scoped = json!({ "transcript": "what is this?", "capture_ids": ["cap_x"] });
        assert!(
            !crate::live_context::attach_to_ask(&mut scoped, true),
            "a capture-scoped ask is not given live context"
        );
        assert!(scoped.get("live_context").is_none());

        // Pause captures stops the feed; the held frames stay in the buffer
        // for later, but an ask while paused must not read them (finding 1).
        let mut paused = settings.clone();
        paused.pause_captures = true;
        crate::live_context::sync_settings(&paused);
        let mut paused_params = json!({ "transcript": "still paused?", "capture_ids": [] });
        assert!(
            !crate::live_context::attach_to_ask(&mut paused_params, true),
            "a paused buffer does not leak frames into an ask"
        );
        assert!(paused_params.get("live_context").is_none());
        let calls = std::cell::Cell::new(0);
        let paused_source = |scope: crate::capture_store::Scope| {
            calls.set(calls.get() + 1);
            Ok::<_, crate::capture::CaptureError>(captured_with(scope, 0x22))
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("store");
        let paused_ask = unboxed_ask(&paused, "still paused?", &paused_source, Some(&store));
        assert!(paused_ask.params.get("live_context").is_none());
        assert_eq!(
            calls.get(),
            0,
            "a paused ask refuses the fresh capture too (RFC-0017 R4)"
        );
        assert!(
            paused_ask.capture.is_none(),
            "the paused ask carries no capture instead of held frames"
        );
        assert_eq!(paused_ask.skipped, Some(crate::capture::CaptureRefusal::Paused));
        assert_eq!(
            paused_ask.params["capture_ids"],
            json!([]),
            "the paused ask names no capture id"
        );
        crate::live_context::sync_settings(&settings);

        // A capture the person chose scopes the ask even while the buffer is
        // full: the real user-held path, not only a hand-built capture_ids
        // (finding 3).
        *capture_slot() = Some(CurrentCapture {
            id: "cap_chosen".to_string(),
            scope: "window".to_string(),
            width: 4,
            height: 4,
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
            display_id: "1".to_string(),
            target_pid: None,
            selection: None,
            held_by_user: true,
        });
        let chosen_ask = unboxed_ask(&settings, "what about this?", &source, None);
        assert!(chosen_ask.capture.is_none());
        assert_eq!(chosen_ask.params["capture_ids"], json!(["cap_chosen"]));
        assert!(
            chosen_ask.params.get("live_context").is_none(),
            "a capture the person chose is not mixed with live frames"
        );
        clear_current_capture();

        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&crate::settings::Settings::default());
    }

}
