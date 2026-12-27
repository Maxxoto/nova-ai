# Northstar — honour-the-default-scope

- **Requirement:** `measure` job — the northstar was due a measurement (4 days since 2026-12-20).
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

Re-run on 2026-12-24 on this tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target (`6`), so the feature's user-visible path was audited as a
user would. The Default capture scope switch in Settings already saves, restores on reopen,
and rolls back with an alert when `set_settings` is rejected (the 2026-12-20 refinement, still
covered by `shell/ui/tests/settings-controls.spec.ts`).

The audit found the other control that decides what the `"fullscreen"` scope captures: the
**Displays → Use for full screen** picker (`fullscreen_display_id`, read by
`capture::capture_fullscreen` in the unboxed-ask path). It still used the shared optimistic
`setField`, which swallowed a rejected `set_settings` write: the picked display stayed pressed
while the shell kept the previous display, and the person saw no reason — the same lie about a
capture scope the PRD removed for the switch.

Red first — the new test failed because the rejected display stayed pressed and no alert
appeared:

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts -g "a rejected Full-screen capture picker"
  ✘  1 [chromium] › tests/settings-controls.spec.ts:1375:1 › a rejected Full-screen capture picker write puts the choice back and shows the reason
    Error: expect(locator).toHaveAttribute(expected) failed
    Locator:  getByRole('button', { name: 'Use for full screen' }).first()
    Expected: "true"
    Received: "false"
  1 failed
```

After the change (`commitFullscreenDisplay` in `SettingsWindow.tsx` tracks the shell-confirmed
display with a per-click write token, rolls the pressed display back and shows the shell's
reason in an alert beside the display list):

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts
  23 passed (5.6s)
```

## Verdict

PASS — measured `6` against target `6` on 2026-12-24; the audit found and fixed the
Full-screen capture display picker leaving a rejected display pressed with no message,
covered by the new Settings test.

Repository gate on the same tree:

```text
159 passed, 10 warnings in 28.03s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 409 passed
GATE: PASS
```

## Review follow-up (PR #281, finding 1)

Added `shell/ui/tests/settings-controls.spec.ts:1443` — accepts display 2, then rejects display
1 and asserts the picker rolls back to display 2. Proven red first by temporarily deleting the
success-path baseline update (`persistedDisplay.current = next`) in `commitFullscreenDisplay`
(the red run below predates the shared-mock refactor, so its locator printed line 1430; the test
now sits at line 1443):

```text
1 failed
tests/settings-controls.spec.ts:1430:1 › a rejected picker write after a confirmed pick rolls back to the confirmed display
Expected: "true"
Received: "false"
```

After restoring the code, the test passes:

```text
24 passed (5.8s)
```
