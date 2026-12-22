# Northstar — meeting-secretary

- **Requirement:** measure job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's ten end-to-end guarantees that hold: a window matches a meeting rule, both audio sources mix without clipping, a running stream yields contiguous overlapping chunks, a closed session writes audio and transcript to disk, an unclosed session survives a restart, a vault path must be an existing directory, a note renders front matter and citations, a meeting appends to the day's note, stopping keeps the partial transcript, and the tray and panel name the running meeting
- **Target:** 10

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list)" || printf 'meeting-secretary northstar: cargo test --list failed, so none of the seven rust legs ran\n' >&2; for t in meeting::tests::meeting_candidates_match_the_default_rules mixer::tests::mixer_keeps_both_sources_without_clipping meeting_session::tests::meeting_session_writes_audio_and_transcript meeting_session::tests::a_meeting_that_never_closed_is_still_there_after_a_restart settings::tests::vault_path_must_be_an_existing_directory meeting_recorder::tests::stopping_a_meeting_keeps_the_partial_transcript meeting_recorder::tests::a_running_meeting_names_itself_in_the_tray_and_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$t" >&2; fi; done; for p in tests/unit/test_meeting_chunker.py::test_emits_contiguous_chunks tests/unit/test_meeting_note.py::test_renders_front_matter_and_citations tests/unit/test_meeting_note.py::test_appends_to_existing_daily_note; do if out=$(uv run pytest -q "$p" --disable-warnings) && printf '%s\n' "$out" | grep -q '1 passed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$p" >&2; fi; done; echo "$n"; test "$n" -eq 10
```

## Output

Re-run on 2026-12-20 on this tree:

```text
10
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. The tray tooltip, the panel's recording band and the floating pill all advertise
`⌥⇧D` as the shortcut that stops a meeting (`Stop recording · Alt+Shift+D`), and R8 says
`⌥⇧D shall stop it`. In the shell's global shortcut handler (`lib.rs:366-376`) the dismiss
hotkey only hid the panel and cleared annotations — it never checked whether a meeting was
recording. Pressing the shortcut on the pill's advertised key did not stop the recording.

A second gap sat in the same stop path: `meeting_capture::meeting_stop` (the panel's **Stop**
control) settled the pill but did not call `tray::refresh_meeting_line`, so the tray menu
could keep saying `Stop Meeting` after the panel ended the call.

Closed test-first: `meeting_capture::dismiss_shortcut` now returns `None` when nothing
records so the shortcut keeps its RFC-0011 dismiss-panel meaning, and stops the running
meeting through `stop_meeting` (keeping the partial transcript and filing the note) when one
records, returning that stop's own `MeetingState`; the global shortcut handler uses the
returned state's indicator to settle the notice windows, refreshes the tray line, and every
start and stop emits `meeting:state` so an open panel redraws its recording band now instead
of waiting for its five-second poll; `meeting_stop` refreshes the tray line on every stop. The new Rust test
`meeting_capture::tests::the_dismiss_shortcut_stops_a_running_meeting` failed before the
function existed (`error[E0425]: cannot find function dismiss_shortcut in this scope`) and
passes after it:

```text
running 1 test
test meeting_capture::tests::the_dismiss_shortcut_stops_a_running_meeting ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 356 filtered out; finished in 0.03s
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
130 passed, 10 warnings in 22.44s
ALL CHECKS PASSED
rust: 355 passed
GATE: PASS
```

The Rust leg counts reconcile: `cargo test --lib -- --list` reports 357 tests, 2 of which are
`#[ignore]`d, so the full run reports 355 passed and the single northstar test's run reports
`356 filtered out` (357 total minus the one selected test).

Verdict: PASS — 10/10 guarantees hold and the advertised ⌥⇧D stop key now ends a running
meeting.

## Review answer (2026-12-23)

The command block above was updated to the PRD's stderr-preserving command: the dated copy
had kept the earlier `2>/dev/null` on the cargo and pytest legs while the PRD command and the
2026-12-20 history line said stderr was kept. Re-running the updated command on this tree
prints `10` with exit status `0`.
