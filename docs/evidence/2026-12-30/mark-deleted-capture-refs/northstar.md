# Northstar — mark-deleted-capture-refs

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-27).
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

PASS — measured `5` against target `5` on 2026-12-30.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the Timeline and Settings
"Delete all" flows, the Memory list refresh, the tray forget line, and the single-capture
delete in the capture viewer. The viewer's delete calls `capture_delete`, which removes the
capture and then sweeps memory refs; on a failure after the row is gone it rejected and the
viewer printed "Could not delete that capture. Nothing was removed." while the capture was
already deleted and its note still named it.

The viewer now hands a rejection to the Timeline, which closes the dialog, re-reads the
store (rows and stats) and says what is actually known: "Could not delete that capture. The
delete may be incomplete." — the same honesty the clear flow already uses for partial
failure.

- Red: the new test in `shell/ui/tests/deleted-capture-refs.spec.ts` failed before the change:

```bash
pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts -g "failed single-capture delete"
```

```text
Error: expect(locator).toContainText(expected) failed
  Locator: getByRole('status')
  Expected substring: "The delete may be incomplete."
  Received string:    "Could not delete that capture. Nothing was removed."

1 failed
```

- Green:

```bash
pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts
```

```text
9 passed (4.7s)
```

## Repository gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
174 passed, 10 warnings in 33.34s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
