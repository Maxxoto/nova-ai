# Northstar — mark-deleted-capture-refs

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-30).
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

## Verdict

PASS — measured `5` against target `5` on 2027-01-02.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the Timeline and Settings
"Delete all" flows, the single-capture delete in the capture viewer, and the Settings
Memory list beside them. The Memory list's Archive and Restore controls awaited
`memory_archive` / `memory_restore` without error handling, so a rejected command left
the row's button disabled forever and printed nothing. The user could no longer act on
the note and was not told it was unchanged.

Both controls now clear their busy state in `finally` and report
"Could not archive that note. It is unchanged." / "Could not restore that note. It is
unchanged." in an alert, keeping the row in place.

- Red: the new test in `shell/ui/tests/deleted-capture-refs.spec.ts` failed before the change:

```bash
pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts -g "failed Archive"
```

```text
Error: expect(locator).toContainText(expected) failed
  Locator: locator('#memory').getByRole('alert')
  Expected substring: "Could not archive that note. It is unchanged."
  Timeout: 5000ms
  Error: element(s) not found

1 failed
```

- Green:

```bash
pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts
```

```text
10 passed (4.6s)
```

## Repository gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
181 passed, 10 warnings in 34.61s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```
