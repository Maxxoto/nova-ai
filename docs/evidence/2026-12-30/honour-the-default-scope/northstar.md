# Northstar — honour-the-default-scope

- **Requirement:** `measure` job — the northstar was due a measurement (6 days since 2026-12-24).
- **Metric:** Count of the feature's six shipped guarantees that hold: the switch names the
  capture to take, an unboxed ask carries the capture it took, the scope is read at ask time, a
  held capture is not recaptured, a refused capture still asks, and the shipped screenshot
  exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
(n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'honour-the-default-scope northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if t ask::tests::the_switch_names_the_capture_to_take; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: switch names the capture to take\n' >&2; fi; if t ask::tests::an_unboxed_ask_carries_the_capture_it_took; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: unboxed ask carries the capture it took\n' >&2; fi; if t ask::tests::the_scope_is_read_at_ask_time; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: scope read at ask time\n' >&2; fi; if t ask::tests::a_held_capture_is_not_recaptured; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: held capture not recaptured\n' >&2; fi; if t ask::tests::a_refused_capture_still_asks; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: refused capture still asks\n' >&2; fi; if test -s docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: ui-default-scope.png\n' >&2; fi; echo "$n"; test "$n" -eq 6)
```

## Output

Re-run on 2026-12-30 on this tree:

```text
6
```

Exit status `0`.

## Usability audit

The northstar was already at target (`6`), so the feature's user-visible path was audited as a
user would.

- Settings → Displays → **Default capture scope**: saves via `set_settings` through
  `commitDefaultScope`, restores on reopen, and rolls back with an alert on a rejected write.
- Settings → Displays → **Use for full screen** (the display the Whole screen scope captures):
  saves through `commitFullscreenDisplay`, rolls back to the shell-confirmed display and shows
  the shell's reason on a rejected write.
- The shell side reads `default_scope` from `settings.rs` at ask time in both push-to-talk
  routes (`run_ptt_transcription` and `ask::finish_ask` → `unboxed_ask_for`), plans through
  `ask::unboxed_capture`, takes the capture through `capture_window`/`capture_fullscreen`,
  stores it under the retention policy, and emits `panel:capture` so the panel's context row
  names the scope and pixel size.

The Settings control suite was re-run on this tree:

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts
  25 passed (6.0s)
```

No dead control or remaining friction was found in the feature's path.

## Verdict

PASS — measured `6` against target `6` on 2026-12-30; the audit found no new gap.
