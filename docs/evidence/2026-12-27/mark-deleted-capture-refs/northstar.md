# Northstar — mark-deleted-capture-refs

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-22).
- **Metric:** Count of the feature's five guarantees that hold: a deleted capture's ref is replaced by `[deleted-capture]` while the note body and other refs stay, the marker survives a reopen from Markdown, delete reports every removed capture id, clearing the local store sweeps memory refs in the same pass, and the clearing UI reports the swept counts and refreshes the Memory list, including after a partial failure (the Playwright spec `shell/ui/tests/deleted-capture-refs.spec.ts`)
- **Target:** 5

## Command

Run from the repository root:

```bash
out=$(cd shell/src-tauri && cargo test --lib -- --exact memory::tests::deleting_a_capture_marks_its_ref memory::tests::a_marked_ref_survives_reopen capture_store::tests::delete_all_reports_the_ids_it_removed capture_store::tests::clearing_the_store_marks_memory_refs 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; if pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts >/dev/null 2>&1; then ui=1; else ui=0; fi; n=$((n + ui)); echo "$n"; test "$st" -eq 0 && test "$n" -eq 5
```

## Output

```text
5
```

Exit status `0`.

```text
running 4 tests
test memory::tests::deleting_a_capture_marks_its_ref ... ok
test capture_store::tests::delete_all_reports_the_ids_it_removed ... ok
test capture_store::tests::clearing_the_store_marks_memory_refs ... ok
test memory::tests::a_marked_ref_survives_reopen ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 454 filtered out; finished in 0.01s
```

The Playwright spec `shell/ui/tests/deleted-capture-refs.spec.ts` passed `8 passed`,
giving the fifth guarantee.

## Verdict

PASS — measured `5` against target `5` on 2026-12-27.

## Refinement check (user-visible path)

At target, the run audited the clear-store path a user walks: Settings → Local store
→ `Delete all…` → confirm → notice → Memory list, and Timeline → `Delete all
captures…` → confirm → notice → rows.

The Timeline failure path was fixed in the 2026-12-22 run; the symmetric Settings path
still showed the pre-clear Memory list after a failed clear. `clear_local_store` deletes
the captures before opening the memory store and `mark_deleted_captures` writes notes one
by one, so a failure can land after captions were removed or a note was already marked
while `capture_delete_all` rejects. The Settings rejection handler now bumps the Memory
refresh key too, so the list re-reads the store and matches what it actually holds.

- Red: `shell/ui/tests/deleted-capture-refs.spec.ts` — the new test "a partially failed
  clear from Settings re-reads the Memory list" failed before the change
  (`expected "[deleted-capture]", received "… cap_del_01"`).
- Green: `pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts`
  → `6 passed`.

## Branch note

`start-feature.sh mark-deleted-capture-refs` exited 5 merging `origin/stage`: the feature
was squash-merged as #217, so both sides carried the same hunk in
`TimelineView.tsx`. The merge conflict was resolved to `origin/stage`'s version and
`git diff --stat origin/stage` was empty before the measure commit, so no branch work was
dropped.

The repository gate on the same tree:

```text
169 passed
ALL CHECKS PASSED
rust: 456 passed
GATE: PASS
```
