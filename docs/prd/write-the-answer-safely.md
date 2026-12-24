---
feature: write-the-answer-safely
branch: feat/write-the-answer-safely
base: stage
rfc: docs/rfc/RFC-0023-safe-in-place-write.md
surface: shell
visual: true
order: 245
depends: []
---

# Write the answer safely

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issues #238, #239 and #240 ·
  `shell/src-tauri/src/ptt.rs:98`, `:118` (listen-only tap keeps the PTT chord) ·
  `shell/src-tauri/src/panel.rs:256`, `:296` (NSPanel-only mask on a plain `NSWindow`) ·
  `shell/src-tauri/src/insert.rs:424-430`, `:466-472` (success returned before reading the
  target) · `README.md:45` and `docs/rfc/RFC-0002-platform-shell.md:105` (the panel never
  takes keyboard focus) · RFC-0023

## 1. Problem

The shipped `write-the-answer-in-place` feature promises that push-to-talk asks do not disturb
the captured app, that the panel never takes keyboard focus, and that an insertion either
lands in the target or refuses with a sentence. The running app breaks all three on
`origin/stage` `363fea4b` (QA issues #238, #239, #240).

The PTT listener is a listen-only tap and keeps every event, so the default
`Option+Shift+V` chord also types `◊` into the target and destroys a selected range before the
ask can read it:

```
$ sed -n '95,118p' shell/src-tauri/src/ptt.rs
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
...
                    CallbackResult::Keep
```

QA #239 measured `START placeholder END` becoming `◊START placeholder END`, and with a
selection active `REWRITE-SELECTION-MARKER` replaced by `◊` before `read_selection_for_ask` ran.
With the chord temporarily moved to `F8`, the same rewrite replaced the selected text with
`red` and Undo restored it, proving the leak is the chord itself.

The panel adds the NSPanel-only non-activating style bit to a plain `NSWindow`, and the click
activates Ruoxi:

```
$ sed -n '286,299p' shell/src-tauri/src/panel.rs
pub fn apply_macos_panel_style(app: &AppHandle) {
    ...
        let mask: usize = objc2::msg_send![&*ns_win, styleMask];
        let (): () = objc2::msg_send![&*ns_win, setStyleMask: mask | NS_STYLE_NONACTIVATING];
```

QA #238 clicked Insert on the panel and measured `AXFrontmost=1` for Ruoxi QA, the focused
element moving to `AXWebArea`, and `IsSecureEventInputEnabled()` changing from `1` to `0` — so
the secure-field guard was skipped and the panel showed Undo and recorded
`inserted_method: clipboard` while the password-field target was untouched. The focus guard
reads focus only after the command starts (`insert.rs:744-755`), after the click has already
stolen it, so `keep_focus` sees no change and the existing test
`insertion_does_not_activate_the_panel` (a fake whose focus never moves) passes.

Both write paths also report success without checking the target text changed:

```
$ sed -n '420,428p' shell/src-tauri/src/insert.rs
    match writer.write_focused_text(target.pid, answer) {
        Ok(()) => Ok(Insertion {
            capture_id: target.capture_id.clone(),
            target_pid: target.pid,
            method: InsertMethod::Accessibility,
        }),
```

and `write_via_clipboard` does the same on `clipboard.paste(pid) == Ok(())`
(`shell/src-tauri/src/insert.rs:466-472`) before `insert_answer` records the row
(`:658-676`). QA #240 left the thin-AX target at `NOPASTE-BEFORE` after clicking Insert, yet
the panel showed Undo and the store recorded `inserted_app=qa-nopaste-target`,
`inserted_method=clipboard`; a Chrome AX write returned AX success while the textarea stayed
unchanged.

Cost: the user loses their selection while asking a question, loses the caret in the app they
were editing, can have a password field written into despite the refusal, and is told a write
landed (and shown it on the timeline) when the answer is nowhere in their document.

## 2. Solution

Make the three promises true at their source: the PTT event tap consumes the configured chord
so no chord character reaches the target; the result panel is hosted by a true non-activating
`NSPanel` subclass that never becomes key or main and accepts clicks without activating
Ruoxi; and every insertion captures the focused target text before the write and requires a
different reading afterwards, refusing with `TextUnchanged` or `TargetUnreadable` and recording
nothing when the write cannot be confirmed. The existing selection rewrite, undo span and panel
actions keep their contracts (RFC-0023).

| Rejected | Reason |
| --- | --- |
| Move the default PTT chord to a function key | Any configurable chord leaks the same way and the user's chosen chord breaks again; QA #239 traced the leak to the tap option, not the key |
| Restore focus after `insert_answer` instead of fixing the panel window | The click activates the panel and clears secure input before the command reads its first focus; restoring focus afterwards cannot restore the destroyed selection or the skipped refusal (QA #238) |
| Trust the Accessibility success or posted ⌘V | QA #240 reproduced both reporting success with the field unchanged; the panel and timeline then lie |
| Add a Settings "verify writes" switch | Confirmation is correctness, not a preference; a control to disable it would allow the false success to return |
| Make Insert a copy-only button when the panel is focused | Removes the feature instead of fixing its window policy |
| Silently accept a target whose text cannot be read | Keeps the false-success failure where it is hardest to notice; a refusal with a clear sentence lets the user copy or retry |

## Northstar

- **Metric:** Count of the feature's four shipped safety guarantees that the northstar script proves: the PTT tap is built with the active `CGEventTapOptions::Default` option and drops the configured chord's key events (R1), the panel is installed as the `RuoxiPanel` `NSPanel` subclass whose `canBecomeKeyWindow`/`canBecomeMainWindow` are false and whose content view accepts first mouse (R2), an insertion is confirmed by a changed focused text value or refused with `TextUnchanged`/`TargetUnreadable` without recording (R3), and the committed image shows the refusal beside the untouched target (R4)
- **Command:** `bash scripts/northstar/write-the-answer-safely.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 4
- **Last measured:** not yet measured

## 3. Requirements

- [ ] R1 — While the configured push-to-talk chord is held (including auto-repeat) and
  released, the shell shall consume the chord's key-down, key-up and repeat events so they are
  never delivered to the focused target application, while still starting and stopping the ask
  exactly as before; all other key events shall pass through unchanged. The tap shall be built
  with the active `CGEventTapOptions::Default` option, and the requirement's test shall assert
  both that tap option and the consumed/passed decisions.
  - Serves: the default PTT chord types `◊` into the target and replaces a selection before the ask reads it.
  - Gate: `cd shell/src-tauri && cargo test --lib ptt::tests::chord_keystroke_is_consumed_before_the_target` → `1 passed`
- [ ] R2 — When the result panel is shown in mini or panel mode, clicking, dragging, or
  clicking its Insert/Copy control shall not make Ruoxi the frontmost application or move the
  focused element away from the captured app; with secure event input enabled on the focused
  field, the click path shall still return the `SecureInput` refusal and write and record
  nothing. The requirement's test shall assert the installed panel window is the `RuoxiPanel`
  `NSPanel` subclass with `canBecomeKeyWindow`/`canBecomeMainWindow` false and that the content
  view overrides `acceptsFirstMouse:` to return true.
  - Serves: clicking the panel activated Ruoxi, stole focus, cleared secure input and bypassed the password-field refusal.
  - Gate: `cd shell/src-tauri && cargo test --lib panel::tests::panel_click_never_activates_or_steals_focus` → `1 passed`
- [ ] R3 — When an insertion returns success through Accessibility or the clipboard fallback,
  the shell shall have read the target's focused text value before the write and shall read it
  again after the write; a result shall be success only when both reads succeed and the after
  text value differs from the before text value. It shall return `TextUnchanged` when both
  reads succeed and the text value is unchanged, and `TargetUnreadable` when the before read,
  the after read, or both cannot be read; a selection or caret change alone counts as
  unchanged. A refusal shall record no insertion in the capture store and shall leave the
  clipboard restored.
  - Serves: Insert reported success, showed Undo and recorded a write while the target text stayed unchanged.
  - Gate: `cd shell/src-tauri && cargo test --lib insert::tests::insert_refuses_when_target_text_did_not_change` → `1 passed`
- [ ] R4 — The PRD shall show the panel's refusal state after clicking Insert beside the
  captured app's untouched target text.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`. R1–R3 touch the Rust shell and name their own `cargo test --lib` commands
above, and `shell/src-tauri` must compile and pass `cargo test --lib`; R4 names its image gate.

## 4. Visual

![The result panel refusing an unconfirmed insertion beside the captured app's untouched target text](docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png)

## 5. Out of scope

- Changing the default PTT chord, the chord picker, or other global hotkeys.
- Changing the selection-rewrite matching or undo span behaviour beyond the new confirmation.
- Adding a Settings control, new shortcut, or runtime toggle for write confirmation.
- Making insertion possible while secure event input is on.
- Windows or Linux non-activating panel changes beyond keeping the crate compiling.
- Recording failed attempts as a new timeline event kind.

## 6. History

- 2026-12-24 — PRD written with RFC-0023 from QA issues #238, #239 and #240.
- 2026-12-24 — Refined from nova-ruoxi's review of PR #292: gates and northstar name the real
  tap option and installed subclass, `TargetUnreadable` covers either failed read, and
  selection-only changes count as unchanged.
