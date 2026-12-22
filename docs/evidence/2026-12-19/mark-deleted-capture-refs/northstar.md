# Northstar — mark-deleted-capture-refs

- **Requirement:** `measure` job — the northstar was due a measurement (4 days since 2026-12-15).
- **Metric:** Count of the feature's four guarantees that hold: a deleted capture's ref is replaced by `[deleted-capture]` while the note body and other refs stay, the marker survives a reopen from Markdown, delete reports every removed capture id, and clearing the local store sweeps memory refs in the same pass
- **Target:** 4

## Command

Run from the repository root:

```bash
out=$(cd shell/src-tauri && cargo test --lib -- --exact memory::tests::deleting_a_capture_marks_its_ref memory::tests::a_marked_ref_survives_reopen capture_store::tests::delete_all_reports_the_ids_it_removed capture_store::tests::clearing_the_store_marks_memory_refs 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

```text
running 4 tests
test memory::tests::deleting_a_capture_marks_its_ref ... ok
test capture_store::tests::delete_all_reports_the_ids_it_removed ... ok
test capture_store::tests::clearing_the_store_marks_memory_refs ... ok
test memory::tests::a_marked_ref_survives_reopen ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 347 filtered out; finished in 0.01s
```

## Verdict

PASS — measured `4` against target `4` on 2026-12-19.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path — the Settings `Delete all…`
control, the Timeline clear flow and the Memory list that prints `source_refs`. Two gaps
were real:

- Settings `handleDeleteAll` dropped the confirmation and refetched stats with no notice at
  all: a failed clear looked exactly like a successful one, and
  `capture_delete_all` discarded its `ClearedStore` report so neither window could say how
  many notes were marked.
- The Memory section mounted beside the Delete control never re-read `memory_list` after a
  clear, so the user who just cleared the store still saw the deleted capture's `cap_…`
  id under a note in the same Settings window.

The command now returns `ClearedStore` (with `Serialize` on the report), the Settings and
Timeline notices say how many captures went and how many notes were marked (matching the
tray's wording), and the Memory list refreshes in place after a successful clear.

- Red: `shell/ui/tests/deleted-capture-refs.spec.ts` failed before the change — no
  `status`/`alert` notice in `#privacy`, and the Memory section still showed `cap_del_01`
  (`3 failed`; verified again on 2026-12-20 with the expanded 4-test spec: `4 failed`).
- Green: `pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts`
  (`4 passed`, including the legacy-payload fallback case), plus
  `tests/zoom.spec.ts e2e/timeline.spec.ts e2e/store-policy.spec.ts`
  (`21 passed` including the original three new tests).

The repository gate on the same tree:

```text
129 passed
ALL CHECKS PASSED
rust: 350 passed
GATE: PASS
```

## Review response (2026-12-20)

- `clear_local_store` deletes captures before opening the memory store, so a failure can be
  partial: both surfaces now share `CLEAR_FAILED_NOTICE` ("the clear may be incomplete")
  instead of claiming nothing was removed.
- `capture_store::tests::cleared_store_wire_shape_keeps_the_fields_the_ui_reads` pins the
  serialized `captures.capture_ids`, `captures.removed` and `marked_memory` field names.
- The Playwright spec now covers a shell that returns no sweep report (generic fallback),
  and the TS parser's `captures` count was renamed `removedCaptures` to stop colliding with
  the Rust `DeletedCaptures` struct name.
