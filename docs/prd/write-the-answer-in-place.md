---
feature: write-the-answer-in-place
branch: feat/write-the-answer-in-place
base: stage
rfc: docs/rfc/RFC-0007-agent-brain.md
surface: shell
order: 90
depends: []
---

# Write the answer in place

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 9/9 requirements ticked, merged in [#45](https://github.com/Maxxoto/nova-ai/pull/45); evidence in [`docs/evidence/2026-12-09/write-the-answer-in-place/`](../evidence/2026-12-09/write-the-answer-in-place/) and [`docs/evidence/2026-12-10/write-the-answer-in-place/`](../evidence/2026-12-10/write-the-answer-in-place/)
- **Refs:** `shell/src-tauri/src/capture.rs:65-72` (`WindowMeta.pid`) · `:85-87`
  (the pid is used for one thing: excluding our own window) · `:131-152`
  (`to_new_capture` keeps `app` and `title`, drops `pid`) ·
  `shell/src-tauri/src/capture_store.rs:88-93` (`NewCapture`), `:107-113`
  (`CaptureRecord`) · `shell/src-tauri/src/ask.rs:23-40` (`CurrentCapture`) ·
  `shell/src-tauri/src/permissions.rs:12`, `:30`, `:59`, `:126` (Accessibility
  is already requested) · `shell/src-tauri/src/ptt.rs:20`, `:30` ·
  `README.md:48` (the panel never takes keyboard focus) · RFC-0001:50-54,
  RFC-0002:39-42 ("machine control" deferred to a native adapter) ·
  `docs/research/next-iteration/act-in-place.md` (the research this comes from)

## 1. Problem

The product answers beside your work and then hands the answer back to you as
text in a panel. For an answer that has to land in the editor, the terminal, or a
review comment box — which is most of them for an engineer — the user retypes it,
and the retype is the context switch the product exists to remove.

Nothing in the shell can write. Every `CGEvent` use is listen-only, and no
clipboard, text-insertion, or frontmost-application API is called anywhere:

```
$ grep -rn "NSPasteboard\|pasteboard\|enigo\|type_text\|insert_text" \
    --include=*.rs --include=*.py shell/src-tauri/src src/app | wc -l
       0
$ grep -rn "frontmostApplication\|NSWorkspace" --include=*.rs shell/src-tauri/src | wc -l
       0
```

The one write-capable surface in the product is the sidecar's `exec` and
`write_file`/`edit_file`, scoped to `~/.nova`
(`src/app/infrastructure/tools/shell.py`, `filesystem.py`) — it cannot reach the
editor the user is looking at.

Worse, the target is already known and thrown away. The window capture path reads
the frontmost window's pid (`capture.rs:227-228`) and uses it for exactly one
thing, excluding our own window (`:87`). `to_new_capture` keeps `app` and `title`
and drops the pid (`:131-152`), so `NewCapture`, `CaptureRecord` and
`CurrentCapture` hold a display name and no address.

The cost, measured outside this repo: 15–30 minutes of coding time lost per
context switch for developers (Jellyfish), 9.5 minutes to regain a workflow after
an app switch (Qatalog/Cornell), and in Atlassian's 2026 developer survey —
n > 1,500 — 87% of developers say AI makes them faster while **only 28% report
less friction**, with 45% naming context switching. The switch back is the whole
remainder.

## 2. Solution

Give the panel a write path: the finished answer, and a rewrite of the text the
user has selected, are written into the application the capture came from,
addressed by the pid recorded at capture time. Insertion goes through the
Accessibility API first, the clipboard as a fallback with the previous clipboard
restored, and refuses rather than synthesizing keystrokes. The panel keeps its
promise of never taking keyboard focus, and every insertion records which capture
and which target it came from.

The research note ranks three alternatives and rejects them for this iteration
(watch-then-act, evidence bundle, clipboard-only). The two that matter here:

| Rejected | Reason |
| --- | --- |
| Clipboard-only "copy answer" as the whole feature | Keeps the retype — pasting into the right place is still the switch — and does not enable the selection rewrite, which is the larger half of the value. |
| Synthesizing keystrokes character by character | Universally "works", but breaks IME, autocomplete and the app's undo stack; the failure mode is a corrupted edit the user blames on us. |
| Resolving the target as "whatever is frontmost when the user presses ⌘⏎" | The user may have clicked elsewhere while the answer streamed; the wrong window receives the text. The capture's pid is the only honest address. |

## Northstar

- **Metric:** Count of the feature's nine write-in-place guarantees that hold: the captured pid survives to the ask, insertion targets it and not the frontmost app, the clipboard fallback restores the pasteboard, a selection is replaced only in its range, secure input refuses insertion, undo restores the replaced text, missing Accessibility makes Copy the primary action, an insertion records its capture target and method, and insertion never activates the panel
- **Command:** the fenced block below prints one number on stdout and exits 0 only when the count equals the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output and keeps cargo's stderr visible on the run):

  ```bash
  n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::target_pid_survives_the_capture_record insert::tests::insert_targets_the_captured_pid_not_the_frontmost_app insert::tests::insert_falls_back_to_clipboard_and_restores_it insert::tests::transform_replaces_the_selected_range_only insert::tests::insertion_refuses_secure_input insert::tests::undo_restores_the_replaced_text insert::tests::without_accessibility_the_primary_action_is_copy insert::tests::insertion_records_capture_target_and_method insert::tests::insertion_does_not_activate_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; echo "$n"; test "$n" -eq 9
  ```
- **Target:** 9
- **Last measured:** 9 — 2026-12-23

## 3. Requirements

- [x] R1 — When a capture is taken, the record shall carry the captured window's
  process id through `Captured` → `NewCapture` → `CaptureRecord` →
  `CurrentCapture`, so an ask knows its target without guessing.
  · evidence: docs/evidence/2026-12-09/write-the-answer-in-place/R1.md
  - Serves: "the target is already known and thrown away".
  - Gate: `cd shell/src-tauri && cargo test --lib target_pid_survives_the_capture_record` → `1 passed`
- [x] R2 — When the user presses ⌘⏎ on a finished answer, the shell shall write
  the answer into the focused text element of the pid captured at `begin_ask`,
  and shall never resolve the target from the frontmost application at insert
  time.
  · evidence: docs/evidence/2026-12-09/write-the-answer-in-place/R2.md
  - Serves: the retype.
  - Gate: `cd shell/src-tauri && cargo test --lib insert_targets_the_captured_pid_not_the_frontmost_app` → `1 passed`
- [x] R3 — When the Accessibility path cannot write (no focused element, no
  writable attribute), the shell shall fall back to clipboard + a synthesized ⌘V
  and restore the previous clipboard contents afterwards; when that also fails it
  shall return a refusal reason instead of typing.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R3.md
  - Serves: a write path that works in apps where AX is thin (browsers, Electron).
  - Gate: `cd shell/src-tauri && cargo test --lib insert_falls_back_to_clipboard_and_restores_it` → `1 passed`
- [x] R4 — When the user presses ⌘⏎ with a text selection in the target app, the
  shell shall read the selected range, send it as the ask's context, and replace
  that same range with the answer — the "rewrite what I selected" path.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R4.md
  - Serves: the retype, for transforms rather than greenfield text.
  - Gate: `cd shell/src-tauri && cargo test --lib transform_replaces_the_selected_range_only` → `1 passed`
- [x] R5 — While secure event input is enabled (password fields), the shell shall
  refuse insertion and say so in the panel, and shall not read a selection.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R5.md
  - Serves: a write path that never types into a credential field.
  - Gate: `cd shell/src-tauri && cargo test --lib insertion_refuses_secure_input` → `1 passed`
- [x] R6 — When the user presses ⌘Z in the panel, the shell shall revert the last
  insertion by restoring the text it replaced; the panel's undo, not the target
  app's.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R6.md
  - Serves: the trust cost of writing into someone else's buffer.
  - Gate: `cd shell/src-tauri && cargo test --lib undo_restores_the_replaced_text` → `1 passed`
- [x] R7 — While Accessibility is not granted, the panel's primary action shall
  be **Copy**, the trust chip shall name the missing permission, and the settings
  row shall deep-link `Privacy_Accessibility` through the existing
  `permissions.rs` pane map.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R7.md
  - Serves: an honest degrade instead of a button that silently fails.
  - Gate: `cd shell/src-tauri && cargo test --lib without_accessibility_the_primary_action_is_copy` → `1 passed`
- [x] R8 — When an answer is inserted, the shell shall record
  `{capture_id, target_app, method}` against that capture so the timeline can say
  where the text went.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R8.md
  - Serves: provenance — every other answer in this product cites its capture.
  - Gate: `cd shell/src-tauri && cargo test --lib insertion_records_capture_target_and_method` → `1 passed`
- [x] R9 — While the panel is moving text, it shall not activate itself or alter
  any other window: after an insertion the frontmost application and the focused
  element shall be unchanged from before it.
  · evidence: docs/evidence/2026-12-10/write-the-answer-in-place/R9.md
  - Serves: `README.md:48` — "never takes keyboard focus from what you are doing".
  - Gate: `cd shell/src-tauri && cargo test --lib insertion_does_not_activate_the_panel` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same
commands are in `AGENTS.md` §4). Requirements R2–R6, R8 and R9 touch Rust and
name their own `cargo test --lib` command above; R7 touches the panel UI and also
runs `cd shell/ui && pnpm build`.

## 4. Out of scope

- Typing into another application's window that is not frontmost, or into another
  Space; the frontmost window of the captured pid is the only target.
- Character-by-character synthesis, and any insertion into a terminal without an
  explicit per-app opt-in (paste-safety prompts make silent multi-line pastes
  dangerous).
- Watching an event and acting unprompted — that is the next feature in the
  research note, and it is worth nothing until this write path exists.
- Reading anything from the screen beyond the text selection R4 asks for;
  auto-capture stays off by default and unchanged.
- Windows and Linux insertion paths.

## 5. History

- 2026-12-09 — PRD written from `docs/research/next-iteration/act-in-place.md`
  (Tavily research + repo recon); proposed for review, nothing implemented.
- 2026-12-09 — R1 done: the window's pid rides `Captured` → `NewCapture` →
  `CaptureRecord` → `CurrentCapture`, indexed and rebuilt from the sidecar, with a
  migration for indexes written before it; a path that never learns a pid stores
  `None` instead of guessing.
- 2026-12-09 — R2 done: ⌘⏎ writes the finished answer into the focused text element
  of the pid the capture recorded, through `AXSelectedText`, released through a
  `Drop`-wrapped `AXUIElementRef`; a capture with no pid is refused, never
  resolved from the frontmost application, and an empty answer is never written.
- 2026-12-10 — R3 done: when Accessibility will not take the write (no focused
  element, no settable attribute) the answer goes through the pasteboard — the
  previous contents snapshotted as type/byte pairs and given back after a ⌘V
  posted to the captured pid, never to the frontmost app. A refusal to paste is
  a `ClipboardRefused` reason, not synthesized keystrokes; Accessibility itself
  being unavailable does not borrow the clipboard, because posting ⌘V needs the
  same trust.
- 2026-12-10 — R4 done: an ask made with text selected reads that selection and
  its range from the captured pid, sends the text as the ask's context
  (`AskParams` gains `selection`, which the sidecar puts in front of the model as
  the text to rewrite), and ⌘⏎ puts the range back before writing
  `AXSelectedText` over it — an exact replacement even if the caret drifted. A
  caret or an app with no selection inserts as before; a range that can no longer
  be addressed refuses instead of pasting beside it, and neither a dismissed
  panel nor another capture's answer can reuse a stale range.
- 2026-12-10 — R5 done: while macOS reports secure event input
  (`IsSecureEventInputEnabled`, read once per ⌘⏎ and once per ask) the shell
  refuses with `SecureInput` naming the capture and the pid, and reads no
  selection at all — neither Accessibility nor the clipboard fallback borrows a
  password field, and the pasteboard is left exactly as the user had it. The
  guard sits in `insert_text_with`, the shape the command runs.
- 2026-12-10 — R6 done: ⌘Z in the panel puts back the text the last insertion
  replaced. The span a write lands on is read before it (`read_target_range`: a
  caret is a zero-length range), the write records `{capture_id, pid, location,
  length, replaced}` with `length` the answer's own character count, and undo
  selects that recorded span again before writing the old text over it — so a
  drifted caret cannot move the undo, and an insertion at a caret is undone by
  deleting exactly the answer. Secure event input refuses the undo as it refuses
  every other write; a capture that is dismissed drops its undo, and one
  capture's ⌘Z never plays back another's. The undo is consumed only when the
  old text is back, and it is the panel's — the target app's undo stack never
  saw an edit it could name.
- 2026-12-10 — R7 done: the shell answers what the panel's primary action is.
  `write_affordance` turns one fact — is this process trusted for Accessibility
  — into `Insert` or `Copy`, and the footer's ⌘⏎ performs whichever it says: a
  write into the captured pid when the permission is there, `copy_answer` (the
  same pasteboard R3's fallback borrows) when it is not. A trust chip names the
  missing permission in words and opens the Privacy pane the shell resolves
  through `permissions.rs`'s own `pane_for` map, so no pane string lives in the
  UI; the settings row's Accessibility line now says what the permission is for
  (writing answers back, not "hotkeys only"), which it had been misstating since
  R2.
- 2026-12-10 — R8 done: an insertion is recorded against the capture it was
  written for. `InsertionRecord` holds the app the capture named and the path
  that carried the text, `CaptureRecord` carries it as `insertion` (absent until
  a ⌘⏎ lands), and `CaptureStore::record_insertion` writes the sidecar first and
  the index second — two columns added by `migrate_index`, so a store written
  before this keeps working and a rebuild from the files keeps the record. The
  method is `InsertMethod::as_str`, the same word the panel is told, so a
  clipboard fallback is never filed as an Accessibility write. `insert_answer`
  records after the write and logs a failure rather than turning a write that
  happened into a refusal; the timeline row now carries `inserted`, so the
  timeline's own read path can say where a capture's answer went.
- 2026-12-10 — R9 done: the ⌘⏎ path reads the user's focus before the first
  platform call and again before it returns, over every outcome — the rewrite,
  the Accessibility write, the clipboard fallback and every refusal. `FocusState`
  holds the two facts a stolen focus changes: the frontmost application's pid and
  the pid that owns the focused element (our own when the panel's non-activating
  window carries the keyboard), both read from the system-wide element without
  raising anything. `keep_focus` compares them; an unchanged pair asks the window
  server for nothing, a changed pair is repaired through `FocusAnchor::restore_focus`
  (`AXFrontmost` on the app that owned the focus) and the repair is read back
  before it is called done, and a repair that cannot run is a log — never a
  refusal for text that landed. A session that cannot report its focus restores
  nothing on a guess.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-11 — the `<kbd>⌘⏎</kbd>` chord was withdrawn from the panel. The window is
  ordered front without becoming key and never takes keyboard focus (`README.md:45-48`), so
  the webview's `keydown` listener never ran in the app; the chord only existed in the
  browser harness. The primary-action button keeps R2/R7's write-or-copy path, and the hint
  and the dead listener are gone. R2's trigger is now the button, not the chord.
- 2026-12-15 — northstar job: defined the metric as the nine write-in-place guarantees, one named test each, ran the command on this Mac and measured `9` against the target `9`.
- 2026-12-15 — the duplicate northstar this branch added was removed: the job ran twice on
  the branch and appended a second `## Northstar` section, while `#157`'s squash had already
  carried the first run's measured section into `stage`. The file ends with exactly one
  `## Northstar` heading — the one whose command
  `docs/evidence/2026-12-15/write-the-answer-in-place/northstar.md` records.
- 2026-12-20 — `measure` job: re-measured `9` against the target `9` (`docs/evidence/2026-12-20/write-the-answer-in-place/northstar.md`).
  Refinement at target: the panel now shows insertion and undo refusals in words (the shell
  serialises `InsertFailure { reason, message }` and the panel renders a `role="alert"`
  notice), and a successful insertion offers a clickable **Undo** button — the ⌘Z keydown
  listener was unreachable because the panel window never takes keyboard focus. Proven by
  `shell/ui/tests/panel-write.spec.ts` (2 failed before, 2 passed after) and the Rust wire test
  `a_refusal_reaches_the_panel_with_its_sentence`.
- 2026-12-23 — `measure` job: re-measured `9` against the target `9` (`docs/evidence/2026-12-23/write-the-answer-in-place/northstar.md`).
  Refinement at target: Copy (the primary action without Accessibility) no longer claims `Copied`
  when the shell rejects `copy_answer`; the panel shows the refusal sentence in its alert and only
  confirms after the pasteboard write resolves, proven by `shell/ui/tests/panel-write.spec.ts`
  (1 failed before, 5 passed after).
- 2026-12-30 — feature removed at the owner's request: the panel's Insert action, the write-in-place/undo commands, captured-pid plumbing, selection rewrite context, insertion records and timeline display are gone. The panel now offers only a compact Copy icon.
