# Northstar — live-companion

- **Requirement:** measure job — the northstar was last measured 2026-12-20 and was due again.
- **Metric:** Count of the feature's seven shipped guarantees that hold: the shell keeps a bounded ring buffer of the frontmost window's frames, an ask with no capture is answered from that buffer with the window and seconds it used, pause and the off-list stop it while the tray shows it, low power or a sleeping display stops it and waking resumes over what it held, nothing is remembered unless saved and saving records the frames used, the panel's context row names live context, and the shipped screenshot exists.
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'live-companion northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; p(){ out=$(uv run pytest -q "$1" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '1 passed'; }; if t live_context::tests::ring_buffer_drops_the_oldest_frame; then n=$((n+1)); else printf 'live-companion northstar leg failed: ring buffer\n' >&2; fi; if p tests/unit/test_live_context.py::test_answers_from_the_buffer_with_its_source; then n=$((n+1)); else printf 'live-companion northstar leg failed: answer from buffer\n' >&2; fi; if t live_context::tests::live_context_respects_pause_and_the_off_list; then n=$((n+1)); else printf 'live-companion northstar leg failed: pause and off-list\n' >&2; fi; if t live_context::tests::live_context_stops_under_low_power; then n=$((n+1)); else printf 'live-companion northstar leg failed: low power\n' >&2; fi; if p tests/unit/test_live_context.py::test_nothing_is_remembered_unless_asked; then n=$((n+1)); else printf 'live-companion northstar leg failed: nothing remembered\n' >&2; fi; if t panel::tests::panel_context_row_names_live_context; then n=$((n+1)); else printf 'live-companion northstar leg failed: context row\n' >&2; fi; if test -s docs/evidence/2026-12-10/live-companion/ui-live-context.png; then n=$((n+1)); else printf 'live-companion northstar leg failed: ui-live-context.png\n' >&2; fi; echo "$n"; test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-23.

The at-target audit of the Settings controls found the Window picker persisted
and restored its value but did not reach the running buffer: `LiveContext::retune`
re-read `enabled`, `pause_captures` and `off_list` each pump turn, while
`window_ms` stayed at its start value, so shortening the window in Settings kept
the old length in memory until a relaunch. `retune` now adopts the saved window
and drops the frames that no longer fit, oldest first. The new Rust test was red
before the change:

```text
running 1 test
test live_context::tests::moving_the_window_in_settings_bound_takes_effect_without_a_relaunch ... FAILED

thread 'live_context::tests::moving_the_window_in_settings_bound_takes_effect_without_a_relaunch' panicked at src/live_context.rs:779:9:
assertion `left == right` failed
  left: 60000
 right: 15000

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 377 filtered out
```

and green after it:

```text
running 1 test
test live_context::tests::moving_the_window_in_settings_bound_takes_effect_without_a_relaunch ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 377 filtered out
```

Re-measured after the change: the northstar command printed `7` and exited 0.

The repository gate on the same tree:

```text
140 passed, 10 warnings in 35.77s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 376 passed
GATE: PASS
```
