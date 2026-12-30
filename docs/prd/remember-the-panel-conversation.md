---
feature: remember-the-panel-conversation
branch: feat/remember-the-panel-conversation
base: stage
rfc: docs/rfc/RFC-0007-agent-brain.md
surface: sidecar
order: 40
depends: []
---

# Remember the panel conversation across a restart

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 4/4 requirements ticked, merged in [#22](https://github.com/Maxxoto/nova-ai/pull/22); evidence in [`docs/evidence/2026-12-09/remember-the-panel-conversation/`](../evidence/2026-12-09/remember-the-panel-conversation/)
- **Refs:** `src/app/interfaces/sidecar/server.py:98` (the only turn store), `:456-465` (the
  episodic block, answers cut to 400 characters), `:523` (where it enters the system
  prompt), `:630` (the only write), `:229-233` (the workspace the sidecar already has) ·
  `src/app/infrastructure/session/manager.py:14-45` (the repo's JSON session store) ·
  `shell/src-tauri/src/supervisor.rs:66-73` (workspace handed to the sidecar), `:223`
  ("brain restarted"), `:355-384` (the shell's episodic diary write) · RFC-0007 §4.2 layer 4
  (line 73: "Episodic window — last N turns of this session — ~1200") and §4.9 (lines
  142-146: "Keep JSON-file sessions … add `capture_ids`, `memory_refs`, latency samples per
  turn …, and abort markers")

## 1. Problem

RFC-0007 §4.9 says the brain keeps JSON-file sessions, and §4.2 gives the episodic window a
soft cap of ~1200 tokens. The sidecar does neither. Its whole conversation state is one
in-memory deque created in `SidecarServer.__init__`:

```python
self._turns: deque[dict[str, str]] = deque(maxlen=6)     # server.py:98
```

Nothing writes it to disk, nothing reads it back, and `self._turns.append(...)` at `:630` is
the only mutation. The sidecar is a child process the shell spawns on launch and respawns
after a failure (`supervisor.rs:66-73`, `:223`), so `_turns` dies with the process.

Measured on this tree with a two-process probe — spawn `python -m app.interfaces.sidecar`
twice over one `RUOXI_WORKSPACE`, finish one ask in the first process, then build a server
object per process and read its context block:

```
process A answered     : "[mock] Heard: 'my exam is on Friday' about 0 capture(s). "
process A exited       : 0
files left behind      : (none)
process A context block: "\nRecent conversation (context only):\nUser: my exam is on Friday\nRuoxi: [mock] Heard: 'my exam is on Friday' about 0 capture(s). "
process B context block: ''
turn store             : deque(maxlen=6)
```

`files left behind: (none)` is the first cost: a finished turn leaves no trace in the
workspace, so `.nova/sessions/` — the directory the brain's own `SessionManager` writes —
does not exist for the desktop path at all. `process B context block: ''` is the second: the
next process starts with an empty thread, so a follow-up that says *"and what about
Thursday?"* has no antecedent to resolve against. The user either repeats the question or
gets an answer about the wrong thing.

Two things make this a real loss rather than a cosmetic one:

1. **The shell restarts the brain mid-use.** `supervisor.rs:223` reports
   `"brain restarted"` to the panel, and every app launch is a new process. The thread the
   user was in the middle of — the one reason a companion panel is worth a window — is the
   thing that does not survive.
2. **The window is unbounded in the other direction.** `deque(maxlen=6)` caps the number of
   turns, not their size, so six long answers can be thousands of tokens under a layer whose
   RFC cap is ~1200; and `_episodic_block` cuts each answer with `turn['a'][:400]`
   (`server.py:462`), which hands the model a sentence that stops mid-word and reads as if
   the answer ended there.

The episode text itself is not gone forever: on a completed ask the shell writes a diary
entry (`supervisor.rs:355-384`, `log_episodic`), so a later `memory.search` *can* find the
previous question and answer. That is a different thing from a thread — it costs one of the
three tool steps, it depends on the model choosing to search, and a diary line cannot be
restored as the turn the user was continuing.

## 2. Solution

Give the sidecar a session file it owns: on startup, load the turns from
`<workspace>/sessions/panel_desktop.json` through the repo's existing JSON session pattern
(`SessionManager`, key `panel:desktop`); on a completed turn, append one record carrying the
question, the answer, the capture ids and the memory ids the answer could cite; build the
episodic block from that file, newest turns kept, bounded by characters to the RFC's soft
cap so a turn is dropped whole rather than cut mid-sentence; and when a turn is aborted,
record an abort marker instead of an answer, which is never restored as context.

| Rejected | Reason |
| --- | --- |
| Keep `_turns` in memory and let the model search the diary (today's shape) | The antecedent is missing on the very next ask, recovering it costs a tool step out of three, and a diary line is not a turn |
| Persist the turn in the Rust shell instead | The shell has no turn state today; keeping conversation text in both the shell and the brain duplicates the contract and puts the thread where the model cannot read it |
| Write the session after every streamed token | A file write per token, and a half-streamed answer restored as if it were finished |
| Keep the window in the SQLite FTS memory store | That store is a search index with diary semantics and 12-month compaction; a thread needs order and exact turns |
| Store the file in `~/.nova` instead of the sidecar's workspace | The shell already hands the sidecar `<app_data>/workspace` for state (`supervisor.rs:66-73`), and RFC-0009 asks for one data dir; a third location is one more place to miss when the user purges data |
| Grow the deque and keep it in memory | A restart still empties it, and a bigger window makes the loss on restart larger |

## Northstar

- **Metric:** Count of the feature's eight pinned session guarantees that hold: a finished turn is written with its capture and memory ids, a restarted sidecar restores the thread into the next ask, the episodic window is bounded and keeps turns whole, the window stops at the first omitted turn rather than leaving a hole, an aborted turn is marked and never restored, an abort before the turn starts still leaves its marker, an abort before the turn starts after a finished turn still leaves its marker, and a stale abort flag does not mark the next ask as aborted
- **Command:** `out=$(uv run pytest -q tests/unit/test_sidecar_session.py::test_turn_is_written tests/unit/test_sidecar_session.py::test_restart_keeps_the_thread tests/unit/test_sidecar_session.py::test_episodic_window_is_bounded_and_whole tests/unit/test_sidecar_session.py::test_episodic_window_stops_at_the_first_turn_that_does_not_fit tests/unit/test_sidecar_session.py::test_aborted_turn_is_marked_and_never_restored tests/unit/test_sidecar_session.py::test_abort_before_the_turn_starts_is_marked tests/unit/test_sidecar_session.py::test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked tests/unit/test_sidecar_session.py::test_a_stale_abort_flag_does_not_mark_the_next_ask --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 8` → one number on stdout, exit 0 only at the target. Each named node ID is one non-parametrized test, so the count is one per guarantee; parametrizing one would raise the count and fail the target check.
- **Target:** 8
- **Last measured:** 8 — 2026-12-30

## 3. Requirements

- [x] R1 — When a turn completes, the sidecar shall append it to the workspace session file,
  carrying the question, the answer, the capture ids and the memory ids the answer was
  allowed to cite.
  - Serves: a finished turn leaving no trace in the workspace (`files left behind: (none)`).
  - Gate: `uv run pytest -q tests/unit/test_sidecar_session.py -k turn_is_written` → `1 passed`
  - evidence: docs/evidence/2026-12-09/remember-the-panel-conversation/R1.md
- [x] R2 — When the sidecar starts, it shall load the turns from that session file, so the
  next ask's context carries what the previous process finished.
  - Serves: the follow-up after a restart having no antecedent (`process B context block: ''`).
  - Gate: `uv run pytest -q tests/unit/test_sidecar_session.py -k restart_keeps_the_thread` → `1 passed`
  - evidence: docs/evidence/2026-12-09/remember-the-panel-conversation/R2.md
- [x] R3 — The episodic window shall be bounded by characters, keeping the newest whole turns
  and dropping older ones entire, and shall never hand the model a truncated answer.
  - Serves: a window whose size is unbounded by tokens and whose answers stop mid-sentence.
  - Gate: `uv run pytest -q tests/unit/test_sidecar_session.py -k episodic_window_is_bounded_and_whole` → `1 passed`
  - evidence: docs/evidence/2026-12-09/remember-the-panel-conversation/R3.md
- [x] R4 — When a turn is aborted, the session shall record an abort marker with no answer
  text, and a later process shall not offer that turn as conversation context.
  - Serves: an answer the user rejected coming back as context after a restart.
  - Gate: `uv run pytest -q tests/unit/test_sidecar_session.py -k aborted_turn_is_marked_and_never_restored` → `1 passed`
  - evidence: docs/evidence/2026-12-09/remember-the-panel-conversation/R4.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

## 4. Out of scope

- The panel showing a scrollback of earlier turns; this PRD is the brain's half only.
- Moving the shell's episodic diary write (`supervisor.rs:355-384`) into the brain.
- Session compaction or consolidation into memory (RFC-0006 §4.7).
- Choosing between several sessions, per-capture threads, or cross-device sync.
- Retention and purge UI for session files; RFC-0009's data-dir wipe already covers them.

## 5. History

- 2026-12-08 — PRD written from the two-process probe above: one completed turn leaves no
  file in the workspace, and the next process starts with an empty episodic block.
- 2026-12-09 — R1 landed: the sidecar owns `sessions/panel_desktop.json` in the workspace
  (`key: panel:desktop`) and appends every finished turn to it with its `capture_ids` and
  `memory_refs`, from all four completion paths; `Message`/`add_message` grew those two
  optional fields (RFC-0007 §4.9). Gate: `73 passed`, `GATE: PASS`.
- 2026-12-09 — R2 landed: startup rebuilds the episodic window from that file
  (`_restore_turns`, pairing each question with the answer that followed it), so the process
  the shell respawns mid-use has the thread the previous one finished; `SessionManager.path_for`
  lets the restore check existence without creating anything. R2 also exposed that two sidecar
  tests ran against the developer's real `~/.nova`; both now own a `RUOXI_WORKSPACE`. Gate:
  `74 passed`, `GATE: PASS`.
- 2026-12-09 — R3 landed: `_episodic_block` is bounded by characters (`_EPISODIC_CAP_CHARS =
  4800`, RFC-0007 §4.2 layer 4's ~1200-token soft cap) instead of by `deque(maxlen=6)` alone,
  keeps the newest turns whole, drops older ones entire and names how many did not fit; the
  `turn['a'][:400]` cut is gone, so no answer reaches the model as a fragment. Gate:
  `75 passed`, `GATE: PASS`.
- 2026-12-09 — R4 landed: an aborted turn is recorded as a marker, never as an answer. The
  session keeps the question and its captures, the assistant record carries `aborted: true`
  and `[aborted by user: no answer]`, and `_restore_turns` skips it, so a restarted process
  does not offer the rejected turn as context. `_record_abort` covers the paths Esc actually
  takes — mid-stream, before the tool loop, and the task cancellation in `_run_ask` — and
  `_turn_recorded` keeps one turn to one record. `Message.aborted` / `add_message(aborted=)`
  make the marker structured rather than inferred from text. Gate: `77 passed`,
  `GATE: PASS`.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — added the Northstar metric: the four session guarantees are measured by the Northstar command above, which pins their four node IDs in `tests/unit/test_sidecar_session.py`, and all four hold (4/4).
- 2026-12-19 — measured 4/4 again and closed the pre-start abort gap found while auditing the path: `_run_ask` returned `aborted by user` without recording the abort marker when Esc landed before the task began, so a restart had no record of the stopped turn; it now records the marker, pinned by `test_abort_before_the_turn_starts_is_marked`. Gate: `130 passed`, `rust: 349 passed`, `GATE: PASS`.
- 2026-12-22 — measured 4/4 again and closed a hole in the episodic window found while auditing the path: `_episodic_block` counted an oversized turn and kept scanning older turns, so a tiny old turn could be rendered right before the newest turn while the large turn between them was dropped. The window now ends at the first turn that does not fit and counts every dropped turn, pinned by `test_episodic_window_stops_at_the_first_turn_that_does_not_fit`. Gate: `135 passed`, `rust: 359 passed`, `GATE: PASS`.
- 2026-12-22 — answered review feedback on #215: the episodic drop marker now says "omitted" rather than "did not fit", since contiguous turns can be dropped without overflowing the cap; the early-abort test pins that the stopped turn stays out of the in-memory window and a new test pins that `_start_ask` clears a stale `_abort` flag; the oversized-turn test derives its length from `_EPISODIC_CAP_CHARS`; the Northstar command now pins seven guarantees including early abort, window contiguity and the stale-flag lifecycle, measured 7/7. Gate: `136 passed`, `rust: 359 passed`, `GATE: PASS`.
- 2026-12-30 — measured 7/7 again and closed an abort-recording gap found while auditing the path: `_turn_recorded` was reset only in `_agent_answer`, so after a finished turn an ask aborted before the task started hit the early return in `_record_abort` and left no marker at all; `_run_ask` now resets the flag before its early-abort check, pinned by `test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked`. Gate: `175 passed`, `rust: 461 passed`, `GATE: PASS`.
- 2026-12-30 — answered review feedback on #353: pinned `test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked` in the Northstar command and raised the target to 8 so the abort-after-finished-turn path cannot regress while the metric reads full; added a non-empty content assertion to the stale-abort test; kept the `_turn_recorded` reset in `_agent_answer` because direct `_agent_answer` callers rely on it; removed the unnecessary deque copy in `_episodic_block`. Measured 8/8. Gate: `GATE: PASS`.
