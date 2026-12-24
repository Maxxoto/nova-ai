# RFC-0023 — Consume the PTT chord, keep the panel non-activating, and verify every insertion

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle)
- **Relates to:** [RFC-0004](RFC-0004-voice-input-stt.md) (amends §4.4 PTT lifecycle) · [RFC-0002](RFC-0002-platform-shell.md) (amends §4.4 panel window policy and §3's native write adapter) · [RFC-0009](RFC-0009-privacy-offline.md) (local-only data)
- **Covers (PRD):** [`docs/prd/write-the-answer-safely.md`](../prd/write-the-answer-safely.md)
- **Measured on:** macOS 26.0.1 on Apple M4 (automation Mac), debug shell build from `origin/stage` `363fea4b`, 2026-12-24
- **Milestone:** post-M2 — an improvement to a shipped feature

---

## 1. Summary

Three shipped promises of in-place writing fail in the running app. The PTT listener is a
listen-only event tap that keeps the chord (`shell/src-tauri/src/ptt.rs:98`, `:118`), so the
default `Option+Shift+V` chord also types `◊` into the focused target and replaces a selected
range before the ask reads it (QA issue #239). The panel sets the NSPanel-only
`NS_STYLE_NONACTIVATING` bit on Tauri's plain `NSWindow` (`shell/src-tauri/src/panel.rs:256`,
`:296`), so clicking Insert activates Ruoxi, takes keyboard focus, turns secure event input off
and bypasses the R5 refusal (QA issue #238). Finally `write_answer` and `write_via_clipboard`
return success as soon as the Accessibility call or the synthesized ⌘V returns (`insert.rs:424-430`,
`:466-472`) without checking the target text changed, so a no-op write is recorded as an
insertion (QA issue #240).

**The decision:** run the PTT tap as an active tap that drops the chord's key events while
preserving the existing start/stop transition; make the result panel a real non-activating
`NSPanel` subclass that cannot become key and accepts clicks without activating; and treat an
insertion as successful only after the focused target text is read before and after the write
and differs — an unchanged or unreadable target becomes a refusal and records nothing.

## 2. Motivation

- A person holding the configured push-to-talk chord while writing in another app gets the
  chord's character typed into their document. With a selection active, the selection is
  replaced before the selection rewrite can read it, so the feature destroys the text it was
  asked to rewrite (QA #239).
- A person clicking Insert or dragging the panel loses their caret in the app they were
  writing in. On a password field the click clears macOS secure event input first, so the
  command sees secure input off and writes into a credential field while recording a normal
  insertion (QA #238). This breaks README's "never takes keyboard focus" and RFC-0002 §4.4.
- A person whose target app ignores Accessibility or a paste sees the panel switch to Undo and
  a database row claim the answer was inserted, while the field is unchanged (QA #240). They
  believe the answer landed, lose the chance to retry or copy it, and the timeline reports a
  write that never happened.

## 3. Scope

### In

1. The PTT listener consumes the configured chord's key-down, key-up and auto-repeat events
   before they reach the focused app, while still emitting the same press/release transitions.
2. The result panel is hosted by a true non-activating `NSPanel` subclass whose window never
   becomes key or main and whose content view accepts the first click without activating
   Ruoxi; clicking or dragging the panel leaves the captured app frontmost and focused and
   leaves secure input on.
3. Both write paths (Accessibility and clipboard fallback) take a pre-write snapshot of the
   target's focused text, read it again after the write, and return a refusal unless the text
   changed; refusals add `TextUnchanged` and `TargetUnreadable`, record no insertion, and keep
   the clipboard restored.
4. A northstar script counting the four shipped guarantees and the existing tests extended with
   one deterministic test per guarantee.

### Out

- **Changing the default PTT chord or exposing a chord picker:** the chord leak is the defect;
  any configured chord has the same leak today, and Settings already owns the chord choice.
- **Changing selection-rewrite matching, undo span logic, or which attributes are written:** the
  rewrite algorithm is not the bug here; it reads and writes the same ranges as before.
- **Making insertion available while secure event input is on:** the refusal is the intended
  contract; this RFC only makes the real click path reach it.
- **A new Settings toggle or "confirm writes" preference:** confirmation is correctness, not a
  preference; a switch to disable it would reintroduce the false-success bug.
- **Windows/Linux non-activating panel behaviour beyond compilation:** the shell ships macOS
  today; the Windows path keeps its existing window policy.
- **Distinguishing attempted and landed writes in the timeline database:** only verified
  insertions get a row; attempts remain logs. A new event kind is a separate product decision.
- **Cloud or private AppKit APIs:** the fix uses public `NSPanel`, Accessibility and
  CoreGraphics surfaces already linked by the crate.

## 4. Detailed Design

### 4.1 What the system does today

- `ptt::spawn_listener` creates a `CGEventTap` with `CGEventTapOptions::ListenOnly`
  (`shell/src-tauri/src/ptt.rs:98`) and every callback path returns `CallbackResult::Keep`
  (`:118`, `:124`). `transition` (`:45-59`) decides press/release state but the event is still
  delivered to the focused app. QA #239 saw `Option+Shift+V` type `◊` at the caret and replace
  `REWRITE-SELECTION-MARKER` before the ask read the selection; temporarily moving the chord to
  `F8` proved the rewrite worked only because the chord was not typed.
- `apply_macos_panel_style` adds `NS_STYLE_NONACTIVATING` (`shell/src-tauri/src/panel.rs:256`)
  to the style mask of Tauri's plain `NSWindow` (`:296`). That bit is only honoured for AppKit
  panels (`NSPanel`); a plain `NSWindow` accepts a click by activating its application, and
  `show_panel_style` only re-applies the mask for windows that ignore mouse events (the
  annotation layer, `:508-512`). QA #238 measured `AXFrontmost=1` for Ruoxi QA after clicking
  Insert, the focused element moving to `AXWebArea`, and `IsSecureEventInputEnabled()` changing
  from `1` to `0`, after which the insertion ran instead of returning `SecureInput`.
- The focus guard records focus when `insert_answer` starts (`insert.rs:744-755`) and repairs
  after the write (`:813-840`). Because the click already activated the panel before the
  command began, `before` is the panel's own focus and the guard sees no change. The existing
  `insertion_does_not_activate_the_panel` test (`:2432`) drives a fake holding the target focus,
  so it never exercises the click that moves focus first.
- `write_answer` returns `Ok(Insertion { method: Accessibility })` immediately when
  `writer.write_focused_text` returns `Ok(())` (`insert.rs:424-430`). `write_via_clipboard`
  does the same when `clipboard.paste(pid)` returns `Ok(())` (`:466-472`), then `insert_answer`
  calls `record_insertion` (`:658-676`). Neither path reads the target text afterwards. QA #240
  observed `NOPASTE-BEFORE` unchanged after a clipboard insertion yet the panel showed Undo and
  `capture_index.sqlite` recorded `inserted_method=clipboard`, and a Chrome AX write returned
  success while the textarea stayed unchanged.

### 4.2 The decision

Use one active PTT tap that drops the chord event; host the panel in a non-activating `NSPanel`
subclass; and require a before/after target-text change before an insertion counts as successful.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Change the default PTT chord to a function key | One constant, no new code | Every configurable chord leaks the same way, and users' chosen chords remain broken; QA #239 reproduced the leak with the shipped chord |
| Post a synthetic key-up or consume only on release | No tap option change | The key-down already delivered the character and destroyed the selection; suppression must happen before delivery |
| Restore focus after `insert_answer` instead of fixing the window | Reuses `FocusAnchor::restore_focus` | Focus is read after the click already activated the panel, secure input was already cleared before the guard runs, and a restored caret cannot restore a destroyed selection (QA #238) |
| Keep the plain `NSWindow` and ignore the first click | Hides a control behind a click | The panel's buttons are the only Insert/Copy trigger; ignoring the click makes Insert unusable, and a second click still activates |
| Make the panel an always-on-top key window | Simple Tauri config | Violates README:45 and RFC-0002 §4.4 by definition; keystrokes stop reaching the user's app |
| Trust the `Ok(())` from Accessibility or the posted ⌘V | No extra reads | QA #240 proved both can report `Ok` while the field is unchanged; the panel and the insertion record lie |
| Compare only the selected range and length | One accessibility read | A no-op paste leaves the same range and text; an equal-length replacement can also be missed; compare the focused text value before and after (the selection is captured for rewrite/undo but is not part of the equality check) |
| Record the attempt and mark it unverified in the timeline | Preserves a row | Still tells the user Insert succeeded; the row exists only for a write that landed and is refusable by Undo |

**PTT consumption.** Construct the tap with `CGEventTapOptions::Default` (an active tap, allowed
by the Accessibility permission already required for PTT: `ptt::spawn_listener` already returns
`PermissionDenied` unless `AXIsProcessTrusted()` at `ptt.rs:85`, and `lib.rs:301` already asks
for Accessibility for push-to-talk, so this adds no new permission prompt) and a pure helper
`ptt::chord_event_consumed(keycode, down, autorepeat, pressed, target, mods_held) -> bool`.
The helper is true for the configured `target` key when it is the press (modifiers held), its
release while `pressed` is true, or an auto-repeat while `pressed` is true. In the callback, when
the helper is true, update `pressed`/send the transition exactly as today (a repeat changes no
state) and return `CallbackResult::Drop`; otherwise return `CallbackResult::Keep`. Every other key
and modifier combination keeps its current path, so ordinary typing and other shortcuts are
unchanged. Because an active tap can be disabled by the system, the callback also handles
`CGEventType::TapDisabledByTimeout` and `CGEventType::TapDisabledByUserInput` exactly as the
esc tap does (`panel.rs:911`): re-enable the tap through its mach port, reset `pressed` and
end any active hold so a disabled tap cannot strand an ask, and return `CallbackResult::Keep`.
The PTT tests assert the tap is constructed with `CGEventTapOptions::Default`, cover the
consumed/passed decisions and the tap-disabled re-enable branch.

**Non-activating panel.** In `panel.rs`, give the panel window an AppKit `NSPanel` subclass
(`RuoxiPanel`, no instance variables, installed before the first show) with
`NSWindowStyleMaskNonactivatingPanel`, `hidesOnDeactivate = false`, and overrides returning
`false` from `canBecomeKeyWindow` and `canBecomeMainWindow`. `acceptsFirstMouse:` is an `NSView`
method, not an `NSWindow` method, so override it on the panel's content view (the WebView host
`NSView`) to return `true`; an override on `RuoxiPanel` would never be called and the first click
could be swallowed ordering the panel front. Do not set `becomesKeyOnlyIfNeeded` (it has no
effect once the window can never become key). Neither mini nor panel mode contains a text input
— the answer is read-only and Settings and timeline are separate windows — so never becoming key
breaks no editing or search. Keep the existing floating level, all-spaces behaviour and native
drag region. Clicking a panel control is then delivered to the WebView without making Ruoxi the
active application, so the captured app stays frontmost, its focused element is unchanged, and
`SecureInput` still reports enabled. Keep the `insert_answer` focus guard as a second line, but
test the window policy that prevents focus from moving in the first place: the test asserts the
installed panel window is the `RuoxiPanel` `NSPanel` subclass, both key/main overrides are
false, and the content view accepts first mouse.

**Verified write.** Extend `AxWriter` with `read_focused_text(&self, pid: u32) ->
Result<Option<String>, AxFailure>` returning the focused element's full `AXValue`, and a
snapshot `TargetTextSnapshot { value, selection }` built from the existing
`read_target_range`; equality compares the focused text `value` only, never the selection. The
selection is recorded for the rewrite/undo path but a caret or selection move alone is not a
confirmed write. Before writing, `write_answer` attempts to capture the pre-write snapshot.
After the Accessibility call returns `Ok(())`, or after the clipboard fallback posts ⌘V and
restores the pasteboard, re-read the snapshot. The platform implementation polls the snapshot
for up to 500 ms in 20 ms steps to allow the posted ⌘V to be handled; tests inject a scripted
`TargetVerifier`/reader, so no unit test sleeps. If both reads succeed and the text value is
unchanged, return `InsertRefusal::TextUnchanged { capture_id, pid, method }`. If the before
read, the after read, or both cannot be read (including exactly one of the two succeeding),
return `InsertRefusal::TargetUnreadable { capture_id, pid, method }`; a failed after-read is
never treated as success. Only a changed after text value returns `Insertion` and reaches
`record_insertion`. On a refusal the clipboard is already restored by the existing
`write_via_clipboard` path and no insertion is recorded.

### 4.3 Measurement protocol

The northstar is the count of the four guarantees in the PRD, printed by
`bash scripts/northstar/write-the-answer-safely.sh`: each cargo-test guarantee counts 1 only
when its exact test runs and passes one test, and the visual guarantee only when the committed
image exists. The R1 test asserts the tap option is `CGEventTapOptions::Default` and the
consumed/passed decisions; the R2 test asserts the installed panel window is the `RuoxiPanel`
`NSPanel` subclass with `canBecomeKeyWindow`/`canBecomeMainWindow` false and the content view's
`acceptsFirstMouse:` true; the R3 test asserts the value-only before/after comparison and both
refusal reasons. The script does not count the manual QA reproductions; as an acceptance check
once per issue, also re-run the three QA reproductions (plain TextEdit selection under the
default chord, secure field with Insert clicked, thin-AX ignore-paste target, and Chrome AX
no-op) and expect no `◊`, no focus change on the panel click, a visible refusal sentence, and
no new `inserted_app` row. The target is 4 of 4.

### 4.4 Packaging

No new crates. The macOS code continues to use the existing `core-graphics`, `objc2`,
`objc2-app-kit` and `objc2-foundation` dependencies already in `shell/src-tauri/Cargo.toml`;
the panel subclass uses the Objective-C runtime already linked. The changes stay behind
`#[cfg(target_os = "macos")]` where platform-specific, so non-macOS targets still compile. No
bundle resource, binary or default is added; the idle memory envelope and startup time are
unchanged.

### 4.5 Rollback

Revert the feature pull request (one commit series) to restore the previous `ListenOnly` tap,
plain window mask and unverified write return; no schema migration or settings change is
involved. Existing insertion rows stay as they are, and new refusals add no rows. If only the
verified-write step misbehaves on a target app, reverting that commit returns the previous
reporting behaviour while leaving PTT and panel fixes in place; there is no runtime flag by
design.

## 5. Interfaces and data structures

- `ptt::chord_event_consumed(keycode, down, autorepeat, pressed, target, mods_held) -> bool`
  — pure decision used by the active event tap.
- `ptt::spawn_listener` — tap option changes from `CGEventTapOptions::ListenOnly` to
  `CGEventTapOptions::Default`; callback returns `CallbackResult::Drop` for a consumed chord
  event and `CallbackResult::Keep` otherwise, and handles `TapDisabledByTimeout` /
  `TapDisabledByUserInput` by re-enabling the tap and ending any hold.
- `panel::RuoxiPanel` — `NSPanel` subclass installed on the panel window: non-activating style
  mask, `hidesOnDeactivate = false`, `canBecomeKeyWindow`/`canBecomeMainWindow` false.
- panel content view (`NSView`) — overrides `acceptsFirstMouse:` to return `true` (an `NSView`
  method, not a window method).
- `panel::panel_style_policy() -> PanelStylePolicy` — testable description of the style mask,
  key/main flags and content-view first-mouse acceptance used by `apply_macos_panel_style`;
  the test asserts the installed window class is `RuoxiPanel`, an `NSPanel` subclass.
- `AxWriter::read_focused_text(&self, pid: u32) -> Result<Option<String>, AxFailure>` — reads the
  focused element's full `AXValue`.
- `insert::TargetTextSnapshot { value: Option<String>, selection: Option<Selection> }` — the
  before/after comparison unit; equality compares `value` only, not `selection`.
- `InsertRefusal::TextUnchanged { capture_id, pid, method }` and
  `InsertRefusal::TargetUnreadable { capture_id, pid, method }` — serialized `reason` values
  `text_unchanged` and `target_unreadable` with panel sentences; `TargetUnreadable` covers the
  before read, the after read, or both being unavailable.
- `scripts/northstar/write-the-answer-safely.sh` — prints the 0–4 guarantee count and exits 0
  only at 4.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Active PTT tap needs Accessibility permission where listen-only needed Input Monitoring | Existing PTT users might see a new permission prompt | `ptt::spawn_listener` already refuses unless `AXIsProcessTrusted()` (`ptt.rs:85`) and the shell already prompts Accessibility for push-to-talk (`lib.rs:301`, `:305`), so the active tap adds no new permission grant |
| The system disables the active tap (timeout or user input) | Push-to-talk silently stops working, or a hold is stranded | Handle `CGEventType::TapDisabledByTimeout` and `TapDisabledByUserInput` by re-enabling the tap (same pattern as the esc tap, `panel.rs:911`), reset `pressed` and end any active hold; a test covers the disabled event |
| Active PTT tap suppresses a legitimate chord in the target app | A user pressing the configured chord in a different app cannot type it there | The chord is a global push-to-talk hotkey already owned by Ruoxi; consumption applies only to the configured key and modifier state, with unit tests for unmodified `V`, `Option+Shift+other`, and auto-repeat |
| PTT key-up is not consumed after the modifiers are released | A stray key event reaches the target on release | Consume the release while the internal `pressed` state is true regardless of modifier flags, matching the existing release rule, and test it |
| Swapping in an `NSPanel` subclass destabilises Tauri's window or a future tao update | Crash or blank panel on show | Minimal subclass with no ivars installed before first show, existing Tauri handle kept; tests cover show/hide/mode switch and the debug app is launched in the QA run; reverting the commit restores the plain window |
| A target reports no readable `AXValue` even though the write worked | Legitimate app refuses with `TargetUnreadable` | Fall back to the existing text/range read for the missing side; if either the before or after focused text value cannot be read, refuse with `TargetUnreadable` rather than assuming success, and the refusal says Ruoxi could not confirm the write so the user can paste manually |
| A slow target applies the paste after the poll window | User sees a refusal while the text appears later | Poll up to 500 ms after the posted ⌘V; do not record a row when unconfirmed; the message says the write could not be confirmed, never that nothing happened |
| The before/after read sees the caret change only | A no-op AX write moves the selected range but not text | Equality compares the focused text value only, never the selection range (selection is captured only for rewrite/undo); a test covers a caret/selection-only change refusing as `TextUnchanged` |
| Secure input is re-enabled only after the click completes | A click still slips past the guard on a fast password field | The window never activates, so secure input never turns off on click; the existing pre-write `secure.is_enabled()` guard and the new non-activation test keep the refusal path |

## 7. Open questions

1. None. The fix uses public AppKit, Accessibility and CoreGraphics surfaces already linked by
   the shell; no human decision or new credential is needed.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `objc2`, `objc2-app-kit`, `objc2-foundation` | existing Rust crates | as in `shell/src-tauri/Cargo.toml` | `NSPanel` subclass and window flags |
| `core-graphics` | existing Rust crate | as in `shell/src-tauri/Cargo.toml` | active event tap and `CallbackResult::Drop` |
| macOS Accessibility API | system framework | macOS 26.0.1 | `AXValue` readback for write verification |
| `RFC-0002` | decision | Implemented (2026-12-10) | panel window and native write adapter contract amended here |
| `RFC-0004` | decision | Implemented (2026-12-10) | PTT lifecycle amended by chord consumption |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 PTT consumption | Active tap drops the configured chord's key events | `R1` | `cd shell/src-tauri && cargo test --lib ptt::tests::chord_keystroke_is_consumed_before_the_target` → `1 passed` |
| §4.2 Non-activating panel | `NSPanel` subclass with non-activating mask, never key/main, content view accepts first mouse | `R2` | `cd shell/src-tauri && cargo test --lib panel::tests::panel_click_never_activates_or_steals_focus` → `1 passed` |
| §4.2 Verified write | Before/after target text snapshot; refusal and no record unless changed | `R3` | `cd shell/src-tauri && cargo test --lib insert::tests::insert_refuses_when_target_text_did_not_change` → `1 passed` |
| §4.3 Measurement protocol | Committed image shows refusal beside untouched target | `R4` | `test -s docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png` → exit 0 |

## 10. Milestone alignment

Post-M2, on the shipped write-the-answer-in-place feature. It does not unblock a new milestone;
it removes three defects QA found in the existing capability before the next feature widens
the product. It should land before any new work builds on the insertion record or PTT path.

## 11. Changelog

- 2026-12-24 — RFC written with the PRD proposal for QA issues #238, #239 and #240.
- 2026-12-24 — Revised from nova-ruoxi's review of PR #292: provenance corrected to
  `363fea4b`, first-mouse override moved to the content view (and dead
  `becomesKeyOnlyIfNeeded` removed), snapshot equality fixed to value-only, mixed read failures
  refuse as `TargetUnreadable`, and tap-disabled re-enable plus the existing Accessibility
  permission recorded.
