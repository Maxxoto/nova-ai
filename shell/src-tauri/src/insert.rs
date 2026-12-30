//! Writing a finished answer back into the application the capture came from.
//!
//! ⌘⏎ on a finished answer inserts it into the focused text element of the pid
//! recorded on the capture (`CurrentCapture::target_pid`, R1). The target is
//! resolved from that record and from nothing else — there is deliberately no
//! "what is frontmost now" query on the write path, because an answer that
//! streamed for a minute must land where the user asked, not where focus
//! drifted to while it was written.
//!
//! This rung (R2 of `docs/prd/write-the-answer-in-place.md`) writes through the
//! Accessibility API and refuses when it cannot; R3 adds the clipboard fallback
//! for the apps where that API is thin; R4 adds the rewrite: the text selected
//! when the ask went out is read, sent with the ask, and replaced in place; R5
//! refuses everything while macOS reports secure event input, so a password
//! field is neither written into nor read; R6 adds ⌘Z, which puts back the text
//! the last write replaced, addressed from the span the write recorded; R7
//! makes the panel honest when Accessibility is not granted — Copy becomes the
//! primary action and a trust chip names the permission that is missing; R8
//! records every insertion against the capture it was written for, so the
//! timeline can say where the text went. A
//! refusal is a sentence the panel can show, never a silent no-op.
//!
//! The write itself lives behind [`AxWriter`] and the fallback behind
//! [`ClipboardPaste`] so the addressing rule — the one thing a test can pin
//! without a second app on screen — is unit-tested, and the macOS
//! implementation is the only part that talks to ApplicationServices.

use serde::Serialize;

use crate::ask::CurrentCapture;

/// The application an insertion addresses: the one the capture was taken from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertTarget {
    capture_id: String,
    pid: u32,
}

impl InsertTarget {
    /// The only way to build a target. A capture that never learned a pid
    /// (region, fullscreen, the system picker, a record written before R1) has
    /// no address at all, so ⌘⏎ refuses instead of guessing at the frontmost
    /// application — which is the failure this PRD's R2 forbids.
    pub fn from_capture(capture: &CurrentCapture) -> Result<Self, InsertRefusal> {
        match capture.target_pid {
            Some(pid) => Ok(Self {
                capture_id: capture.id.clone(),
                pid,
            }),
            None => Err(InsertRefusal::NoCapturedTarget {
                capture_id: capture.id.clone(),
            }),
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn capture_id(&self) -> &str {
        &self.capture_id
    }
}

/// How the text reached the application. Accessibility first; the clipboard
/// carries the apps that will not take a programmatic write (R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertMethod {
    Accessibility,
    Clipboard,
}

impl InsertMethod {
    /// The wire word for this path, shared by the panel's report and the
    /// record kept against the capture (R8) — so the timeline says
    /// `accessibility` or `clipboard` and never a third name for either.
    pub fn as_str(self) -> &'static str {
        match self {
            InsertMethod::Accessibility => "accessibility",
            InsertMethod::Clipboard => "clipboard",
        }
    }
}

/// Where an insertion went, reported to the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Insertion {
    pub capture_id: String,
    pub target_pid: u32,
    pub method: InsertMethod,
}

/// The one action the panel offers for a finished answer. With Accessibility
/// granted it is the write R2–R6 built; without it, a copy — because a button
/// whose only outcome is a refusal is the silent failure R7 removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelAction {
    /// ⌘⏎ writes the answer into the captured app.
    Insert,
    /// ⌘⏎ puts the answer on the pasteboard instead.
    Copy,
}

/// What the panel may offer for a finished answer, and what its trust chip has
/// to say about why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteAffordance {
    /// The action ⌘⏎ and the footer button perform.
    pub primary: PanelAction,
    /// The button's words — the same verb the action performs.
    pub label: &'static str,
    /// The trust chip's sentence. Always words, never an icon alone: the chip
    /// says which permission is missing, not that something went wrong.
    pub trust: String,
    /// The permission the primary action waits on, if any. The panel opens
    /// `permissions::pane_for(this)` rather than a pane name of its own.
    pub missing_permission: Option<&'static str>,
    /// The Privacy pane that grants it, resolved through that map so the panel
    /// never hardcodes one.
    pub settings_pane: Option<&'static str>,
}

/// The permission a write into another app needs: it is what
/// `AXUIElementSetAttributeValue` and a posted ⌘V both ask the system for.
const WRITE_PERMISSION: &str = "accessibility";

/// Accessibility is the one permission this feature cannot work without, so it
/// decides the panel's primary action (R7): with it, ⌘⏎ writes; without it, ⌘⏎
/// copies and the trust chip names what is missing. A machine that cannot write
/// is never left with a button that fails silently.
pub fn write_affordance(accessibility_granted: bool) -> WriteAffordance {
    if accessibility_granted {
        return WriteAffordance {
            primary: PanelAction::Insert,
            label: "Insert",
            trust: "Accessibility granted — ⌘⏎ writes into the app you captured.".to_string(),
            missing_permission: None,
            settings_pane: None,
        };
    }
    WriteAffordance {
        primary: PanelAction::Copy,
        label: "Copy",
        trust: "Accessibility is not granted, so Ruoxi can only copy the answer.".to_string(),
        missing_permission: Some(WRITE_PERMISSION),
        settings_pane: crate::permissions::pane_for(WRITE_PERMISSION),
    }
}

/// Why nothing was written. Every variant says which capture and which app, so
/// the panel can name the reason instead of quietly failing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum InsertRefusal {
    /// The panel holds no capture at all (it was dismissed; the slot is
    /// cleared by `panel::hide`), so there is nothing to address.
    NoCapture,
    /// The capture exists but never learned a pid.
    NoCapturedTarget { capture_id: String },
    /// The answer is empty — writing it would clear the field it lands in.
    NoAnswer { capture_id: String },
    /// The target app has no focused element (nothing editable has focus).
    NoFocusedElement { capture_id: String, pid: u32 },
    /// The focused element exists but will not take a programmatic write.
    NotWritable {
        capture_id: String,
        pid: u32,
        detail: String,
    },
    /// Accessibility itself refused: no permission, or the app is gone.
    AccessibilityUnavailable {
        capture_id: String,
        pid: u32,
        detail: String,
    },
    /// Accessibility would not take the write and the clipboard fallback could
    /// not paste either. Carries the fallback's own reason, because that is the
    /// step the user can act on.
    ClipboardRefused {
        capture_id: String,
        pid: u32,
        detail: String,
    },
    /// The ask was a rewrite and the range it read is no longer there to put
    /// back — the field lost focus, the document closed, the app went away.
    /// Nothing is written: a write at the drifted caret would insert beside the
    /// text the user asked to replace.
    TransformTargetLost {
        capture_id: String,
        pid: u32,
        detail: String,
    },
    /// macOS has secure event input on: a password field (or any app that asked
    /// for it) owns the keyboard. The answer is not written there and the
    /// selection is not read out of it — a credential field is the one target
    /// this feature must never touch.
    SecureInput { capture_id: String, pid: u32 },
    /// The write call reported success but the target's focused text read back
    /// unchanged, so the insertion cannot be confirmed and is not recorded.
    TextUnchanged {
        capture_id: String,
        pid: u32,
        method: InsertMethod,
    },
    /// Either before or after the write the focused text could not be read,
    /// so the insertion cannot be confirmed and is not recorded.
    TargetUnreadable {
        capture_id: String,
        pid: u32,
        method: InsertMethod,
    },
    /// ⌘Z has nothing it can put back: no insertion since the panel opened, or
    /// the insertion it remembers belongs to another capture.
    NothingToUndo { capture_id: String },
    /// The span the answer occupies can no longer be addressed — the field lost
    /// focus, the document closed, the app will not take a programmatic write
    /// at all — so nothing is written at a caret that drifted elsewhere.
    UndoTargetLost {
        capture_id: String,
        pid: u32,
        detail: String,
    },
}

impl InsertRefusal {
    /// One line the panel can show. Names the pid because "the app" is the only
    /// thing the user can act on.
    pub fn message(&self) -> String {
        match self {
            Self::NoCapture => "Nothing to write into — open a capture first.".to_string(),
            Self::NoCapturedTarget { .. } => {
                "This capture has no window to write into. Take a window capture.".to_string()
            }
            Self::NoAnswer { .. } => "There is no answer to write yet.".to_string(),
            Self::NoFocusedElement { pid, .. } => format!(
                "Nothing is selected in the app that was captured (pid {pid}). Click into a text field and press ⌘⏎ again."
            ),
            Self::NotWritable { pid, .. } => format!(
                "The app that was captured (pid {pid}) does not accept text from other apps."
            ),
            Self::AccessibilityUnavailable { .. } => {
                "Ruoxi needs Accessibility permission to write into other apps.".to_string()
            }
            Self::ClipboardRefused { pid, detail, .. } => format!(
                "Ruoxi could not write into the app that was captured (pid {pid}): {detail}"
            ),
            Self::TransformTargetLost { pid, .. } => format!(
                "The text you selected in the app that was captured (pid {pid}) is no longer editable, so the rewrite was not written. Select it again and press ⌘⏎."
            ),
            Self::SecureInput { pid, .. } => format!(
                "A password field has the keyboard in the app that was captured (pid {pid}), so Ruoxi did not write there. Click into a normal text field and press ⌘⏎ again."
            ),
            Self::TextUnchanged { pid, method, .. } => format!(
                "Ruoxi could not confirm the {} write into the app that was captured (pid {pid}): its text did not change. Nothing was recorded — copy the answer and paste it yourself.",
                method.as_str()
            ),
            Self::TargetUnreadable { pid, method, .. } => format!(
                "Ruoxi could not confirm the {} write into the app that was captured (pid {pid}) because its text field could not be read. Nothing was recorded — check the field, and copy and paste the answer only if it has not appeared.",
                method.as_str()
            ),
            Self::NothingToUndo { .. } => {
                "There is nothing to undo — Ruoxi has not written into that app since it answered."
                    .to_string()
            }
            Self::UndoTargetLost { pid, .. } => format!(
                "The text Ruoxi wrote into the app that was captured (pid {pid}) can no longer be put back, because the app does not accept text from other apps there any more. Undo it in the app — its own ⌘Z still knows what it did."
            ),
        }
    }
}

/// The refusal as the panel receives it: the structured `reason` the UI can
/// branch on plus the sentence `message()` built from the same fields. Tauri
/// serialises a command's `Err` value, so without the message the panel would
/// have to re-phrase the refusal and could drift from the shell's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InsertFailure {
    #[serde(flatten)]
    pub refusal: InsertRefusal,
    pub message: String,
}

impl From<InsertRefusal> for InsertFailure {
    fn from(refusal: InsertRefusal) -> Self {
        let message = refusal.message();
        Self { refusal, message }
    }
}

/// What the Accessibility layer reports when it cannot write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxFailure {
    /// No focused element, or an app that is no longer running.
    NoFocusedElement,
    /// `AXSelectedText` on the focused element is not settable — a browser's
    /// web area, an Electron composer that ignores programmatic writes.
    NotWritable(String),
    /// The API refused outright: not trusted, or the app vanished.
    Unavailable(String),
}

impl AxFailure {
    /// One line for a refusal message or a log; the panel shows the sentence
    /// built from the refusal, not this.
    pub fn detail(&self) -> String {
        match self {
            Self::NoFocusedElement => "nothing has focus in that app".to_string(),
            Self::NotWritable(detail) | Self::Unavailable(detail) => detail.clone(),
        }
    }
}

/// The text a rewrite replaces, and the range it occupies in the focused
/// element. Read when the ask goes out (the user may click away while the
/// answer streams) and put back before the answer is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub text: String,
    /// Character offset of the selection in the focused element's value.
    pub location: i64,
    /// Length in characters; a caret (0) is not a selection to rewrite.
    pub length: i64,
}

/// The focused element's text before and after a write: the value `AXValue`
/// exposes plus the selected range, so an equal-range no-op is still caught.
/// `read_failed` keeps an AX error distinct from a field that merely exposes
/// no value: an unreadable snapshot is never a confirmed change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetTextSnapshot {
    pub value: Option<String>,
    pub selection: Option<Selection>,
    pub read_failed: bool,
}

impl TargetTextSnapshot {
    /// A snapshot with neither value nor selection — or one whose AX read
    /// failed — is a target whose text could not be read.
    pub fn is_readable(&self) -> bool {
        !self.read_failed && (self.value.is_some() || self.selection.is_some())
    }
}

fn read_target_snapshot<W: AxWriter + ?Sized>(writer: &W, pid: u32) -> TargetTextSnapshot {
    let value = writer.read_focused_text(pid);
    let selection = writer.read_target_range(pid);
    TargetTextSnapshot {
        value: value.as_ref().ok().cloned().flatten(),
        selection: selection.as_ref().ok().cloned().flatten(),
        read_failed: value.is_err() || selection.is_err(),
    }
}

/// The one platform call an insertion needs. Kept behind a trait so the
/// addressing rule is testable without a second application on screen.
pub trait AxWriter {
    /// Write `text` into the focused text element of `pid`, at the caret or over
    /// the selection. Addresses `pid` only — never "the frontmost app".
    fn write_focused_text(&self, pid: u32, text: &str) -> Result<(), AxFailure>;
    /// The focused element's full text value (`AXValue`) in `pid`; `Ok(None)`
    /// when the element exposes no readable text.
    fn read_focused_text(&self, pid: u32) -> Result<Option<String>, AxFailure>;
    /// What is selected in the focused text element of `pid`; `Ok(None)` when
    /// nothing is (a caret, or an element that exposes no selection).
    fn read_selection(&self, pid: u32) -> Result<Option<Selection>, AxFailure>;
    /// Put `location..location + length` back under the focused element of
    /// `pid`, so a write replaces exactly the text the ask read.
    fn select_range(&self, pid: u32, location: i64, length: i64) -> Result<(), AxFailure>;
    /// What a write would land on, read *before* it: the element's selected
    /// range with its text, or a caret as a zero-length range at the point of
    /// insertion. `<None>` when the element exposes no range at all, which is
    /// also when ⌘Z has no address to undo from.
    fn read_target_range(&self, pid: u32) -> Result<Option<Selection>, AxFailure>;
    /// Re-read the target after a write, waiting briefly for a platform paste
    /// to be handled. Tests read once with no wait; the macOS writer polls.
    fn await_target_snapshot(&self, pid: u32, _before: &TargetTextSnapshot) -> TargetTextSnapshot {
        read_target_snapshot(self, pid)
    }
}

/// What the pasteboard held before an insertion borrowed it: every item, as the
/// type/value pairs the platform reports. Restoring the pairs — rather than the
/// string we happened to read — is what keeps an image or a file the user copied
/// from turning into nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    items: Vec<Vec<(String, Vec<u8>)>>,
}

impl ClipboardSnapshot {
    /// The pasteboard type a plain string lives under.
    pub const TEXT_TYPE: &'static str = "public.utf8-plain-text";

    pub fn from_items(items: Vec<Vec<(String, Vec<u8>)>>) -> Self {
        Self { items }
    }

    pub fn items(&self) -> &[Vec<(String, Vec<u8>)>] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Whether macOS is in secure event input mode — set by a password field, or by
/// any app that asked for it system-wide. A trait for the same reason the other
/// two are: no unit test can focus a real password field, so the gate is a
/// switch a test flips and a single platform call in the shipping build.
pub trait SecureInput {
    fn is_enabled(&self) -> bool;
}

/// The clipboard half of the fallback: borrow the pasteboard for one paste, then
/// give it back. A trait for the same reason [`AxWriter`] is one — a test can
/// watch the borrow and the restore without a real pasteboard.
pub trait ClipboardPaste {
    /// What the pasteboard holds now.
    fn snapshot(&self) -> ClipboardSnapshot;
    /// Replace the pasteboard's contents with `text`.
    fn put(&self, text: &str) -> Result<(), String>;
    /// Synthesize ⌘V addressed to `pid` — never to whatever is frontmost.
    fn paste(&self, pid: u32) -> Result<(), String>;
    /// Put `previous` back exactly as it was found.
    fn restore(&self, previous: ClipboardSnapshot) -> Result<(), String>;
}

/// Where the user's focus was when an insertion started (R9): the frontmost
/// application, and the process the focused element belongs to.
///
/// Two pids, not one element reference: Accessibility publishes no identity for
/// a focused element that survives two reads, but it does publish who owns it —
/// and that is the half a write path can change without the user touching
/// anything. When the panel raised itself the frontmost app becomes this
/// process; when it took the keyboard through its non-activating window only
/// the owner of the focused element moves. Both are visible here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusState {
    /// The application macOS says is frontmost.
    pub app: u32,
    /// The application the focused element belongs to — our own pid when the
    /// panel's webview holds the keyboard.
    pub focus_owner: u32,
}

/// Reading and restoring the user's focus without ever taking it (R9). A trait
/// for the same reason [`AxWriter`] is one: the panel's promise — the frontmost
/// application and the focused element are where they were after ⌘⏎ — is only
/// provable if a test can put the focus somewhere and watch the move leave it
/// there, or put it back.
pub trait FocusAnchor {
    /// What has focus right now, in a read that activates nothing. `<None>` when
    /// the system will not say (no Accessibility trust, no session).
    fn focus_state(&self) -> Option<FocusState>;
    /// Give `state` its focus back: raise that application and let it restore
    /// its own focused element. Only called when an insertion displaced it — the
    /// panel never asks for its own window to be raised.
    fn restore_focus(&self, state: &FocusState) -> Result<(), String>;
}

/// Write `answer` into `target`: Accessibility first, the clipboard when the
/// app will not take a programmatic write, and a refusal when neither lands.
/// The target is passed in, never looked up. Every successful write path must
/// read the target's focused text before the write and again after it, and
/// refuses unless the reading changed — an unverifiable write is a refusal, not
/// a silently recorded success.
pub fn write_answer(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    target: &InsertTarget,
    answer: &str,
) -> Result<Insertion, InsertRefusal> {
    if answer.trim().is_empty() {
        return Err(InsertRefusal::NoAnswer {
            capture_id: target.capture_id.clone(),
        });
    }
    let before = read_target_snapshot(writer, target.pid);
    let refuse = |detail: String| InsertRefusal::AccessibilityUnavailable {
        capture_id: target.capture_id.clone(),
        pid: target.pid,
        detail,
    };
    match writer.write_focused_text(target.pid, answer) {
        Ok(()) => {
            confirm_target_text(writer, target, &before, InsertMethod::Accessibility)?;
            Ok(Insertion {
                capture_id: target.capture_id.clone(),
                target_pid: target.pid,
                method: InsertMethod::Accessibility,
            })
        }
        // The element exists and simply will not take the write, or there is no
        // focused element to address at all — a browser's web area, an Electron
        // composer. That is what a paste is for.
        Err(AxFailure::NotWritable(_)) | Err(AxFailure::NoFocusedElement) => {
            write_via_clipboard(writer, clipboard, target, answer, &before)
        }
        // Accessibility itself refused: not trusted, or the app vanished.
        // Posting ⌘V needs the same trust, so borrowing the clipboard would buy
        // a paste that cannot happen — refuse with the permission it needs.
        Err(AxFailure::Unavailable(detail)) => Err(refuse(detail)),
    }
}

/// R3: a write is only an insertion when the target's focused text changed.
/// An unreadable target and an unchanged target are different refusals, and
/// neither is recorded by the caller.
fn confirm_target_text(
    writer: &dyn AxWriter,
    target: &InsertTarget,
    before: &TargetTextSnapshot,
    method: InsertMethod,
) -> Result<(), InsertRefusal> {
    let after = writer.await_target_snapshot(target.pid, before);
    if !before.is_readable() || !after.is_readable() {
        return Err(InsertRefusal::TargetUnreadable {
            capture_id: target.capture_id.clone(),
            pid: target.pid,
            method,
        });
    }
    if &after == before {
        return Err(InsertRefusal::TextUnchanged {
            capture_id: target.capture_id.clone(),
            pid: target.pid,
            method,
        });
    }
    Ok(())
}

/// The fallback: remember the pasteboard, put the answer there, paste it into
/// the captured pid, and give the pasteboard back once the outcome is known.
/// The restore happens whether or not the paste worked — the clipboard is the
/// user's either way. The target is re-read before the restore so a slow
/// target cannot swap the answer for the user's earlier clipboard mid-paste;
/// a paste that changed nothing is refused as unconfirmed rather than recorded.
fn write_via_clipboard(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    target: &InsertTarget,
    answer: &str,
    before: &TargetTextSnapshot,
) -> Result<Insertion, InsertRefusal> {
    let previous = clipboard.snapshot();
    let refuse = |detail: String| InsertRefusal::ClipboardRefused {
        capture_id: target.capture_id.clone(),
        pid: target.pid,
        detail,
    };

    if let Err(detail) = clipboard.put(answer) {
        return Err(refuse(detail));
    }
    let pasted = clipboard.paste(target.pid);
    // Keep the answer on the pasteboard until the target is confirmed to have
    // consumed it, so a slow paste cannot be swapped for the user's earlier
    // clipboard and then read back as a change.
    let result = match pasted {
        Ok(()) => confirm_target_text(writer, target, before, InsertMethod::Clipboard).map(|()| {
            Insertion {
                capture_id: target.capture_id.clone(),
                target_pid: target.pid,
                method: InsertMethod::Clipboard,
            }
        }),
        Err(detail) => Err(refuse(detail)),
    };
    if let Err(detail) = clipboard.restore(previous) {
        eprintln!("ruoxi: could not restore the clipboard after an insertion: {detail}");
    }
    result
}

/// The rewrite (R4): the answer goes over exactly the range the ask read.
///
/// The range is put back first, because the user may have moved the caret while
/// the answer streamed — writing then would insert beside the text instead of
/// replacing it. The clipboard is deliberately not borrowed on this path: its
/// ⌘V lands wherever the caret is now, which for a rewrite is the corruption
/// R3's fallback is careful about. A range that cannot be put back is a
/// refusal, never a write somewhere else.
pub fn rewrite_selection(
    writer: &dyn AxWriter,
    target: &InsertTarget,
    answer: &str,
    selection: &Selection,
) -> Result<Insertion, InsertRefusal> {
    if answer.trim().is_empty() {
        return Err(InsertRefusal::NoAnswer {
            capture_id: target.capture_id.clone(),
        });
    }
    let lost = |failure: AxFailure| InsertRefusal::TransformTargetLost {
        capture_id: target.capture_id.clone(),
        pid: target.pid,
        detail: failure.detail(),
    };
    writer
        .select_range(target.pid, selection.location, selection.length)
        .map_err(lost)?;
    writer
        .write_focused_text(target.pid, answer)
        .map_err(lost)?;
    Ok(Insertion {
        capture_id: target.capture_id.clone(),
        target_pid: target.pid,
        method: InsertMethod::Accessibility,
    })
}

/// The selection an ask read, held until the answer to it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingTransform {
    capture_id: String,
    selection: Selection,
}

static PENDING_TRANSFORM: std::sync::Mutex<Option<PendingTransform>> = std::sync::Mutex::new(None);

fn pending_slot() -> std::sync::MutexGuard<'static, Option<PendingTransform>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    PENDING_TRANSFORM.lock().unwrap_or_else(|e| e.into_inner())
}

/// Drops the selection a dismissed or replaced capture was going to rewrite.
pub fn clear_pending_selection() {
    *pending_slot() = None;
}

fn remember_selection(capture_id: &str, selection: Selection) {
    *pending_slot() = Some(PendingTransform {
        capture_id: capture_id.to_string(),
        selection,
    });
}

/// Takes the selection recorded for `capture_id`. A match is consumed: the next
/// ⌘⏎ in that capture is a fresh answer, not a second rewrite of a range that
/// only exists once. A pending selection for another capture is left alone — an
/// ask about one capture can never rewrite text in another.
fn take_pending_from(
    slot: &mut Option<PendingTransform>,
    capture_id: &str,
) -> Option<Selection> {
    match slot.as_ref() {
        Some(pending) if pending.capture_id == capture_id => slot.take().map(|p| p.selection),
        _ => None,
    }
}

/// What the last write did, kept until ⌘Z puts the text back (R6).
///
/// `location..location + length` is the span the answer occupies in the
/// captured app — the caret the write landed at, grown by the answer's own
/// length — and `replaced` is the text that was there before it, empty string
/// included for a plain insertion. That pair is the whole undo: select the
/// span, write the old text over it. Nothing about the capture, the app or the
/// sidecar is needed, which is why the panel can own this instead of the
/// target app's undo stack, which never saw an edit it could name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoPoint {
    capture_id: String,
    pid: u32,
    location: i64,
    length: i64,
    replaced: String,
}

static UNDO_POINT: std::sync::Mutex<Option<UndoPoint>> = std::sync::Mutex::new(None);

fn undo_slot() -> std::sync::MutexGuard<'static, Option<UndoPoint>> {
    UNDO_POINT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Drops the undo a dismissed or replaced capture was holding: a range is only
/// addressable while the panel that wrote it is showing that capture.
pub fn clear_undo_point() {
    *undo_slot() = None;
}

/// The undo recorded for `capture_id`, left in the slot: a refusal (secure
/// input, a target that went away) must not cost the user the undo they can
/// still make once the field is back.
fn peek_undo_from<'a>(
    slot: &'a Option<UndoPoint>,
    capture_id: &str,
) -> Option<&'a UndoPoint> {
    slot.as_ref().filter(|point| point.capture_id == capture_id)
}

/// Reads what the user has selected in the captured app, at ask time, and holds
/// it for the write that answers the question.
///
/// A read that fails is not an ask failure: the ask goes out without context and
/// ⌘⏎ inserts rather than rewrites. Every ask clears what the previous one
/// recorded first, so a stale range can never be replaced by a later answer.
///
/// R5: while secure event input is on (a password field has the keyboard) the
/// selection is not read at all, so no credential ever rides an ask as context.
pub fn read_selection_for_ask(capture: &CurrentCapture) -> Option<Selection> {
    read_selection_for_ask_with(&platform::Writer, &platform::SecureKeyboard, capture)
}

fn read_selection_for_ask_with(
    writer: &dyn AxWriter,
    secure: &dyn SecureInput,
    capture: &CurrentCapture,
) -> Option<Selection> {
    clear_pending_selection();
    let target = InsertTarget::from_capture(capture).ok()?;
    if secure.is_enabled() {
        eprintln!(
            "ruoxi: not reading a selection in pid {}: a password field has the keyboard",
            target.pid
        );
        return None;
    }
    match writer.read_selection(target.pid) {
        Ok(Some(selection)) if !selection.text.trim().is_empty() => {
            remember_selection(target.capture_id(), selection.clone());
            Some(selection)
        }
        Ok(_) => None,
        Err(failure) => {
            eprintln!(
                "ruoxi: no selection to rewrite in pid {}: {}",
                target.pid,
                failure.detail()
            );
            None
        }
    }
}

/// ⌘⏎ on the finished answer. The capture the panel is showing supplies the
/// address; the panel's own answer text is what lands there. When the ask read a
/// selection, that range is what the answer replaces.
/// What the panel's footer offers for a finished answer (R7). The shell
/// answers, not the UI: whether this process may write into another app is the
/// OS's verdict, read where the pane map lives.
#[tauri::command]
pub fn panel_write_affordance() -> WriteAffordance {
    write_affordance(crate::permissions::accessibility_granted())
}

/// The primary action when it is `Copy`: the answer goes to the pasteboard
/// instead of into another app. Same pasteboard the clipboard fallback borrows
/// (R3), except nothing is pasted and nothing is given back — the user asked
/// for the text.
#[tauri::command]
pub fn copy_answer(text: String) -> Result<(), String> {
    platform::Clipboard.put(&text)
}

#[tauri::command]
pub fn insert_answer(
    app: tauri::AppHandle,
    text: String,
) -> Result<Insertion, InsertFailure> {
    insert_answer_with_record(
        &platform::Writer,
        &platform::Clipboard,
        &platform::SecureKeyboard,
        &platform::Focus,
        crate::ask::current_capture(),
        &text,
        |insertion| record_insertion(&app, insertion),
    )
    .map_err(InsertFailure::from)
}

/// R3/R8: the write runs first and its record is written only after it was
/// confirmed. A refusal leaves the capture store untouched.
#[allow(clippy::too_many_arguments)]
fn insert_answer_with_record<F>(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    secure: &dyn SecureInput,
    focus: &dyn FocusAnchor,
    capture: Option<CurrentCapture>,
    text: &str,
    record: F,
) -> Result<Insertion, InsertRefusal>
where
    F: FnOnce(&Insertion),
{
    let insertion = insert_text_with(writer, clipboard, secure, focus, capture, text)?;
    record(&insertion);
    Ok(insertion)
}

/// Records an insertion against its capture (R8), addressed by the store root
/// every other capture command opens. Split from the command so a test drives
/// it without a `tauri::AppHandle`.
pub fn record_insertion_at(
    root: &std::path::Path,
    insertion: &Insertion,
) -> Result<(), String> {
    let store = crate::capture_store::CaptureStore::open(root).map_err(|e| e.to_string())?;
    match store
        .record_insertion(&insertion.capture_id, insertion.method.as_str())
        .map_err(|e| e.to_string())?
    {
        Some(_) => Ok(()),
        // Nothing to hang the record on: a cache that lost the capture. The
        // write happened; there is no panel sentence to show for this.
        None => Err(format!("capture not found: {}", insertion.capture_id)),
    }
}

/// The command's half of `record_insertion_at`: resolves the app data directory
/// the capture store lives in and reports a failure without failing the write.
fn record_insertion(app: &tauri::AppHandle, insertion: &Insertion) {
    use tauri::Manager;
    let data_dir = match app.path().app_data_dir() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("ruoxi: could not record the insertion, no data dir: {e}");
            return;
        }
    };
    if let Err(e) = record_insertion_at(&data_dir, insertion) {
        eprintln!("ruoxi: could not record the insertion: {e}");
    }
}

/// The whole ⌘⏎ path, with the platform passed in so this shape is testable:
/// secure input first, then the target the capture recorded, then the rewrite or
/// the insertion.
pub(crate) fn insert_text_with(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    secure: &dyn SecureInput,
    focus: &dyn FocusAnchor,
    capture: Option<CurrentCapture>,
    text: &str,
) -> Result<Insertion, InsertRefusal> {
    let mut undo = undo_slot();
    let mut pending = pending_slot();
    insert_text_recording(
        writer,
        clipboard,
        secure,
        focus,
        capture,
        text,
        &mut pending,
        &mut undo,
    )
}

/// The same shape with the two slots passed in, so a test drives the rewrite and
/// the undo it records without sharing the module's statics with another test.
///
/// The focus is read here, before the first platform call, and checked again
/// before this returns (R9): the panel moves text, never the user's focus.
fn insert_text_recording(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    secure: &dyn SecureInput,
    focus: &dyn FocusAnchor,
    capture: Option<CurrentCapture>,
    text: &str,
    pending: &mut Option<PendingTransform>,
    undo: &mut Option<UndoPoint>,
) -> Result<Insertion, InsertRefusal> {
    let focus_before = focus.focus_state();
    let outcome = insert_text_holding_focus(writer, clipboard, secure, capture, text, pending, undo);
    keep_focus(focus, focus_before);
    outcome
}

/// The write itself: the ask's selection, the target, and the two paths that
/// carry the text. Split from [`insert_text_recording`] so the focus guard wraps
/// every outcome — a refusal moves no focus either.
fn insert_text_holding_focus(
    writer: &dyn AxWriter,
    clipboard: &dyn ClipboardPaste,
    secure: &dyn SecureInput,
    capture: Option<CurrentCapture>,
    text: &str,
    pending: &mut Option<PendingTransform>,
    undo: &mut Option<UndoPoint>,
) -> Result<Insertion, InsertRefusal> {
    let capture = capture.ok_or(InsertRefusal::NoCapture)?;
    let target = InsertTarget::from_capture(&capture)?;
    // R5: while a password field owns the keyboard there is no write and no
    // rewrite — not through Accessibility, and not through the clipboard, whose
    // ⌘V would land in the same credential field.
    if secure.is_enabled() {
        return Err(InsertRefusal::SecureInput {
            capture_id: target.capture_id.clone(),
            pid: target.pid,
        });
    }
    match take_pending_from(pending, target.capture_id()) {
        Some(selection) => {
            let insertion = rewrite_selection(writer, &target, text, &selection)?;
            // The rewrite put the recorded range back itself, so the span the
            // answer occupies is that range grown to the answer's length.
            *undo = Some(undo_point(&insertion, &selection, text));
            Ok(insertion)
        }
        None => {
            // Where the answer will land, read before the write: afterwards the
            // caret sits at its end and nothing reports the span the answer
            // occupies. A read that fails costs the undo, never the insertion.
            let landing = writer.read_target_range(target.pid).ok().flatten();
            let insertion = write_answer(writer, clipboard, &target, text)?;
            *undo = landing
                .as_ref()
                .map(|landing| undo_point(&insertion, landing, text));
            Ok(insertion)
        }
    }
}

/// The panel's promise while it moves text (R9): the frontmost application and
/// the element that had the user's focus are exactly where they were before the
/// insertion. Read before the write and again after it — including after a
/// refusal, which moves nothing either.
///
/// A change is repaired by giving the focus back. A repair that cannot run is
/// logged, never turned into a refusal: the text landed, and the honest thing to
/// report about a repair is the repair, not the write.
fn keep_focus(focus: &dyn FocusAnchor, before: Option<FocusState>) {
    let (Some(before), Some(after)) = (before, focus.focus_state()) else {
        // A machine that cannot report its focus (no trust, no session) is not
        // evidence that focus moved, so nothing is put back on a guess.
        return;
    };
    if after == before {
        return;
    }
    eprintln!(
        "ruoxi: the insertion moved focus from pid {} (element owned by {}) to pid {} (element owned by {}), putting it back",
        before.app, before.focus_owner, after.app, after.focus_owner
    );
    if let Err(detail) = focus.restore_focus(&before) {
        eprintln!(
            "ruoxi: could not give pid {} its focus back after an insertion: {detail}",
            before.app
        );
    }
}

/// The span a write left behind: the range it landed on, extended by the answer.
fn undo_point(insertion: &Insertion, landing: &Selection, answer: &str) -> UndoPoint {
    UndoPoint {
        capture_id: insertion.capture_id.clone(),
        pid: insertion.target_pid,
        location: landing.location,
        length: answer.chars().count() as i64,
        replaced: landing.text.clone(),
    }
}

/// ⌘Z in the panel: put back the text the last insertion replaced (R6).
///
/// This is the panel's undo, not the target app's. Nothing was typed there, so
/// its own undo stack never recorded an edit it could name; the only thing that
/// knows what the answer displaced is the span captured when it was written.
/// The range is selected again first — the user may have moved the caret while
/// reading — and a range that cannot be selected writes nothing at all.
#[tauri::command]
pub fn undo_insertion() -> Result<Insertion, InsertFailure> {
    undo_with(
        &platform::Writer,
        &platform::SecureKeyboard,
        crate::ask::current_capture(),
        &mut undo_slot(),
    )
    .map_err(InsertFailure::from)
}

fn undo_with(
    writer: &dyn AxWriter,
    secure: &dyn SecureInput,
    capture: Option<CurrentCapture>,
    undo: &mut Option<UndoPoint>,
) -> Result<Insertion, InsertRefusal> {
    let capture = capture.ok_or(InsertRefusal::NoCapture)?;
    let Some(point) = peek_undo_from(undo, &capture.id) else {
        return Err(InsertRefusal::NothingToUndo {
            capture_id: capture.id.clone(),
        });
    };
    // R5 decides what the panel may touch, not which direction the text goes: a
    // password field keeps the keyboard while ⌘Z is pressed.
    if secure.is_enabled() {
        return Err(InsertRefusal::SecureInput {
            capture_id: point.capture_id.clone(),
            pid: point.pid,
        });
    }
    let point = point.clone();
    let lost = |failure: AxFailure| InsertRefusal::UndoTargetLost {
        capture_id: point.capture_id.clone(),
        pid: point.pid,
        detail: failure.detail(),
    };
    writer
        .select_range(point.pid, point.location, point.length)
        .map_err(lost)?;
    writer
        .write_focused_text(point.pid, &point.replaced)
        .map_err(lost)?;
    // Consumed only once the old text is back, so a refusal above leaves the
    // undo in place for a second ⌘Z. One step is the whole gesture: the panel
    // offers "undo the insertion", not a redo stack.
    *undo = None;
    Ok(Insertion {
        capture_id: point.capture_id,
        target_pid: point.pid,
        method: InsertMethod::Accessibility,
    })
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{
        AxFailure, AxWriter, ClipboardPaste, ClipboardSnapshot, FocusAnchor, FocusState,
        SecureInput, Selection,
    };
    use core_foundation::base::{CFRelease, CFType, CFTypeRef, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::event::{CGEvent, CGEventFlags};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{
        NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting,
    };
    use objc2_foundation::{NSArray, NSData, NSString};
    use std::ffi::c_void;

    /// `AXUIElementRef` — an opaque `CFType` in ApplicationServices.
    type AxUiElementRef = *mut c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXUIElementCreateApplication(pid: libc::pid_t) -> AxUiElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AxUiElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: AxUiElementRef,
            attribute: CFStringRef,
            value: CFTypeRef,
        ) -> i32;
        fn AXUIElementIsAttributeSettable(
            element: AxUiElementRef,
            attribute: CFStringRef,
            settable: *mut bool,
        ) -> i32;
        fn AXValueCreate(the_type: u32, value: *const c_void) -> CFTypeRef;
        fn AXValueGetType(value: CFTypeRef) -> u32;
        fn AXValueGetValue(value: CFTypeRef, the_type: u32, value: *mut c_void) -> bool;
        /// The system-wide element: the one handle that can answer what has
        /// focus outside this process.
        fn AXUIElementCreateSystemWide() -> AxUiElementRef;
        fn AXUIElementGetPid(element: AxUiElementRef, pid: *mut libc::pid_t) -> i32;
    }

    const AX_ERROR_SUCCESS: i32 = 0;
    /// `kAXErrorAPIDisabled` — this process is not trusted for Accessibility.
    const AX_ERROR_API_DISABLED: i32 = -25211;
    /// `kAXErrorAttributeUnsupported`.
    const AX_ERROR_ATTRIBUTE_UNSUPPORTED: i32 = -25205;

    /// The attribute insertion sets. `AXSelectedText` writes at the caret and
    /// replaces a selection, which is the write every editable text element
    /// that accepts a programmatic one exposes — the alternative, replacing the
    /// element's whole `AXValue`, would overwrite text the user did not select.
    const AX_SELECTED_TEXT: &str = "AXSelectedText";
    const AX_SELECTED_TEXT_RANGE: &str = "AXSelectedTextRange";
    const AX_VALUE: &str = "AXValue";
    const AX_FOCUSED_UI_ELEMENT: &str = "AXFocusedUIElement";
    /// The frontmost application, read from the system-wide element — the one
    /// attribute that reports whose menu bar is up without asking our own window.
    const AX_FOCUSED_APPLICATION: &str = "AXFocusedApplication";
    /// What raises an application again when an insertion displaced it (R9).
    const AX_FRONTMOST: &str = "AXFrontmost";
    /// `kAXValueCFRangeType` — the type `AXSelectedTextRange` is wrapped in.
    const AX_VALUE_CF_RANGE: u32 = 4;

    /// The string an AX attribute returned, or `None` when it is not a
    /// `CFString`. `AXValue` is often a `CFNumber` on controls that are not
    /// text fields (a checkbox or slider); casting that to `CFStringRef` would
    /// be CoreFoundation type confusion. Consumes the create-rule reference.
    pub(super) fn ax_value_string(value: CFTypeRef) -> Option<String> {
        let owned = unsafe { CFType::wrap_under_create_rule(value) };
        owned.downcast::<CFString>().map(|text| text.to_string())
    }

    /// `CFRange`, the payload of an `AXValue` of type `kAXValueCFRangeType`.
    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    /// An owned `AXUIElementRef`; released exactly once.
    struct AxElement(AxUiElementRef);

    impl Drop for AxElement {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0 as CFTypeRef) };
            }
        }
    }

    /// The accessibility handle for `pid`, the captured app — the only address
    /// this module ever resolves.
    fn app_element(pid: u32) -> Result<AxElement, AxFailure> {
        if pid == 0 || pid > i32::MAX as u32 {
            return Err(AxFailure::Unavailable(format!("{pid} is not a pid")));
        }
        let app = AxElement(unsafe { AXUIElementCreateApplication(pid as libc::pid_t) });
        if app.0.is_null() {
            return Err(AxFailure::Unavailable(format!(
                "no accessibility handle for pid {pid}"
            )));
        }
        Ok(app)
    }

    /// The element that has focus in `pid`, never the frontmost application.
    fn focused_element(pid: u32) -> Result<AxElement, AxFailure> {
        let app = app_element(pid)?;
        copy_element(&app, AX_FOCUSED_UI_ELEMENT)
    }

    fn copy_element(app: &AxElement, attribute: &str) -> Result<AxElement, AxFailure> {
        let name = CFString::new(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        let status = unsafe {
            AXUIElementCopyAttributeValue(app.0, name.as_concrete_TypeRef(), &mut value)
        };
        if status == AX_ERROR_SUCCESS && !value.is_null() {
            Ok(AxElement(value as AxUiElementRef))
        } else if status == AX_ERROR_ATTRIBUTE_UNSUPPORTED {
            Err(AxFailure::NoFocusedElement)
        } else {
            Err(AxFailure::Unavailable(format!(
                "AXFocusedUIElement failed with AX error {status}"
            )))
        }
    }

    /// The commented attribute as a `CFRange`; `Ok(None)` when the element does
    /// not expose one (a plain text label, an app with no selection support).
    fn copy_range(element: &AxElement, attribute: &str) -> Result<Option<CFRange>, AxFailure> {
        let name = CFString::new(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        let status = unsafe {
            AXUIElementCopyAttributeValue(element.0, name.as_concrete_TypeRef(), &mut value)
        };
        if status == AX_ERROR_ATTRIBUTE_UNSUPPORTED {
            return Ok(None);
        }
        if status != AX_ERROR_SUCCESS || value.is_null() {
            return Err(AxFailure::Unavailable(format!(
                "{attribute} read failed with AX error {status}"
            )));
        }
        // Owned from here on, whether or not it turns out to be a range.
        let owned = AxElement(value as AxUiElementRef);
        if unsafe { AXValueGetType(owned.0 as CFTypeRef) } != AX_VALUE_CF_RANGE {
            return Ok(None);
        }
        let mut range = CFRange::default();
        let ok = unsafe {
            AXValueGetValue(
                owned.0 as CFTypeRef,
                AX_VALUE_CF_RANGE,
                &mut range as *mut CFRange as *mut c_void,
            )
        };
        if ok {
            Ok(Some(range))
        } else {
            Ok(None)
        }
    }

    /// The real writer. `pid` is the captured app and the only address used.
    pub struct Writer;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        /// HIToolbox's secure event input flag — the one macOS switch a password
        /// field (or any app that asked for it) sets for the whole session. It
        /// returns a `Boolean`, which is an `unsigned char`, not a Rust `bool`.
        fn IsSecureEventInputEnabled() -> u8;
    }

    /// Whether a password field owns the keyboard right now.
    pub struct SecureKeyboard;

    /// The user's focus, read and — only when an insertion moved it — restored.
    pub struct Focus;

    impl FocusAnchor for Focus {
        fn focus_state(&self) -> Option<FocusState> {
            let system = AxElement(unsafe { AXUIElementCreateSystemWide() });
            if system.0.is_null() {
                return None;
            }
            let frontmost = copy_element(&system, AX_FOCUSED_APPLICATION).ok()?;
            let app = owned_pid(&frontmost)?;
            // The focused element is read from the system-wide element as well,
            // so it answers even when the panel's own webview carries it — that
            // is the half of the state a write path steals without activating.
            let focus_owner = copy_element(&system, AX_FOCUSED_UI_ELEMENT)
                .ok()
                .and_then(|element| owned_pid(&element))
                .unwrap_or(app);
            Some(FocusState { app, focus_owner })
        }

        fn restore_focus(&self, state: &FocusState) -> Result<(), String> {
            let app = app_element(state.focus_owner).map_err(|failure| failure.detail())?;
            let name = CFString::new(AX_FRONTMOST);
            let value = CFBoolean::true_value();
            let status = unsafe {
                AXUIElementSetAttributeValue(
                    app.0,
                    name.as_concrete_TypeRef(),
                    value.as_CFTypeRef(),
                )
            };
            if status != AX_ERROR_SUCCESS {
                return Err(format!("AXFrontmost failed with AX error {status}"));
            }
            match self.focus_state() {
                Some(after) if after.focus_owner == state.focus_owner => Ok(()),
                Some(after) => Err(format!(
                    "pid {} still owns the focus after it was raised",
                    after.focus_owner
                )),
                None => Err("the focus could not be read back".to_string()),
            }
        }
    }

    /// The pid an element belongs to, or `<None>` when it will not say.
    fn owned_pid(element: &AxElement) -> Option<u32> {
        let mut pid: libc::pid_t = 0;
        let status = unsafe { AXUIElementGetPid(element.0, &mut pid) };
        (status == AX_ERROR_SUCCESS && pid > 0).then_some(pid as u32)
    }

    impl SecureInput for SecureKeyboard {
        fn is_enabled(&self) -> bool {
            unsafe { IsSecureEventInputEnabled() != 0 }
        }
    }

    impl AxWriter for Writer {
        fn write_focused_text(&self, pid: u32, text: &str) -> Result<(), AxFailure> {
            let focused = focused_element(pid)?;
            let attribute = CFString::new(AX_SELECTED_TEXT);

            let mut settable = false;
            let status = unsafe {
                AXUIElementIsAttributeSettable(
                    focused.0,
                    attribute.as_concrete_TypeRef(),
                    &mut settable,
                )
            };
            if status != AX_ERROR_SUCCESS {
                return Err(AxFailure::Unavailable(format!(
                    "AXIsAttributeSettable(AXSelectedText) failed with AX error {status}"
                )));
            }
            if !settable {
                return Err(AxFailure::NotWritable(
                    "AXSelectedText is not settable on the focused element".to_string(),
                ));
            }

            let value = CFString::new(text);
            let status = unsafe {
                AXUIElementSetAttributeValue(
                    focused.0,
                    attribute.as_concrete_TypeRef(),
                    value.as_CFTypeRef(),
                )
            };
            match status {
                AX_ERROR_SUCCESS => Ok(()),
                AX_ERROR_API_DISABLED => Err(AxFailure::Unavailable(
                    "accessibility permission is not granted".to_string(),
                )),
                other => Err(AxFailure::Unavailable(format!(
                    "AXUIElementSetAttributeValue(AXSelectedText) failed with AX error {other}"
                ))),
            }
        }

        fn read_focused_text(&self, pid: u32) -> Result<Option<String>, AxFailure> {
            let focused = focused_element(pid)?;
            let name = CFString::new(AX_VALUE);
            let mut value: CFTypeRef = std::ptr::null();
            let status = unsafe {
                AXUIElementCopyAttributeValue(focused.0, name.as_concrete_TypeRef(), &mut value)
            };
            if status == AX_ERROR_ATTRIBUTE_UNSUPPORTED {
                return Ok(None);
            }
            if status != AX_ERROR_SUCCESS || value.is_null() {
                return Err(AxFailure::Unavailable(format!(
                    "AXValue read failed with AX error {status}"
                )));
            }
            // A checkbox or slider exposes an AXValue that is not a string;
            // a wrong type reads as "no text" rather than type-confusing CF.
            Ok(ax_value_string(value))
        }

        fn await_target_snapshot(
            &self,
            pid: u32,
            before: &super::TargetTextSnapshot,
        ) -> super::TargetTextSnapshot {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
            loop {
                let snapshot = super::read_target_snapshot(self, pid);
                if snapshot != *before || std::time::Instant::now() >= deadline {
                    return snapshot;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }

        fn read_selection(&self, pid: u32) -> Result<Option<Selection>, AxFailure> {
            match self.read_target_range(pid)? {
                // A caret is not a selection to rewrite (R4): the answer is
                // inserted beside it, not written over anything.
                Some(selection) if selection.length > 0 && !selection.text.is_empty() => {
                    Ok(Some(selection))
                }
                _ => Ok(None),
            }
        }

        fn read_target_range(&self, pid: u32) -> Result<Option<Selection>, AxFailure> {
            let focused = focused_element(pid)?;

            let name = CFString::new(AX_SELECTED_TEXT);
            let mut value: CFTypeRef = std::ptr::null();
            let status = unsafe {
                AXUIElementCopyAttributeValue(
                    focused.0,
                    name.as_concrete_TypeRef(),
                    &mut value,
                )
            };
            if status == AX_ERROR_ATTRIBUTE_UNSUPPORTED {
                return Ok(None);
            }
            if status != AX_ERROR_SUCCESS || value.is_null() {
                return Err(AxFailure::Unavailable(format!(
                    "AXSelectedText read failed with AX error {status}"
                )));
            }
            let Some(text) = ax_value_string(value) else {
                return Ok(None);
            };

            // The range is what makes the write exact: the text alone would let
            // the write land at a caret that moved while the answer ran, and it
            // is also the span ⌘Z selects again to put the text back (R6).
            let Some(range) = copy_range(&focused, AX_SELECTED_TEXT_RANGE)? else {
                return Ok(None);
            };
            Ok(Some(Selection {
                text,
                location: range.location as i64,
                length: range.length as i64,
            }))
        }

        fn select_range(&self, pid: u32, location: i64, length: i64) -> Result<(), AxFailure> {
            let focused = focused_element(pid)?;
            let range = CFRange {
                location: location as isize,
                length: length as isize,
            };
            let value = unsafe {
                AXValueCreate(
                    AX_VALUE_CF_RANGE,
                    &range as *const CFRange as *const c_void,
                )
            };
            if value.is_null() {
                return Err(AxFailure::Unavailable(
                    "AXValueCreate(AXSelectedTextRange) failed".to_string(),
                ));
            }
            let owned = AxElement(value as AxUiElementRef);
            let name = CFString::new(AX_SELECTED_TEXT_RANGE);
            let status = unsafe {
                AXUIElementSetAttributeValue(
                    focused.0,
                    name.as_concrete_TypeRef(),
                    owned.0 as CFTypeRef,
                )
            };
            match status {
                AX_ERROR_SUCCESS => Ok(()),
                AX_ERROR_API_DISABLED => Err(AxFailure::Unavailable(
                    "accessibility permission is not granted".to_string(),
                )),
                other => Err(AxFailure::NotWritable(format!(
                    "AXSelectedTextRange is not settable on the focused element (AX error {other})"
                ))),
            }
        }
    }

    /// `V` on the US layout; a paste is a keycode, not a character, so the
    /// layout's own key mapping is what the target app already uses.
    const V_KEYCODE: u16 = 9;

    /// The clipboard fallback: NSPasteboard plus one synthesized ⌘V posted to
    /// the captured pid.
    pub struct Clipboard;

    impl ClipboardPaste for Clipboard {
        fn snapshot(&self) -> ClipboardSnapshot {
            let board = NSPasteboard::generalPasteboard();
            let mut items: Vec<Vec<(String, Vec<u8>)>> = Vec::new();

            if let Some(board_items) = board.pasteboardItems() {
                for item in board_items.iter() {
                    let mut pairs = Vec::new();
                    for kind in item.types().iter() {
                        if let Some(data) = item.dataForType(&kind) {
                            pairs.push((kind.to_string(), data.to_vec()));
                        }
                    }
                    if !pairs.is_empty() {
                        items.push(pairs);
                    }
                }
            } else if let Some(kinds) = board.types() {
                // A pasteboard written the pre-item way has no items, only types.
                let mut pairs = Vec::new();
                for kind in kinds.iter() {
                    if let Some(data) = board.dataForType(&kind) {
                        pairs.push((kind.to_string(), data.to_vec()));
                    }
                }
                if !pairs.is_empty() {
                    items.push(pairs);
                }
            }

            ClipboardSnapshot::from_items(items)
        }

        fn put(&self, text: &str) -> Result<(), String> {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            let value = NSString::from_str(text);
            let kind = unsafe { NSPasteboardTypeString };
            if board.setString_forType(&value, kind) {
                Ok(())
            } else {
                Err("the pasteboard refused the answer".to_string())
            }
        }

        fn paste(&self, pid: u32) -> Result<(), String> {
            if pid == 0 || pid > i32::MAX as u32 {
                return Err(format!("{pid} is not a pid"));
            }
            for keydown in [true, false] {
                let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
                    .map_err(|_| "no event source for ⌘V".to_string())?;
                let event = CGEvent::new_keyboard_event(source, V_KEYCODE, keydown)
                    .map_err(|_| "the system refused to build ⌘V".to_string())?;
                event.set_flags(CGEventFlags::CGEventFlagCommand);
                // Addressed to the captured app. `CGEventPost` would send it to
                // whatever is frontmost, which is the drift R2 forbids.
                event.post_to_pid(pid as libc::pid_t);
            }
            // The target reads the pasteboard on its own run loop once the key
            // events dispatch, so the pasteboard has to still hold the answer
            // when this returns; the restore happens after it.
            std::thread::sleep(std::time::Duration::from_millis(120));
            Ok(())
        }

        fn restore(&self, previous: ClipboardSnapshot) -> Result<(), String> {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            if previous.is_empty() {
                return Ok(());
            }
            let mut objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = Vec::new();
            for item in previous.items() {
                let board_item = NSPasteboardItem::new();
                for (kind, bytes) in item {
                    board_item.setData_forType(
                        &NSData::with_bytes(bytes),
                        &NSString::from_str(kind),
                    );
                }
                objects.push(ProtocolObject::from_retained(board_item));
            }
            let array = NSArray::from_retained_slice(&objects);
            if board.writeObjects(&array) {
                Ok(())
            } else {
                Err("the pasteboard refused the previous contents".to_string())
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::{
        AxFailure, AxWriter, ClipboardPaste, ClipboardSnapshot, FocusAnchor, FocusState,
        SecureInput, Selection,
    };

    pub struct Writer;

    /// No insertion path exists off macOS (`Writer` refuses every write), so
    /// there is no password field to protect and the flag is never on.
    pub struct SecureKeyboard;

    /// Nothing can be written here, so nothing can move the focus either. A read
    /// that cannot see the session's focus is `<None>` — never a guess that
    /// makes the guard raise an application.
    pub struct Focus;

    impl FocusAnchor for Focus {
        fn focus_state(&self) -> Option<FocusState> {
            None
        }

        fn restore_focus(&self, _state: &FocusState) -> Result<(), String> {
            Err("restoring the focus to another app is macOS-only".to_string())
        }
    }

    impl SecureInput for SecureKeyboard {
        fn is_enabled(&self) -> bool {
            false
        }
    }

    impl AxWriter for Writer {
        fn write_focused_text(&self, _pid: u32, _text: &str) -> Result<(), AxFailure> {
            Err(AxFailure::Unavailable(
                "writing into another app is macOS-only".to_string(),
            ))
        }

        fn read_focused_text(&self, _pid: u32) -> Result<Option<String>, AxFailure> {
            Ok(None)
        }

        fn read_selection(&self, _pid: u32) -> Result<Option<Selection>, AxFailure> {
            Ok(None)
        }

        fn read_target_range(&self, _pid: u32) -> Result<Option<Selection>, AxFailure> {
            Ok(None)
        }

        fn select_range(&self, _pid: u32, _location: i64, _length: i64) -> Result<(), AxFailure> {
            Err(AxFailure::Unavailable(
                "writing into another app is macOS-only".to_string(),
            ))
        }
    }

    pub struct Clipboard;

    impl ClipboardPaste for Clipboard {
        fn snapshot(&self) -> ClipboardSnapshot {
            ClipboardSnapshot::default()
        }

        fn put(&self, _text: &str) -> Result<(), String> {
            Err("the clipboard fallback is macOS-only".to_string())
        }

        fn paste(&self, _pid: u32) -> Result<(), String> {
            Err("the clipboard fallback is macOS-only".to_string())
        }

        fn restore(&self, _previous: ClipboardSnapshot) -> Result<(), String> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use crate::ask::CurrentCapture;

    fn capture(id: &str, target_pid: Option<u32>) -> CurrentCapture {
        CurrentCapture {
            id: id.to_string(),
            scope: "window".to_string(),
            width: 1440,
            height: 900,
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 2.0,
            display_id: "1".to_string(),
            target_pid,
            selection: None,
            held_by_user: false,
        }
    }

    /// A stand-in for the platform: records every write it is asked for, and
    /// fails the way a real app does when it is asked to take text it will not.
    struct RecordingAxWriter {
        writes: Mutex<Vec<(u32, String)>>,
        /// Every `select_range` call, as (pid, location, length).
        selections: Mutex<Vec<(u32, i64, i64)>>,
        /// Every `read_selection` call's pid.
        reads: Mutex<Vec<u32>>,
        /// Every `read_target_range` call's pid — the pre-write read that is not
        /// the ask's selection read.
        target_reads: Mutex<Vec<u32>>,
        failure: Mutex<Option<AxFailure>>,
        select_failure: Mutex<Option<AxFailure>>,
        /// What the focused element has selected, when it has anything.
        selection: Mutex<Option<Selection>>,
        /// The focused element's full text, when it exposes one. A write
        /// appends the answer unless `leave_text_unchanged` simulates a no-op.
        focused_text: Mutex<Option<String>>,
        leave_text_unchanged: Mutex<bool>,
        /// Scripted `read_focused_text` answers consumed before `focused_text`.
        text_readings: Mutex<VecDeque<Result<Option<String>, AxFailure>>>,
    }

    impl Default for RecordingAxWriter {
        fn default() -> Self {
            Self {
                writes: Mutex::new(Vec::new()),
                selections: Mutex::new(Vec::new()),
                reads: Mutex::new(Vec::new()),
                target_reads: Mutex::new(Vec::new()),
                failure: Mutex::new(None),
                select_failure: Mutex::new(None),
                selection: Mutex::new(None),
                focused_text: Mutex::new(Some(String::new())),
                leave_text_unchanged: Mutex::new(false),
                text_readings: Mutex::new(VecDeque::new()),
            }
        }
    }

    impl RecordingAxWriter {
        fn failing(failure: AxFailure) -> Self {
            let writer = Self::default();
            *writer.failure.lock().expect("failure") = Some(failure);
            writer
        }

        fn selecting(selection: Selection) -> Self {
            let writer = Self::default();
            *writer.selection.lock().expect("selection") = Some(selection);
            writer
        }

        fn without_focused_element() -> Self {
            let writer = Self::default();
            *writer.select_failure.lock().expect("select_failure") =
                Some(AxFailure::NoFocusedElement);
            writer
        }

        /// Make the next reads of the focused text answer from the script
        /// instead of the stored text: before/after a write, no sleeping.
        fn script_text_reads(&self, readings: Vec<Option<&str>>) {
            *self.text_readings.lock().expect("text_readings") = readings
                .into_iter()
                .map(|reading| Ok(reading.map(str::to_string)))
                .collect();
        }

        fn script_text_read_error_after(&self, before: &str, failure: AxFailure) {
            *self.text_readings.lock().expect("text_readings") =
                vec![Ok(Some(before.to_string())), Err(failure)].into();
        }

        /// The before-read fails while the after-read is readable: the mirror
        /// of `script_text_read_error_after` that keeps the `&&` -> `||` fix pinned.
        fn script_text_read_error_before(&self, failure: AxFailure, after: &str) {
            *self.text_readings.lock().expect("text_readings") =
                vec![Err(failure), Ok(Some(after.to_string()))].into();
        }

        fn writes(&self) -> Vec<(u32, String)> {
            self.writes.lock().expect("writes").clone()
        }

        fn selections(&self) -> Vec<(u32, i64, i64)> {
            self.selections.lock().expect("selections").clone()
        }

        fn reads(&self) -> Vec<u32> {
            self.reads.lock().expect("reads").clone()
        }

        fn target_reads(&self) -> Vec<u32> {
            self.target_reads.lock().expect("target_reads").clone()
        }
    }

    impl AxWriter for RecordingAxWriter {
        fn write_focused_text(&self, pid: u32, text: &str) -> Result<(), AxFailure> {
            if let Some(failure) = self.failure.lock().expect("failure").clone() {
                return Err(failure);
            }
            self.writes
                .lock()
                .expect("writes")
                .push((pid, text.to_string()));
            if !*self.leave_text_unchanged.lock().expect("leave_text_unchanged") {
                let mut text_slot = self.focused_text.lock().expect("focused_text");
                let current = text_slot.clone().unwrap_or_default();
                *text_slot = Some(format!("{current}{text}"));
            }
            Ok(())
        }

        fn read_focused_text(&self, _pid: u32) -> Result<Option<String>, AxFailure> {
            if let Some(reading) = self.text_readings.lock().expect("text_readings").pop_front() {
                return reading;
            }
            Ok(self.focused_text.lock().expect("focused_text").clone())
        }

        fn read_selection(&self, pid: u32) -> Result<Option<Selection>, AxFailure> {
            self.reads.lock().expect("reads").push(pid);
            Ok(self
                .selection
                .lock()
                .expect("selection")
                .clone()
                .filter(|selection| selection.length > 0 && !selection.text.is_empty()))
        }

        fn read_target_range(&self, pid: u32) -> Result<Option<Selection>, AxFailure> {
            self.target_reads.lock().expect("target_reads").push(pid);
            if let Some(failure) = self.select_failure.lock().expect("select_failure").clone() {
                return Err(failure);
            }
            Ok(self.selection.lock().expect("selection").clone())
        }

        fn select_range(&self, pid: u32, location: i64, length: i64) -> Result<(), AxFailure> {
            if let Some(failure) = self.select_failure.lock().expect("select_failure").clone() {
                return Err(failure);
            }
            self.selections
                .lock()
                .expect("selections")
                .push((pid, location, length));
            Ok(())
        }
    }

    /// macOS's own answer to "does a password field own the keyboard right
    /// now" — `IsSecureEventInputEnabled` at runtime, a switch in a test.
    #[derive(Default)]
    struct FakeSecureInput {
        enabled: Mutex<bool>,
    }

    impl FakeSecureInput {
        fn enabled() -> Self {
            let secure = Self::default();
            *secure.enabled.lock().expect("enabled") = true;
            secure
        }

        fn disabled() -> Self {
            Self::default()
        }
    }

    impl SecureInput for FakeSecureInput {
        fn is_enabled(&self) -> bool {
            *self.enabled.lock().expect("enabled")
        }
    }

    /// The pasteboard a test can hold in its hand: items are (type, bytes), the
    /// same shape the platform layer snapshots them in.
    #[derive(Default)]
    struct FakeClipboard {
        items: Mutex<Vec<Vec<(String, Vec<u8>)>>>,
        pastes: Mutex<Vec<u32>>,
        refuse_paste: Mutex<bool>,
    }

    impl FakeClipboard {
        fn with_text(text: &str) -> Self {
            let clip = Self::default();
            clip.put(text).expect("the pasteboard takes text");
            *clip.pastes.lock().expect("pastes") = Vec::new();
            clip
        }

        fn items(&self) -> Vec<Vec<(String, Vec<u8>)>> {
            self.items.lock().expect("items").clone()
        }

        fn pastes(&self) -> Vec<u32> {
            self.pastes.lock().expect("pastes").clone()
        }

        /// What the user's clipboard says right now.
        fn text(&self) -> String {
            self.items()
                .first()
                .and_then(|item| item.first())
                .map(|(_, bytes)| String::from_utf8_lossy(bytes).to_string())
                .unwrap_or_default()
        }
    }

    impl ClipboardPaste for FakeClipboard {
        fn snapshot(&self) -> ClipboardSnapshot {
            ClipboardSnapshot::from_items(self.items())
        }

        fn put(&self, text: &str) -> Result<(), String> {
            *self.items.lock().expect("items") = vec![vec![(
                ClipboardSnapshot::TEXT_TYPE.to_string(),
                text.as_bytes().to_vec(),
            )]];
            Ok(())
        }

        fn paste(&self, pid: u32) -> Result<(), String> {
            if *self.refuse_paste.lock().expect("refuse_paste") {
                return Err("synthesizing ⌘V was refused".to_string());
            }
            self.pastes.lock().expect("pastes").push(pid);
            Ok(())
        }

        fn restore(&self, previous: ClipboardSnapshot) -> Result<(), String> {
            *self.items.lock().expect("items") = previous.items().to_vec();
            Ok(())
        }
    }

    #[test]
    fn insert_targets_the_captured_pid_not_the_frontmost_app() {
        // The user clicked elsewhere while the answer streamed; this is the app
        // that is frontmost at insert time, and it must never be the target.
        const FRONTMOST_NOW: u32 = 999;
        const CAPTURED: u32 = 4321;

        let writer = RecordingAxWriter::default();
        let clip = FakeClipboard::with_text("earlier");
        let target = InsertTarget::from_capture(&capture("cap-1", Some(CAPTURED)))
            .expect("a window capture carries the pid it was taken from");

        let insertion = write_answer(&writer, &clip, &target, "the answer")
            .expect("an accessible app accepts the write");

        assert_eq!(insertion.target_pid, CAPTURED);
        assert_eq!(insertion.capture_id, "cap-1");
        assert_eq!(
            writer.writes(),
            vec![(CAPTURED, "the answer".to_string())],
            "the write must address the captured pid, never the frontmost app ({FRONTMOST_NOW})"
        );

        // A capture that never learned a pid has no address. Refusing is the
        // only honest answer: falling back to the frontmost app would type the
        // answer into whatever the user happened to click.
        assert_eq!(
            InsertTarget::from_capture(&capture("cap-2", None)),
            Err(InsertRefusal::NoCapturedTarget {
                capture_id: "cap-2".to_string()
            })
        );
        assert_eq!(writer.writes().len(), 1, "nothing was written for cap-2");
        assert!(clip.pastes().is_empty(), "nothing was pasted for cap-2");
    }

    #[test]
    fn insert_falls_back_to_clipboard_and_restores_it() {
        const CAPTURED: u32 = 4321;
        const EARLIER: &str = "something the user copied earlier";
        let target = InsertTarget::from_capture(&capture("cap-1", Some(CAPTURED)))
            .expect("a window capture carries the pid it was taken from");

        // The two ways Accessibility declines a write in an app that is not
        // hostile — a browser web area with nothing settable, and an Electron
        // composer that reports no focused element. Both must still land.
        for failure in [
            AxFailure::NotWritable(
                "AXSelectedText is not settable on the focused element".to_string(),
            ),
            AxFailure::NoFocusedElement,
        ] {
            let writer = RecordingAxWriter::failing(failure);
            writer.script_text_reads(vec![Some("before"), Some("before the answer")]);
            let clip = FakeClipboard::with_text(EARLIER);

            let insertion = write_answer(&writer, &clip, &target, "the answer")
                .expect("the clipboard carries the answer when Accessibility will not");

            assert_eq!(insertion.method, InsertMethod::Clipboard);
            assert_eq!(insertion.target_pid, CAPTURED);
            assert_eq!(insertion.capture_id, "cap-1");
            assert_eq!(
                clip.pastes(),
                vec![CAPTURED],
                "⌘V is addressed to the captured pid, never to the frontmost app"
            );
            assert_eq!(
                clip.text(),
                EARLIER,
                "the pasteboard belongs to the user and is given back as it was"
            );
        }

        // Accessibility working means the clipboard is never borrowed: no paste,
        // and the user's clipboard is untouched.
        let writer = RecordingAxWriter::default();
        let clip = FakeClipboard::with_text(EARLIER);
        let insertion = write_answer(&writer, &clip, &target, "the answer")
            .expect("an accessible app accepts the write");
        assert_eq!(insertion.method, InsertMethod::Accessibility);
        assert!(clip.pastes().is_empty());
        assert_eq!(clip.text(), EARLIER);

        // Accessibility itself refusing (not trusted, app gone) is not a thin
        // attribute: posting ⌘V needs the same trust, so the clipboard is not
        // borrowed for a paste that cannot work.
        let writer = RecordingAxWriter::failing(AxFailure::Unavailable(
            "accessibility permission is not granted".to_string(),
        ));
        let clip = FakeClipboard::with_text(EARLIER);
        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::AccessibilityUnavailable { pid, .. }) => assert_eq!(pid, CAPTURED),
            other => panic!("expected an Accessibility refusal, got {other:?}"),
        }
        assert!(clip.pastes().is_empty());
        assert_eq!(clip.text(), EARLIER);

        // When neither path writes, refuse with a reason — never type
        // character by character into a buffer we cannot read back.
        let writer = RecordingAxWriter::failing(AxFailure::NotWritable(
            "AXSelectedText is not settable on the focused element".to_string(),
        ));
        let clip = FakeClipboard::with_text(EARLIER);
        *clip.refuse_paste.lock().expect("refuse_paste") = true;
        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::ClipboardRefused { pid, detail, .. }) => {
                assert_eq!(pid, CAPTURED);
                assert!(
                    detail.contains("⌘V"),
                    "the refusal names the step that failed: {detail}"
                );
            }
            other => panic!("expected a clipboard refusal, got {other:?}"),
        }
        assert!(writer.writes().is_empty(), "nothing was typed into the app");
        assert_eq!(
            clip.text(),
            EARLIER,
            "a refused paste still gives the clipboard back"
        );
    }

    #[test]
    fn insert_refuses_when_target_text_did_not_change() {
        const CAPTURED: u32 = 4321;
        const EARLIER: &str = "something the user copied earlier";
        let target = InsertTarget::from_capture(&capture("cap-1", Some(CAPTURED)))
            .expect("a window capture carries the pid it was taken from");

        // 1. Accessibility reports success but the focused text reads back
        // unchanged: the write is refused and never recorded as an insertion.
        let writer = RecordingAxWriter::default();
        *writer.leave_text_unchanged.lock().expect("leave") = true;
        *writer.focused_text.lock().expect("text") = Some("NOPASTE-BEFORE".to_string());
        let clip = FakeClipboard::with_text(EARLIER);
        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::TextUnchanged {
                capture_id,
                pid,
                method,
            }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
                assert_eq!(method, InsertMethod::Accessibility);
            }
            other => panic!("expected an unchanged-text refusal, got {other:?}"),
        }
        assert_eq!(writer.writes(), vec![(CAPTURED, "the answer".to_string())]);
        assert!(
            clip.pastes().is_empty(),
            "Accessibility reported success, so the clipboard was not borrowed"
        );
        assert_eq!(clip.text(), EARLIER);

        // 2. The clipboard fallback pastes but the target text stays the same:
        // the refusal names the clipboard path and the clipboard is restored.
        let writer = RecordingAxWriter::failing(AxFailure::NotWritable(
            "AXSelectedText is not settable on the focused element".to_string(),
        ));
        writer.script_text_reads(vec![Some("NOPASTE-BEFORE"), Some("NOPASTE-BEFORE")]);
        let clip = FakeClipboard::with_text(EARLIER);
        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::TextUnchanged {
                capture_id,
                pid,
                method,
            }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
                assert_eq!(method, InsertMethod::Clipboard);
            }
            other => panic!("expected an unchanged-text clipboard refusal, got {other:?}"),
        }
        assert_eq!(clip.pastes(), vec![CAPTURED], "the paste was attempted");
        assert_eq!(
            clip.text(),
            EARLIER,
            "a refused insertion still gives the clipboard back"
        );

        // 3. A target whose text cannot be read before or after the write
        // refuses as TargetUnreadable and records no insertion in the store.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("open");
        let stored = store
            .insert(&crate::capture_store::NewCapture {
                scope: crate::capture_store::Scope::Window,
                ts_ms: 1_758_211_353_000,
                display_id: "1".to_string(),
                app: Some("Terminal".to_string()),
                window_title: Some("zsh".to_string()),
                w_px: 40,
                h_px: 30,
                scale: 2.0,
                image: b"untouched target".to_vec(),
                ext: "png".to_string(),
                auto: false,
                selection: None,
                target_pid: Some(CAPTURED),
            })
            .expect("insert")
            .record;
        assert_eq!(stored.insertion, None);
        let writer = RecordingAxWriter::default();
        *writer.leave_text_unchanged.lock().expect("leave") = true;
        *writer.focused_text.lock().expect("text") = None;
        let clip = FakeClipboard::with_text(EARLIER);
        let secure = FakeSecureInput::disabled();
        let focus = FakeFocus::holding(FocusState {
            app: CAPTURED,
            focus_owner: CAPTURED,
        });
        match insert_answer_with_record(
            &writer,
            &clip,
            &secure,
            &focus,
            Some(self::capture(&stored.capture_id, Some(CAPTURED))),
            "the answer",
            |insertion| {
                record_insertion_at(dir.path(), insertion).expect("recording succeeds");
            },
        ) {
            Err(InsertRefusal::TargetUnreadable {
                capture_id,
                pid,
                method,
            }) => {
                assert_eq!(capture_id, stored.capture_id);
                assert_eq!(pid, CAPTURED);
                assert_eq!(method, InsertMethod::Accessibility);
            }
            other => panic!("expected an unreadable-target refusal, got {other:?}"),
        }
        assert_eq!(
            store
                .lookup(&stored.capture_id)
                .expect("lookup")
                .expect("record")
                .insertion,
            None,
            "a refusal records no insertion"
        );

        // 4. Both refusals name their reason on the wire and speak a sentence
        // the panel can show beside the untouched target.
        let unchanged = InsertFailure::from(InsertRefusal::TextUnchanged {
            capture_id: "cap-1".to_string(),
            pid: CAPTURED,
            method: InsertMethod::Accessibility,
        });
        let unchanged_wire =
            serde_json::to_value(&unchanged).expect("a refusal must serialise for the panel");
        assert_eq!(unchanged_wire["reason"], "text_unchanged");
        assert_eq!(unchanged_wire["method"], "accessibility");
        assert!(
            unchanged.message.to_lowercase().contains("confirm"),
            "the panel says the write could not be confirmed: {}",
            unchanged.message
        );

        assert!(
            unchanged.message
                .contains("copy the answer and paste it yourself"),
            "the panel tells the user to copy the restored answer: {}",
            unchanged.message
        );

        let unreadable = InsertFailure::from(InsertRefusal::TargetUnreadable {
            capture_id: "cap-1".to_string(),
            pid: CAPTURED,
            method: InsertMethod::Clipboard,
        });
        let unreadable_wire =
            serde_json::to_value(&unreadable).expect("a refusal must serialise for the panel");
        assert_eq!(unreadable_wire["reason"], "target_unreadable");
        assert_eq!(unreadable_wire["method"], "clipboard");
        assert!(
            unreadable.message.to_lowercase().contains("confirm")
                && unreadable.message
                    .to_lowercase()
                    .contains("paste the answer only if it has not appeared"),
            "the panel explains how to recover from the unreadable target: {}",
            unreadable.message
        );
    }

    #[test]
    fn insert_refuses_when_the_before_read_fails() {
        const CAPTURED: u32 = 4321;
        let target = InsertTarget::from_capture(&capture("cap-1", Some(CAPTURED)))
            .expect("a window capture carries the pid it was taken from");
        let writer = RecordingAxWriter::default();
        writer.script_text_read_error_before(
            AxFailure::Unavailable("transient AX read failure".to_string()),
            "AFTER",
        );
        let clip = FakeClipboard::with_text("earlier");

        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::TargetUnreadable {
                capture_id,
                pid,
                method,
            }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
                assert_eq!(method, InsertMethod::Accessibility);
            }
            other => panic!(
                "an unreadable before-read must refuse even when the after-read is readable, got {other:?}"
            ),
        }
        assert_eq!(clip.text(), "earlier", "the clipboard is still restored");
    }

    #[test]
    fn insert_refuses_when_the_after_read_fails() {
        const CAPTURED: u32 = 4321;
        let target = InsertTarget::from_capture(&capture("cap-1", Some(CAPTURED)))
            .expect("a window capture carries the pid it was taken from");
        let writer = RecordingAxWriter::default();
        writer.script_text_read_error_after(
            "BEFORE",
            AxFailure::Unavailable("transient AX read failure".to_string()),
        );
        let clip = FakeClipboard::with_text("earlier");

        match write_answer(&writer, &clip, &target, "the answer") {
            Err(InsertRefusal::TargetUnreadable {
                capture_id,
                pid,
                method,
            }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
                assert_eq!(method, InsertMethod::Accessibility);
            }
            other => panic!("an unreadable after-read must refuse, got {other:?}"),
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_non_string_ax_value_is_not_cast_to_cfstring() {
        use core_foundation::base::{CFRetain, TCFType};
        use core_foundation::number::CFNumber;
        use core_foundation::string::CFString;

        // A checkbox/slider AXValue is a CFNumber; reading it must return None
        // instead of type-confusing it as a CFString.
        let number = CFNumber::from(42i32);
        let raw = number.as_CFTypeRef();
        unsafe { CFRetain(raw) };
        assert_eq!(super::platform::ax_value_string(raw), None);

        // A real string still comes back.
        let text = CFString::new("hello");
        let raw = text.as_CFTypeRef();
        unsafe { CFRetain(raw) };
        assert_eq!(
            super::platform::ax_value_string(raw).as_deref(),
            Some("hello")
        );
    }

    #[test]
    fn an_empty_answer_is_never_written() {
        let writer = RecordingAxWriter::default();
        let target =
            InsertTarget::from_capture(&capture("cap-1", Some(4321))).expect("a target");

        // Writing "" over the focused element's selection would delete the text
        // the user had selected — a refusal, not a destructive no-op.
        assert_eq!(
            write_answer(&writer, &FakeClipboard::with_text("earlier"), &target, "   \n"),
            Err(InsertRefusal::NoAnswer {
                capture_id: "cap-1".to_string()
            })
        );
        assert!(writer.writes().is_empty());
    }

    #[test]
    fn transform_replaces_the_selected_range_only() {
        use serde_json::json;

        const CAPTURED: u32 = 4321;
        const FRONTMOST_NOW: u32 = 999;
        const EARLIER: &str = "something the user copied earlier";

        let selected = Selection {
            text: "teh quikc brown fxo".to_string(),
            location: 42,
            length: 19,
        };
        let writer = RecordingAxWriter::selecting(selected.clone());
        let capture = capture("cap-1", Some(CAPTURED));

        // 1. The ask reads what is selected in the app the capture recorded —
        // not in the app that happens to be frontmost (@FRONTMOST_NOW).
        let read = read_selection_for_ask_with(&writer, &FakeSecureInput::disabled(), &capture)
            .expect("a selected range is the rewrite's context");
        assert_eq!(read, selected);
        assert_eq!(writer.reads(), vec![CAPTURED]);

        // The selection is the ask's context: it rides the `session.ask` params
        // beside the transcript, so the brain rewrites the text the user chose.
        let params = crate::ask::ask_params_with_selection("fix the typo", Some(&read.text));
        assert_eq!(params["selection"], json!(selected.text));
        assert_eq!(params["transcript"], json!("fix the typo"));

        // 2. ⌘⏎ writes the answer over exactly that range: the range read at ask
        // time is put back first, so the write lands on the text the user
        // selected even though the caret may have drifted since.
        let target = InsertTarget::from_capture(&capture).expect("a window capture has a pid");
        let insertion = rewrite_selection(&writer, &target, "the quick brown fox", &read)
            .expect("the recorded range takes the write");
        assert_eq!(
            writer.selections(),
            vec![(CAPTURED, 42, 19)],
            "the answer replaces the range the ask read, and only that range"
        );
        assert_eq!(
            writer.writes(),
            vec![(CAPTURED, "the quick brown fox".to_string())],
            "the rewrite addresses the captured pid ({FRONTMOST_NOW} is frontmost now)"
        );
        assert_eq!(insertion.method, InsertMethod::Accessibility);
        assert_eq!(insertion.capture_id, "cap-1");

        // The pending selection is the capture's own: an answer to another
        // capture never rewrites it, and taking it consumes it so the next ⌘⏎
        // in the same capture is a fresh answer rather than a second rewrite.
        let mut pending = Some(PendingTransform {
            capture_id: "cap-1".to_string(),
            selection: selected.clone(),
        });
        assert_eq!(take_pending_from(&mut pending, "cap-2"), None);
        assert!(pending.is_some(), "the other capture's selection is untouched");
        assert_eq!(
            take_pending_from(&mut pending, "cap-1"),
            Some(selected.clone())
        );
        assert_eq!(take_pending_from(&mut pending, "cap-1"), None);

        // 3. Two things are not a rewrite. A caret (no selected text) and an app
        // that exposes no selection leave nothing to replace, so ⌘⏎ inserts.
        let writer = RecordingAxWriter::selecting(Selection {
            text: String::new(),
            location: 7,
            length: 0,
        });
        assert_eq!(
            read_selection_for_ask_with(&writer, &FakeSecureInput::disabled(), &capture),
            None
        );
        let writer = RecordingAxWriter::default();
        assert_eq!(
            read_selection_for_ask_with(&writer, &FakeSecureInput::disabled(), &capture),
            None
        );

        // 4. When the recorded range can no longer be put back — the field lost
        // focus, the document closed — the rewrite refuses and writes nothing.
        // A paste would land at the drifted caret and insert beside the text
        // instead of replacing it, which is the corruption R3 is careful about.
        let writer = RecordingAxWriter::without_focused_element();
        let clip = FakeClipboard::with_text(EARLIER);
        match rewrite_selection(&writer, &target, "the answer", &selected) {
            Err(InsertRefusal::TransformTargetLost { pid, capture_id, .. }) => {
                assert_eq!(pid, CAPTURED);
                assert_eq!(capture_id, "cap-1");
            }
            other => panic!("expected a lost-selection refusal, got {other:?}"),
        }
        assert!(writer.writes().is_empty(), "nothing was written into the app");
        assert!(
            clip.pastes().is_empty(),
            "the clipboard is never borrowed for a rewrite"
        );
        assert_eq!(clip.text(), EARLIER);
    }

    #[test]
    fn insertion_refuses_secure_input() {
        const CAPTURED: u32 = 4321;
        const EARLIER: &str = "something the user copied earlier";

        let capture = capture("cap-1", Some(CAPTURED));
        // A password field has focus and holds text — the one buffer the panel
        // must neither write into nor read out of.
        let writer = RecordingAxWriter::selecting(Selection {
            text: "correct horse battery staple".to_string(),
            location: 0,
            length: 28,
        });
        let clip = FakeClipboard::with_text(EARLIER);
        let secure = FakeSecureInput::enabled();

        let focus = FakeFocus::holding(FocusState {
            app: CAPTURED,
            focus_owner: CAPTURED,
        });
        match insert_text_with(
            &writer,
            &clip,
            &secure,
            &focus,
            Some(capture.clone()),
            "the answer",
        ) {
            Err(InsertRefusal::SecureInput { capture_id, pid }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
            }
            other => panic!("expected a secure-input refusal, got {other:?}"),
        }
        assert!(
            writer.writes().is_empty(),
            "nothing is written while a password field owns the keyboard"
        );
        assert!(
            clip.pastes().is_empty(),
            "the clipboard is not borrowed for a paste that would land in a password field"
        );
        assert_eq!(clip.text(), EARLIER);

        // The refusal is a sentence the panel can show, and it names the reason
        // the user can act on: the field, not an anonymous failure.
        let message = InsertRefusal::SecureInput {
            capture_id: "cap-1".to_string(),
            pid: CAPTURED,
        }
        .message();
        assert!(
            message.to_lowercase().contains("password"),
            "the panel is told a password field is focused: {message}"
        );

        // A selection in a password field is not read either: nothing about it
        // rides the ask as context.
        assert_eq!(read_selection_for_ask_with(&writer, &secure, &capture), None);
        assert!(
            writer.reads().is_empty(),
            "a credential field is never read, even with text selected in it"
        );

        // The guard is secure input, not the app: with it off the same capture
        // writes and reads exactly as R2–R4 describe.
        let writer = RecordingAxWriter::default();
        insert_text_with(
            &writer,
            &FakeClipboard::with_text(EARLIER),
            &FakeSecureInput::disabled(),
            &FakeFocus::holding(FocusState {
                app: CAPTURED,
                focus_owner: CAPTURED,
            }),
            Some(capture.clone()),
            "the answer",
        )
        .expect("an app with no password field focused takes the write");
        assert_eq!(writer.writes(), vec![(CAPTURED, "the answer".to_string())]);
        assert!(
            read_selection_for_ask_with(&writer, &FakeSecureInput::disabled(), &capture).is_none(),
            "the plain writer records no selection, and the read is attempted"
        );
        assert_eq!(writer.reads(), vec![CAPTURED], "the read happened here");
    }

    #[test]
    fn undo_restores_the_replaced_text() {
        const CAPTURED: u32 = 4321;
        const EARLIER: &str = "something the user copied earlier";

        let cap = self::capture("cap-1", Some(CAPTURED));
        let secure_off = FakeSecureInput::disabled();
        let caret = Selection {
            text: String::new(),
            location: 30,
            length: 0,
        };

        // 1. ⌘⏎ into a caret replaced nothing, so ⌘Z removes exactly the answer —
        // over the span the write recorded, not at whatever the caret is now.
        let writer = RecordingAxWriter::selecting(caret.clone());
        let mut pending: Option<PendingTransform> = None;
        let mut undo: Option<UndoPoint> = None;
        let insertion = insert_text_recording(
            &writer,
            &FakeClipboard::with_text(EARLIER),
            &secure_off,
            &FakeFocus::holding(FocusState {
                app: CAPTURED,
                focus_owner: CAPTURED,
            }),
            Some(cap.clone()),
            "the answer",
            &mut pending,
            &mut undo,
        )
        .expect("an accessible app takes the write");
        assert_eq!(insertion.method, InsertMethod::Accessibility);
        assert_eq!(writer.writes(), vec![(CAPTURED, "the answer".to_string())]);
        assert_eq!(
            writer.target_reads(),
            vec![CAPTURED, CAPTURED, CAPTURED],
            "the span a write lands on and the target snapshot before and after all read the captured pid"
        );

        // The undo is its own write: the panel selects the recorded span again
        // and puts the old text back. It asks the app nothing about what has
        // focus now, which is what makes it the panel's undo and not a second
        // guess at where the text should go.
        let undo_writer = RecordingAxWriter::default();
        let undone = undo_with(&undo_writer, &secure_off, Some(cap.clone()), &mut undo)
            .expect("the recorded span takes the text back");
        assert_eq!(undone.target_pid, CAPTURED);
        assert_eq!(undone.capture_id, "cap-1");
        assert_eq!(
            undo_writer.selections(),
            vec![(CAPTURED, 30, 10)],
            "the answer's own span is selected first, so a drifted caret cannot move the undo"
        );
        assert_eq!(
            undo_writer.writes(),
            vec![(CAPTURED, String::new())],
            "an insertion replaced no text, so putting it back deletes exactly the answer"
        );
        assert!(
            undo_writer.target_reads().is_empty(),
            "undo writes from its record; it never resolves the target again"
        );
        assert!(undo.is_none(), "the undo is one step, not a stack");
        assert_eq!(
            undo_with(&undo_writer, &secure_off, Some(cap.clone()), &mut undo),
            Err(InsertRefusal::NothingToUndo {
                capture_id: "cap-1".to_string()
            })
        );

        // 2. A rewrite puts back the text it replaced, over the span the answer
        // occupies — the answer's length, not the length of what it replaced.
        let selected = Selection {
            text: "teh quikc brown fxo".to_string(),
            location: 42,
            length: 19,
        };
        let answer = "the quick brown fox jumps";
        let writer = RecordingAxWriter::selecting(selected.clone());
        let mut pending = Some(PendingTransform {
            capture_id: "cap-1".to_string(),
            selection: selected.clone(),
        });
        let mut undo = None;
        insert_text_recording(
            &writer,
            &FakeClipboard::with_text(EARLIER),
            &secure_off,
            &FakeFocus::holding(FocusState {
                app: CAPTURED,
                focus_owner: CAPTURED,
            }),
            Some(cap.clone()),
            answer,
            &mut pending,
            &mut undo,
        )
        .expect("the recorded range takes the write");
        assert_eq!(
            writer.selections(),
            vec![(CAPTURED, 42, 19)],
            "the rewrite replaces the range the ask read"
        );
        assert_eq!(writer.writes(), vec![(CAPTURED, answer.to_string())]);

        let undo_writer = RecordingAxWriter::default();
        undo_with(&undo_writer, &secure_off, Some(cap.clone()), &mut undo)
            .expect("the span the rewrite landed on takes the text back");
        assert_eq!(
            undo_writer.selections(),
            vec![(CAPTURED, 42, answer.chars().count() as i64)],
            "the span is the answer's own length, so the replaced text is not cut short"
        );
        assert_eq!(
            undo_writer.writes(),
            vec![(CAPTURED, selected.text.clone())],
            "the text the rewrite replaced is exactly what comes back"
        );
        assert!(undo.is_none());

        // 3. The panel shows one capture, and ⌘Z belongs to it: an insertion
        // made in another app is never put back from this one.
        let writer = RecordingAxWriter::selecting(caret.clone());
        let mut pending = None;
        let mut undo = None;
        insert_text_recording(
            &writer,
            &FakeClipboard::with_text(EARLIER),
            &secure_off,
            &FakeFocus::holding(FocusState {
                app: CAPTURED,
                focus_owner: CAPTURED,
            }),
            Some(cap.clone()),
            "the answer",
            &mut pending,
            &mut undo,
        )
        .expect("an accessible app takes the write");
        let other = RecordingAxWriter::default();
        let other_capture = self::capture("cap-2", Some(7));
        assert_eq!(
            undo_with(&other, &secure_off, Some(other_capture), &mut undo),
            Err(InsertRefusal::NothingToUndo {
                capture_id: "cap-2".to_string()
            })
        );
        assert!(other.writes().is_empty());
        assert!(other.selections().is_empty());
        assert!(
            undo.is_some(),
            "another capture's ⌘Z does not consume this capture's undo"
        );

        // 4. A password field keeps the keyboard while ⌘Z is pressed: nothing
        // goes back into it, and the undo survives for when the field is gone.
        match undo_with(
            &other,
            &FakeSecureInput::enabled(),
            Some(cap.clone()),
            &mut undo,
        ) {
            Err(InsertRefusal::SecureInput { capture_id, pid }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
            }
            other => panic!("expected a secure-input refusal, got {other:?}"),
        }
        assert!(
            other.writes().is_empty() && other.selections().is_empty(),
            "a password field is neither written into nor addressed while it has the keyboard"
        );
        assert!(undo.is_some());

        // 5. A span that can no longer be addressed refuses instead of writing
        // the old text beside the answer, which would duplicate it.
        let gone = RecordingAxWriter::without_focused_element();
        match undo_with(&gone, &secure_off, Some(cap.clone()), &mut undo) {
            Err(InsertRefusal::UndoTargetLost { capture_id, pid, .. }) => {
                assert_eq!(capture_id, "cap-1");
                assert_eq!(pid, CAPTURED);
            }
            other => panic!("expected an undo-target refusal, got {other:?}"),
        }
        assert!(gone.writes().is_empty(), "nothing is written at a drifted caret");
        assert!(
            undo.is_some(),
            "a refusal leaves the undo in place for a second ⌘Z"
        );

        // 6. The refusal is a sentence the panel can show, and it names the app
        // the user can act on.
        let message = InsertRefusal::UndoTargetLost {
            capture_id: "cap-1".to_string(),
            pid: CAPTURED,
            detail: AxFailure::NotWritable("nothing settable".to_string()).detail(),
        }
        .message();
        assert!(
            message.contains("put back") && message.contains(&CAPTURED.to_string()),
            "the panel is told which app could not be put back: {message}"
        );
        assert!(!InsertRefusal::NothingToUndo {
            capture_id: "cap-1".to_string(),
        }
        .message()
        .is_empty());
    }

    #[test]
    fn a_refusal_reaches_the_panel_with_its_sentence() {
        let failure = InsertFailure::from(InsertRefusal::SecureInput {
            capture_id: "cap-1".to_string(),
            pid: 4242,
        });
        let wire = serde_json::to_value(&failure).expect("a refusal must serialise for the panel");
        assert_eq!(wire["reason"], "secure_input");
        assert_eq!(
            wire["message"], failure.message,
            "the panel receives the shell's own sentence, not a reason code alone"
        );
        assert!(
            failure.message.to_lowercase().contains("password"),
            "the sentence names the field the user can act on: {}",
            failure.message
        );
    }

    #[test]
    fn without_accessibility_the_primary_action_is_copy() {
        // 1. With Accessibility granted the panel's one action is the write
        // R2–R6 built: ⌘⏎ inserts, and there is no missing permission to name.
        let granted = write_affordance(true);
        assert_eq!(granted.primary, PanelAction::Insert);
        assert_eq!(granted.label, "Insert");
        assert_eq!(granted.missing_permission, None);
        assert_eq!(granted.settings_pane, None);
        assert!(
            !granted.trust.contains("not granted"),
            "a granted machine has nothing to warn about: {}",
            granted.trust
        );

        // 2. Without it a write into another app cannot land — the silent
        // failure R7 removes. The primary action is Copy instead.
        let withheld = write_affordance(false);
        assert_eq!(withheld.primary, PanelAction::Copy);
        assert_eq!(withheld.label, "Copy");
        assert_ne!(
            withheld.primary, granted.primary,
            "the permission decides which action the panel offers"
        );

        // 3. The trust chip names the permission that is missing, in words —
        // not an icon, and not a different permission.
        assert!(
            withheld.trust.contains("Accessibility"),
            "the chip names the missing permission: {}",
            withheld.trust
        );

        // 4. The settings link behind it resolves the Privacy pane through the
        // map `permissions.rs` already owns, so the panel never hardcodes one.
        assert_eq!(withheld.missing_permission, Some("accessibility"));
        assert_eq!(
            withheld.settings_pane,
            crate::permissions::pane_for("accessibility")
        );
        assert_eq!(withheld.settings_pane, Some("Privacy_Accessibility"));
    }

    /// R8: an insertion leaves a record on the capture it was written for —
    /// which capture, which app it landed in, and which path carried it — so
    /// the timeline can say where the text went. The record has to reach the
    /// sidecar too, or a rebuild from the files would forget it.
    #[test]
    fn insertion_records_capture_target_and_method() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("open");
        let capture = crate::capture_store::NewCapture {
            scope: crate::capture_store::Scope::Window,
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
        };
        let stored = store.insert(&capture).expect("insert").record;
        assert_eq!(
            stored.insertion, None,
            "a capture nothing was written into carries no insertion record"
        );

        // 1. The Accessibility write is recorded against its capture.
        record_insertion_at(
            dir.path(),
            &Insertion {
                capture_id: stored.capture_id.clone(),
                target_pid: 4321,
                method: InsertMethod::Accessibility,
            },
        )
        .expect("recorded");
        let recorded = store
            .lookup(&stored.capture_id)
            .expect("lookup")
            .expect("record");
        assert_eq!(
            recorded.insertion,
            Some(crate::capture_store::InsertionRecord {
                target_app: Some("Terminal".to_string()),
                method: "accessibility".to_string(),
            }),
            "the record names the capture's app and the path that carried the text"
        );

        // 2. The sidecar is the source of truth, so a rebuild keeps it.
        let rebuilt = crate::capture_store::CaptureStore::rebuild_index(dir.path()).expect("rebuild");
        assert_eq!(
            rebuilt
                .lookup(&stored.capture_id)
                .expect("lookup")
                .expect("record")
                .insertion,
            recorded.insertion
        );

        // 3. The timeline row the UI reads names it as well, or the record is
        // provenance nobody can show.
        let row = crate::timeline::row_from_record(&recorded, dir.path());
        assert_eq!(row.inserted, recorded.insertion);

        // 4. The clipboard fallback is recorded as itself, not as a write it
        // never made.
        let pasted = store
            .insert(&crate::capture_store::NewCapture {
                image: b"a second capture, pasted into".to_vec(),
                app: Some("Safari".to_string()),
                target_pid: Some(5566),
                ..capture
            })
            .expect("insert")
            .record;
        record_insertion_at(
            dir.path(),
            &Insertion {
                capture_id: pasted.capture_id.clone(),
                target_pid: 5566,
                method: InsertMethod::Clipboard,
            },
        )
        .expect("recorded");
        assert_eq!(
            store
                .lookup(&pasted.capture_id)
                .expect("lookup")
                .expect("record")
                .insertion,
            Some(crate::capture_store::InsertionRecord {
                target_app: Some("Safari".to_string()),
                method: "clipboard".to_string(),
            })
        );
    }

    /// The user's focus as the shell reads it around an insertion (R9): the
    /// frontmost application, and the process the focused element belongs to.
    /// A test world it can move, and watch being put back.
    #[derive(Debug, Default)]
    struct FakeFocus {
        /// What the world looked like when the insertion started.
        before: Mutex<Option<FocusState>>,
        /// What it looks like now. Differs from `before` only when the test is
        /// simulating a write path that raised the panel.
        now: Mutex<Option<FocusState>>,
        /// How many times the focus was read: once before the write, once after.
        reads: Mutex<usize>,
        restores: Mutex<Vec<FocusState>>,
        refuse_restore: Mutex<bool>,
    }

    impl FakeFocus {
        /// Nothing moves: the state the insertion starts in is the state it
        /// ends in.
        fn holding(state: FocusState) -> Self {
            let focus = Self::default();
            *focus.before.lock().expect("before") = Some(state);
            *focus.now.lock().expect("now") = Some(state);
            focus
        }

        /// The world the insertion starts in, and the world a write path that
        /// raised the panel would leave behind.
        fn moving(from: FocusState, to: FocusState) -> Self {
            let focus = Self::holding(from);
            *focus.now.lock().expect("now") = Some(to);
            focus
        }

        fn state(&self) -> Option<FocusState> {
            *self.now.lock().expect("now")
        }

        fn reads(&self) -> usize {
            *self.reads.lock().expect("reads")
        }

        fn restores(&self) -> Vec<FocusState> {
            self.restores.lock().expect("restores").clone()
        }
    }

    impl FocusAnchor for FakeFocus {
        fn focus_state(&self) -> Option<FocusState> {
            let mut reads = self.reads.lock().expect("reads");
            *reads += 1;
            // The first read is the snapshot the insertion starts from; every
            // read after it is the world the write left, which a write path
            // that raised the panel has already moved.
            if *reads == 1 {
                *self.before.lock().expect("before")
            } else {
                *self.now.lock().expect("now")
            }
        }

        fn restore_focus(&self, state: &FocusState) -> Result<(), String> {
            if *self.refuse_restore.lock().expect("refuse_restore") {
                return Err("accessibility permission is not granted".to_string());
            }
            self.restores.lock().expect("restores").push(*state);
            *self.now.lock().expect("now") = Some(*state);
            Ok(())
        }
    }

    /// R9: while the panel is moving text it moves nothing else. The window the
    /// user was in, and the element that had their focus, are where they were
    /// after ⌘⏎ — the panel's own window is non-activating and the write path
    /// never makes it the frontmost application. A write path that did raise it
    /// is repaired: the focus goes back, and a repair that cannot run is a log,
    /// not a refusal for text that already landed.
    #[test]
    fn insertion_does_not_activate_the_panel() {
        const CAPTURED: u32 = 4321;
        const PANEL: u32 = 777;

        // The user is in the captured app: it is frontmost, and the element
        // that has their focus belongs to it.
        let user = FocusState {
            app: CAPTURED,
            focus_owner: CAPTURED,
        };
        // What a panel that activated itself would leave behind.
        let stolen = FocusState {
            app: PANEL,
            focus_owner: PANEL,
        };

        // 1. The plain path moves no focus: the guard reads it, finds it
        // unchanged, and asks nothing of the window server.
        let writer = RecordingAxWriter::default();
        let clip = FakeClipboard::with_text("earlier");
        let secure = FakeSecureInput::disabled();
        let capture = self::capture("cap-1", Some(CAPTURED));
        let focus = FakeFocus::holding(user);

        insert_text_with(
            &writer,
            &clip,
            &secure,
            &focus,
            Some(capture.clone()),
            "the answer",
        )
        .expect("an accessible app takes the write");
        assert_eq!(
            focus.reads(),
            2,
            "the focus is read once before the write and once after it"
        );
        assert_eq!(
            focus.state(),
            Some(user),
            "the frontmost application and the focused element are untouched"
        );
        assert!(
            focus.restores().is_empty(),
            "nothing moved, so nothing is put back"
        );
        assert_eq!(writer.writes(), vec![(CAPTURED, "the answer".to_string())]);

        // 2. A write path that raised the panel does not get to keep the user's
        // focus: the text still lands in the captured app, and it is given back.
        let writer = RecordingAxWriter::default();
        let focus = FakeFocus::moving(user, stolen);
        let insertion = insert_text_with(
            &writer,
            &clip,
            &secure,
            &focus,
            Some(capture.clone()),
            "the answer",
        )
        .expect("the answer lands in the captured app");
        assert_eq!(
            insertion.target_pid, CAPTURED,
            "the text went to the capture, never to the panel"
        );
        assert_eq!(writer.writes(), vec![(CAPTURED, "the answer".to_string())]);
        assert_eq!(
            focus.restores(),
            vec![user],
            "the focus the write displaced is put back where it was"
        );
        assert_eq!(
            focus.state(),
            Some(user),
            "the panel is not left frontmost with the user's focus"
        );
        assert_ne!(
            focus.state().map(|state| state.app),
            Some(PANEL),
            "the panel's own pid never ends up frontmost"
        );

        // 3. A repair that cannot run is reported, never turned into a refusal:
        // the text is in the user's editor either way.
        let focus = FakeFocus::moving(user, stolen);
        *focus.refuse_restore.lock().expect("refuse_restore") = true;
        let writer = RecordingAxWriter::default();
        let insertion = insert_text_with(
            &writer,
            &clip,
            &secure,
            &focus,
            Some(self::capture("cap-1", Some(CAPTURED))),
            "the answer",
        )
        .expect("a write that landed is not a refusal because focus could not be repaired");
        assert_eq!(insertion.target_pid, CAPTURED);
        assert!(
            focus.restores().is_empty(),
            "a repair that refused is not recorded as one"
        );
    }
}
