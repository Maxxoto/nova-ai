# Northstar — honour-the-default-scope

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-15).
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

Re-run on 2026-12-20 on this tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target (`6`), so the feature's user-visible path was audited as a
user would. The Default capture scope switch in Settings is the only control for this feature.
Changing it used the shared optimistic `setField`, which swallowed a rejected `set_settings`
write: the segmented control showed the new scope while the shell kept the old one, and the
person saw no reason — the same kind of lie about the scope that the PRD removed.

Red first — the new test failed because the switch stayed on the rejected value and no alert
appeared:

```text
$ cd shell/ui && pnpm exec playwright test tests/settings-controls.spec.ts --reporter=list
  ✘  8 [chromium] › tests/settings-controls.spec.ts:489:1 › a rejected Default capture scope write puts the switch back and shows the reason
    Error: expect(locator).toHaveAttribute(expected) failed
    Locator:  getByRole('group', { name: 'Default capture scope' }).getByRole('button', { name: 'Active window' })
    Expected: "true"
    Received: "false"
  1 failed
  7 passed (9.7s)
```

After the change (`commitDefaultScope` in `SettingsWindow.tsx` rolls the switch back and shows
the shell's reason in an alert; the two new tests in `tests/settings-controls.spec.ts` prove
both scopes save and restore on reopen and that a rejected write puts the switch back):

```text
$ cd shell/ui && pnpm exec playwright test tests/settings-controls.spec.ts --reporter=list
  8 passed (4.7s)
```

## Verdict

PASS — measured `6` against target `6` on 2026-12-20; the audit found and fixed the rejected
scope write leaving the switch claiming an unsaved scope, covered by the two new Settings tests.

Repository gate on the same tree:

```text
132 passed, 10 warnings in 22.45s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```
