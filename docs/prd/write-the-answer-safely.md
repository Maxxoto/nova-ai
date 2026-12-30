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
- **Status:** Retired — the in-place write path was removed on 2026-12-30 (see `### History`); the PTT-chord and non-activating panel protections remain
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

- **Metric:** Count of the retired feature's three guarantees that hold after the write path was removed: the configured PTT chord is still consumed before the target app, clicking or dragging the panel still never makes Ruoxi key or main, and the removed write path stays gone (no `insert.rs`, insert/undo commands or panel Insert/Undo callbacks)
- **Command:** `bash scripts/northstar/write-the-answer-safely.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3 (the two surviving protections hold and the removed write path stays gone)
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — While the configured push-to-talk chord is held (including auto-repeat) and
  released, the shell shall consume the chord's key-down, key-up and repeat events so they are
  never delivered to the focused target application, while still starting and stopping the ask
  exactly as before; all other key events shall pass through unchanged.
  - Serves: the default PTT chord types `◊` into the target and replaces a selection before the ask reads it.
  - Gate: `cd shell/src-tauri && cargo test --lib ptt::tests::chord_keystroke_is_consumed_before_the_target` → `1 passed`
  - evidence: docs/evidence/2026-12-24/write-the-answer-safely/R1.md
- [x] R2 — When the result panel is shown in mini or panel mode, clicking, dragging, or
  clicking its Insert/Copy control shall not make Ruoxi the frontmost application or move the
  focused element away from the captured app; with secure event input enabled on the focused
  field, the click path shall still return the `SecureInput` refusal and write and record
  nothing.
  - Serves: clicking the panel activated Ruoxi, stole focus, cleared secure input and bypassed the password-field refusal.
  - Gate: `cd shell/src-tauri && cargo test --lib panel::tests::panel_click_never_activates_or_steals_focus` → `1 passed`
  - evidence: docs/evidence/2026-12-24/write-the-answer-safely/R2.md
- [x] R3 — When an insertion returns success through Accessibility or the clipboard fallback,
  the shell shall have read the target's focused text before the write and shall read it again
  after the write, and shall return `TextUnchanged` when the text is unchanged or
  `TargetUnreadable` when either the before or after text cannot be read; a refusal shall record
  no insertion in the capture store and shall leave the clipboard restored.
  - Serves: Insert reported success, showed Undo and recorded a write while the target text stayed unchanged.
  - Gate: `cd shell/src-tauri && cargo test --lib insert::tests::insert_refuses_when_target_text_did_not_change` → `1 passed`
  - evidence: docs/evidence/2026-12-24/write-the-answer-safely/R3.md
- [x] R4 — The PRD shall show the panel's refusal state after clicking Insert beside the
  captured app's untouched target text.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png` → exit 0
  - evidence: docs/evidence/2026-12-24/write-the-answer-safely/R4.md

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
- 2026-12-24 — R1 done: the active PTT event tap consumes the configured chord's key-down, key-up and auto-repeat events while preserving the transition path, with `chord_event_consumed` covered by `ptt::tests::chord_keystroke_is_consumed_before_the_target`; evidence in `docs/evidence/2026-12-24/write-the-answer-safely/R1.md`.
- 2026-12-24 — R2 done: the panel is hosted by the non-activating `RuoxiPanel` `NSPanel` subclass (no key/main, first mouse accepted), with the policy and a secure-input click refusal covered by `panel::tests::panel_click_never_activates_or_steals_focus`; evidence in `docs/evidence/2026-12-24/write-the-answer-safely/R2.md`.
- 2026-12-24 — R3 done: both write paths read the focused target text before and after the write and return `TextUnchanged` or `TargetUnreadable` without recording an insertion, covered by `insert::tests::insert_refuses_when_target_text_did_not_change`; evidence in `docs/evidence/2026-12-24/write-the-answer-safely/R3.md`.
- 2026-12-24 — R4 done: the `safe-insert` capture group drives the shipping panel through the click on Insert against the shell's `TextUnchanged` refusal and composes the refusal beside a real screenshot of TextEdit's untouched target text, captured to `docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png`; evidence in `docs/evidence/2026-12-24/write-the-answer-safely/R4.md`.
- 2026-12-24 — Northstar measured at 4 of 4: the PTT chord consumption, panel non-activation, verified write refusal and committed refusal image guarantees all hold; the measurement command is `scripts/northstar/write-the-answer-safely.sh`, evidence in `docs/evidence/2026-12-24/write-the-answer-safely/northstar.md`.
- 2026-12-24 — Review follow-up: the active PTT tap re-arms itself on `TapDisabledByTimeout`/`TapDisabledByUserInput` (covered by `ptt::tests::disabled_tap_events_are_recognised`) so a slow callback cannot silently restore the chord leak, and R3's wording now matches the fail-closed refusal when either the before or after read is unreadable.
- 2026-12-30 — the write-in-place feature this PRD hardened was removed at the owner's request; the panel non-activation and PTT-chord consumption protections remain. The `scripts/northstar/write-the-answer-safely.sh` measurement was removed with the write path.
- 2026-12-31 — measure job: the removed write path left the PRD queuing a measurement for four guarantees that no longer exist and a command that was deleted with #362, so the PRD is marked retired and its northstar counts the two surviving protections plus the write path staying gone (`scripts/northstar/write-the-answer-safely.sh` restored, measured `3` against the target `3`; evidence in `docs/evidence/2026-12-31/write-the-answer-safely/northstar.md`).
