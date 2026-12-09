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
//! for the apps where that API is thin. The secure-input refusal R5, undo R6,
//! the degrade without permission R7 and the recorded insertion R8 follow. A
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

/// Where an insertion went, reported to the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Insertion {
    pub capture_id: String,
    pub target_pid: u32,
    pub method: InsertMethod,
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
        }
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

/// The one platform call an insertion needs. Kept behind a trait so the
/// addressing rule is testable without a second application on screen.
pub trait AxWriter {
    /// Write `text` into the focused text element of `pid`, at the caret or over
    /// the selection. Addresses `pid` only — never "the frontmost app".
    fn write_focused_text(&self, pid: u32, text: &str) -> Result<(), AxFailure>;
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

/// Write `answer` into `target`: Accessibility first, the clipboard when the
/// app will not take a programmatic write, and a refusal when neither lands.
/// The target is passed in, never looked up.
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
    let refuse = |detail: String| InsertRefusal::AccessibilityUnavailable {
        capture_id: target.capture_id.clone(),
        pid: target.pid,
        detail,
    };
    match writer.write_focused_text(target.pid, answer) {
        Ok(()) => Ok(Insertion {
            capture_id: target.capture_id.clone(),
            target_pid: target.pid,
            method: InsertMethod::Accessibility,
        }),
        // The element exists and simply will not take the write, or there is no
        // focused element to address at all — a browser's web area, an Electron
        // composer. That is what a paste is for.
        Err(AxFailure::NotWritable(_)) | Err(AxFailure::NoFocusedElement) => {
            write_via_clipboard(clipboard, target, answer)
        }
        // Accessibility itself refused: not trusted, or the app vanished.
        // Posting ⌘V needs the same trust, so borrowing the clipboard would buy
        // a paste that cannot happen — refuse with the permission it needs.
        Err(AxFailure::Unavailable(detail)) => Err(refuse(detail)),
    }
}

/// The fallback: remember the pasteboard, put the answer there, paste it into
/// the captured pid, then give the pasteboard back. The restore happens whether
/// or not the paste worked — the clipboard is the user's either way.
fn write_via_clipboard(
    clipboard: &dyn ClipboardPaste,
    target: &InsertTarget,
    answer: &str,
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
    if let Err(detail) = clipboard.restore(previous) {
        eprintln!("ruoxi: could not restore the clipboard after an insertion: {detail}");
    }

    match pasted {
        Ok(()) => Ok(Insertion {
            capture_id: target.capture_id.clone(),
            target_pid: target.pid,
            method: InsertMethod::Clipboard,
        }),
        Err(detail) => Err(refuse(detail)),
    }
}

/// ⌘⏎ on the finished answer. The capture the panel is showing supplies the
/// address; the panel's own answer text is what lands there.
#[tauri::command]
pub fn insert_answer(text: String) -> Result<Insertion, InsertRefusal> {
    let capture = crate::ask::current_capture().ok_or(InsertRefusal::NoCapture)?;
    let target = InsertTarget::from_capture(&capture)?;
    write_answer(&platform::Writer, &platform::Clipboard, &target, &text)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{AxFailure, AxWriter, ClipboardPaste, ClipboardSnapshot};
    use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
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
    const AX_FOCUSED_UI_ELEMENT: &str = "AXFocusedUIElement";

    /// An owned `AXUIElementRef`; released exactly once.
    struct AxElement(AxUiElementRef);

    impl Drop for AxElement {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0 as CFTypeRef) };
            }
        }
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

    /// The real writer. `pid` is the captured app and the only address used.
    pub struct Writer;

    impl AxWriter for Writer {
        fn write_focused_text(&self, pid: u32, text: &str) -> Result<(), AxFailure> {
            if pid == 0 || pid > i32::MAX as u32 {
                return Err(AxFailure::Unavailable(format!("{pid} is not a pid")));
            }
            let app = AxElement(unsafe { AXUIElementCreateApplication(pid as libc::pid_t) });
            if app.0.is_null() {
                return Err(AxFailure::Unavailable(format!(
                    "no accessibility handle for pid {pid}"
                )));
            }

            let focused = copy_element(&app, AX_FOCUSED_UI_ELEMENT)?;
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
    use super::{AxFailure, AxWriter, ClipboardPaste, ClipboardSnapshot};

    pub struct Writer;

    impl AxWriter for Writer {
        fn write_focused_text(&self, _pid: u32, _text: &str) -> Result<(), AxFailure> {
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
        }
    }

    /// A stand-in for the platform: records every write it is asked for, and
    /// fails the way a real app does when it is asked to take text it will not.
    #[derive(Default)]
    struct RecordingAxWriter {
        writes: Mutex<Vec<(u32, String)>>,
        failure: Mutex<Option<AxFailure>>,
    }

    impl RecordingAxWriter {
        fn failing(failure: AxFailure) -> Self {
            let writer = Self::default();
            *writer.failure.lock().expect("failure") = Some(failure);
            writer
        }

        fn writes(&self) -> Vec<(u32, String)> {
            self.writes.lock().expect("writes").clone()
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
            Ok(())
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
}
