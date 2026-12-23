# northstar — notice-the-trim-in-the-tray

- **Date:** 2026-12-15
- **Metric:** count of the trim-notice guarantees that hold (insert reports the trim, `trim` keeps its id report, the tray renders the trim in words, both capture routes rewrite the one `last_trim` item)
- **Target:** 4

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::an_insert_reports_what_its_trim_removed capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids tray::tests::the_last_trim_reads_in_words; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; lib=$(grep -c 'tray::note_trim' shell/src-tauri/src/lib.rs); ovl=$(grep -c 'tray::note_trim' shell/src-tauri/src/overlay.rs); tray=$(grep -c 'TRIM_ITEM_ID' shell/src-tauri/src/tray.rs); if [ "$lib" -eq 1 ] && [ "$ovl" -eq 1 ] && [ "$tray" -ge 1 ]; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 4
```

## Output

```
4
```

Exit status: 0

## Verdict

PASS — measured `4` against the target `4`.
