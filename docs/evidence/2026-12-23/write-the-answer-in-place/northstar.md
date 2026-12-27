# Northstar — write-the-answer-in-place

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-20).
- **Metric:** Count of the feature's nine write-in-place guarantees that hold: the captured pid survives to the ask, insertion targets it and not the frontmost app, the clipboard fallback restores the pasteboard, a selection is replaced only in its range, secure input refuses insertion, undo restores the replaced text, missing Accessibility makes Copy the primary action, an insertion records its capture target and method, and insertion never activates the panel
- **Target:** 9

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::target_pid_survives_the_capture_record insert::tests::insert_targets_the_captured_pid_not_the_frontmost_app insert::tests::insert_falls_back_to_clipboard_and_restores_it insert::tests::transform_replaces_the_selected_range_only insert::tests::insertion_refuses_secure_input insert::tests::undo_restores_the_replaced_text insert::tests::without_accessibility_the_primary_action_is_copy insert::tests::insertion_records_capture_target_and_method insert::tests::insertion_does_not_activate_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; echo "$n"; test "$n" -eq 9
```

## Output

```text
9
```

Exit status `0`.

## Verdict

PASS — re-measured `9` against target `9` on 2026-12-23.

## Refinement check (user-visible path)

At target, the run audited the panel's completed-answer surface: the primary
Insert/Copy action, the Accessibility trust chip, Undo, Save memory and Read
aloud. The controls were wired, but the Copy path R7 makes primary without
Accessibility was dishonest on failure: `ResultPanel` set the `Copied` label
before the shell answered, and `App.tsx` caught `copy_answer`'s rejection with
`console.warn`, so a failed pasteboard write showed `Copied` and said nothing.

- UI: `ResultPanel` now waits for the copy promise and shows a refusal in its
  `role="alert"` notice on failure, and only shows `Copied` once the write
  resolves; `App.tsx` returns the `copy_answer` promise so the rejection reaches
  the panel. A new answer also clears the previous `Copied` state and timer.
- Red: `pnpm --dir shell/ui exec playwright test tests/panel-write.spec.ts` —
  the new test `a refused copy says why in the panel instead of claiming Copied`
  failed at `expect(getByRole('alert')).toContainText(...)`: element(s) not found.
- Green: `pnpm --dir shell/ui exec playwright test tests/panel-write.spec.ts`
  → `5 passed`.

## Gate

```text
140 passed, 10 warnings in 31.07s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 370 passed
GATE: PASS
```
