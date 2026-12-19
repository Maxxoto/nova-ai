# Northstar — write-the-answer-in-place

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's nine write-in-place guarantees that hold: the captured pid survives the ask, insertion targets it and not the frontmost app, the clipboard fallback restores the pasteboard, a selection is replaced only in its range, secure input refuses insertion, undo restores the replaced text, missing Accessibility makes Copy the primary action, an insertion records its capture target and method, and insertion never activates the panel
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

PASS — measured `9` against target `9` on 2026-12-20.

## Refinement check (user-visible path)

At target, the run audited the panel's finished-answer path against R5 and R6. Two gaps made
the shipped controls dishonest:

- R5 says a refused insertion is refused *and said so in the panel*, and R3/R4 return a
  `message()`, but the Tauri error was only the reason struct and `App.tsx` caught it with
  `console.warn` — the panel showed nothing, so clicking Insert in a password field (or with
  no focused field) was a silent no-op. The command errors now serialise `InsertFailure`
  (`{ reason, message }`) and the panel shows the shell's sentence in a `role="alert"` notice.
- R6's undo existed only behind a webview `keydown` for ⌘Z. The panel window never takes
  keyboard focus (the reason the ⌘⏎ chord was withdrawn on 2026-12-11), so the listener never
  fired and undo had no reachable control. A successful insertion now shows an **Undo** button
  beside the primary action; clicking it calls `undo_insertion` and surfaces a refusal.

The red/green test is `shell/ui/tests/panel-write.spec.ts`. Before the change both tests
failed at the missing alert / Undo button:

```text
Error: expect(locator).toContainText(expected) failed
  Locator: getByRole('alert')
  Expected substring: "A password field has the keyboard in the app that was captured (pid 4242), so Ruoxi did not write there."
  - element(s) not found

Error: expect(locator).toBeVisible() failed
  Locator: getByRole('button', { name: 'Undo' })
  - element(s) not found
2 failed
```

After the change:

```text
$ cd shell/ui && pnpm exec playwright test tests/panel-write.spec.ts
Running 2 tests using 2 workers

  ✓  1 [chromium] › tests/panel-write.spec.ts:108:1 › a refused insertion says why in the panel instead of failing silently (528ms)
  ✓  2 [chromium] › tests/panel-write.spec.ts:129:1 › a successful insertion offers Undo, which calls the shell and reports a refusal (553ms)

  2 passed (4.5s)
```

The new Rust wire test passes beside the nine guarantees:

```text
test insert::tests::a_refusal_reaches_the_panel_with_its_sentence ... ok
```

## Gate

```text
130 passed, 10 warnings in 23.51s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 353 passed
GATE: PASS
```
