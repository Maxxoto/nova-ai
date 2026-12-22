# Northstar — live-companion

- **Requirement:** measure job — the northstar was last measured 2026-12-15 and was due again.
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

PASS — measured `7` against target `7` on 2026-12-20.

The at-target audit of the feature's user-visible Settings path found one gap:
`shell/src-tauri/src/lib.rs:185` says the live-context pump is off "until the
person turns the switch on in Settings", and `settings.rs` persists
`live_context.enabled`, `window_secs` and `off_list`, but Settings had no
live-context controls at all — turning the feature on, picking its window or
naming an app to never watch meant hand-editing `settings.json`. Settings now
draws the saved switch and window, saves the off-list through `set_settings`,
and restores all three on reopen. The new test was red before the change:

```text
[chromium] › tests/settings-controls.spec.ts › Live context settings turn it on, pick the window and save the off-list
Error: expect(locator).toBeVisible() failed
Locator: getByRole('switch', { name: 'Live context' })
Expected: visible
Timeout: 5000ms
Error: element(s) not found
```

and green after it, with the rest of the Settings controls spec:

```text
Running 7 tests using 5 workers

  7 passed (4.7s)
```

The repository gate on the same tree:

```text
132 passed, 10 warnings in 22.84s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```
