# Northstar — capture-system-audio

**Measured:** 2026-12-23 (WIB)
**Metric:** Count of the feature's five shipped guarantees that hold (R1–R4 gates and the shipped screenshot).
**Target:** 5
**Value:** 5

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'capture-system-audio northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in system_audio::tests::tap_shape_is_mono_sixteen_kilohertz_and_excludes_us meeting_audio::tests::meeting_timeline_carries_both_sides meeting_capture::tests::meeting_without_the_tap_records_the_microphone_and_says_so meeting_capture::tests::stopping_a_meeting_releases_the_tap; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: ui-system-audio.png\n' >&2; fi; echo "$n"; test "$n" -eq 5
```

## Output

```
5
```

Exit 0 — the value is 5, at target 5.

## User-visible path audit (measure, at target)

Re-audited the feature's surfaces: the Settings → Access rows (`Grant` / `Revoke` opens
`open_privacy_pane` for the matching pane, and `tauri://focus` re-reads `permissions_status`),
the panel recording band (renders the shell's sources and stops through `meeting_stop`), and
the meeting audio forwarder. The Settings controls are wired end to end; no dead placeholder
remains.

One friction remained on the live band: a meeting whose tap opened but then went quiet (or came
back) updated `MeetingSources` in the shell through the forwarder, but did not emit
`meeting:state`. The panel therefore kept claiming "Microphone + call audio" (or the reverse)
for up to its five-second poll, even though every start and stop already emitted the event.

Fixed test-first in `shell/src-tauri/src/meeting_capture.rs`: `report_source_transition` now
reports a change once, and the forwarder updates the recorder, then emits `meeting:state`
through the app handle `meeting_start_with_rule` passes to `start_notifying`, so the panel
redraws immediately. A steady state stays quiet.

Red before the helper existed (the new test could not compile):

```
$ cd shell/src-tauri && cargo test --lib a_source_transition_notifies_once_and_a_steady_state_is_quiet
error[E0425]: cannot find function `report_source_transition` in this scope
```

Green on this tree:

```
$ cd shell/src-tauri && cargo test --lib a_source_transition_notifies_once_and_a_steady_state_is_quiet
running 1 test
test meeting_capture::tests::a_source_transition_notifies_once_and_a_steady_state_is_quiet ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 378 filtered out; finished in 0.00s
```

The 378 filtered tests plus this one are 379 listed; two of the crate's lib tests are
`#[ignore]`d, so the repository gate reports `rust: 377 passed` on the same tree.

## Repository gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```
142 passed, 10 warnings in 22.78s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 377 passed
GATE: PASS
```

Verdict: PASS — northstar 5/5, measured; a mid-meeting source change now reaches the open
panel immediately instead of waiting for the five-second poll.
