# Northstar — meeting-secretary

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's ten end-to-end guarantees that hold: a window matches a meeting rule, both audio sources mix without clipping, a running stream yields contiguous overlapping chunks, a closed session writes audio and transcript to disk, an unclosed session survives a restart, a vault path must be an existing directory, a note renders front matter and citations, a meeting appends to the day's note, stopping keeps the partial transcript, and the tray and panel name the running meeting
- **Target:** 10

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list)" || printf 'meeting-secretary northstar: cargo test --list failed, so none of the seven rust legs ran\n' >&2; for t in meeting::tests::meeting_candidates_match_the_default_rules mixer::tests::mixer_keeps_both_sources_without_clipping meeting_session::tests::meeting_session_writes_audio_and_transcript meeting_session::tests::a_meeting_that_never_closed_is_still_there_after_a_restart settings::tests::vault_path_must_be_an_existing_directory meeting_recorder::tests::stopping_a_meeting_keeps_the_partial_transcript meeting_recorder::tests::a_running_meeting_names_itself_in_the_tray_and_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$t" >&2; fi; done; for p in tests/unit/test_meeting_chunker.py::test_emits_contiguous_chunks tests/unit/test_meeting_note.py::test_renders_front_matter_and_citations tests/unit/test_meeting_note.py::test_appends_to_existing_daily_note; do if out=$(uv run pytest -q "$p" --disable-warnings) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$p" >&2; fi; done; echo "$n"; test "$n" -eq 10
```

## Output

Re-run on 2026-12-23 on this tree:

```text
10
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited again after
`notice-a-meeting` and the Settings hotkey rebind (RFC-0011) landed on `stage`. Found: the
dismiss hotkey in Settings is rebindable and the shell registers the configured key, but every
meeting control still advertised the compile-time default `⌥⇧D` — the pill's Stop key, the tray
tooltip and the panel's recording-band button. After rebinding in Settings the user is told to
press a key that no longer stops the meeting, and the key that does stop it is never shown.

Closed test-first: `lib.rs` records the accelerator it actually registered in
`hotkeys::active_dismiss_hotkey`, the pill (`meeting_notice::pill_for_with_shortcut`), the tray
tooltip and `MeetingState::shortcut` read that live value, and the panel formats the shell's
`shortcut` into the keys a person reads (`⌥⇧M`, not the stale default `⌥⇧D`). The two new tests
failed before the change:

```text
  968 |         let pill = pill_for_with_shortcut(&recording, "Ctrl+Shift+M")
      |                    ^^^^^^^^^^^^^^^^^^^^^^ not found in this scope
error: could not compile `nova-shell` (lib test) due to 1 previous error
```

```text
    Error: expect(locator).toHaveAttribute(expected) failed
    Locator:  getByRole('button', { name: /Stop recording/ })
    Expected: "Stop recording · ⌥⇧M"
    Received: "Stop recording · ⌥⇧D"
  1 failed
```

and pass after it:

```text
test meeting_notice::tests::the_pill_names_the_registered_dismiss_shortcut ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 374 filtered out; finished in 0.00s
test meeting_recorder::tests::the_panel_reads_the_meeting_as_one_flat_object ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 374 filtered out; finished in 0.00s
```

```text
1 passed (4.0s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
140 passed, 10 warnings in 33.98s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 373 passed
GATE: PASS
```
