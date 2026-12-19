# northstar — write-the-answer-in-place

- **Date:** 2026-12-15
- **Metric:** count of the write-in-place guarantees that hold (captured pid survives, insertion targets the captured pid, clipboard fallback restores the pasteboard, selection rewrite replaces only its range, secure input refuses insertion, undo restores the replaced text, missing Accessibility makes Copy primary, insertion records its capture target and method, insertion never activates the panel)
- **Target:** 9

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::target_pid_survives_the_capture_record insert::tests::insert_targets_the_captured_pid_not_the_frontmost_app insert::tests::insert_falls_back_to_clipboard_and_restores_it insert::tests::transform_replaces_the_selected_range_only insert::tests::insertion_refuses_secure_input insert::tests::undo_restores_the_replaced_text insert::tests::without_accessibility_the_primary_action_is_copy insert::tests::insertion_records_capture_target_and_method insert::tests::insertion_does_not_activate_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; echo "$n"; test "$n" -eq 9
```

## Output

```
9
```

Exit status: 0

## Verdict

PASS — measured `9` against the target `9`.
