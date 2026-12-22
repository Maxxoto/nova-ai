# Northstar — mark-deleted-capture-refs

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-19).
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

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 361 filtered out; finished in 0.01s
```

## Verdict

PASS — measured `4` against target `4` on 2026-12-22.

## Refinement check (user-visible path)

At target, the run audited the clear-store path a user walks: Settings → Local store →
`Delete all…` → confirm → notice → Memory list refresh, and Timeline → `Delete all
captures…` → confirm → notice → rows. Both controls still work and report the swept
counts or the honest failure; no dead control was found.

One remaining friction was real: `clear_local_store` deletes captures before it opens the
memory store, so a failure after the delete can return Err with the captures already
gone. Settings re-read stats in that case, but Timeline only printed "The clear may be
incomplete." and kept showing the deleted rows as live captures until a manual reload.
The rejection handler now bumps `reloadKey` too, so the timeline re-reads the store and
the screen matches it.

- Red: `shell/ui/tests/deleted-capture-refs.spec.ts` — the new test "a failed clear from
  the Timeline re-reads the store instead of leaving deleted rows on screen" failed
  before the change (`expected cap_del_01 count 0, received 1`).
- Green: `pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts`
  → `5 passed`.

The repository gate on the same tree:

```text
140 passed
ALL CHECKS PASSED
rust: 363 passed
GATE: PASS
```

## Branch note

`start-feature.sh mark-deleted-capture-refs` exited 5 merging `origin/stage`: the feature
was squash-merged as #185, so both sides carried the same hunks. The two conflicting
files were resolved to `origin/stage`'s version and `git diff --stat origin/stage` was
empty before the measure commit, so no branch work was dropped.
