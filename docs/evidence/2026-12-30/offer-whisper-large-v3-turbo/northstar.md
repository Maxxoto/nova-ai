# Northstar — offer-whisper-large-v3-turbo

- **Requirement:** `measure` job — the northstar was due a measurement (7 days since 2026-12-23).
- **Metric:** Count of the feature's six guarantees that hold: the catalogue carries `whisper-large-v3-turbo-q5` with its file, size and languages, the Models screen states its download and resident cost without marking it selected by default, an empty `stt.model` still resolves `whisper-base-q5`, a selected row resolves `ggml-large-v3-turbo-q5_0.bin` or refuses when absent, the reference-Mac cost measurement exists, and the Settings → Models screenshot shows all four rows.
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'offer-whisper-large-v3-turbo northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::catalog_carries_the_large_turbo_row models::tests::large_turbo_row_states_its_cost voice::model_tests::empty_selection_still_resolves_the_base_model voice::model_tests::resolve_model_path_finds_the_large_turbo_file; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md\n' >&2; fi; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6
```

## Output

Re-run on 2026-12-30 on this tree (branch synced to current `origin/stage`):

```text
6
```

Exit status `0`.

## Usability audit

The northstar is at target (`6`), so the feature's user-visible path in Settings → Models
was audited as a user would. The catalogue row selects and downloads the 574 MB model,
states its download and resident cost, defaults to `whisper-base-q5`, and its Remove and
retry paths are wired. One friction was found: a refused `stt_select` (picking a row the
shell will not store, or selecting after a download) left the picker showing the refused
row with no message. The new test failed before the change:

```text
$ pnpm --dir shell/ui exec playwright test tests/model-download-error.spec.ts -g "refused model selection"
  1) … a refused model selection shows why and returns to the stored row
     Error: expect(locator).toContainText(expected) failed
     Locator: getByRole('alert')
     Expected substring: "Couldn't select the model — the settings file is read-only"
     Error: element(s) not found
```

After the change the selection helper clears its own error, reverts to the shell's stored
row and surfaces the reason in the existing alert; the whole spec is green:

```text
$ pnpm --dir shell/ui exec playwright test tests/model-download-error.spec.ts
Running 9 tests using 5 workers
  ✓  1 [chromium] › tests/model-download-error.spec.ts:246:1 › a refused model selection shows why and returns to the stored row (587ms)
  ✓  2 [chromium] › tests/model-download-error.spec.ts:138:1 › a failed speech model download says why instead of vanishing (541ms)
  ✓  3 [chromium] › tests/model-download-error.spec.ts:216:1 › a success on one model does not clear another model's failure (621ms)
  ✓  4 [chromium] › tests/model-download-error.spec.ts:264:1 › a measured RAM cost does not imply a slow CPU claim (389ms)
  ✓  5 [chromium] › tests/model-download-error.spec.ts:165:1 › cancelling a download is not reported as a failure (630ms)
  ✓  6 [chromium] › tests/model-download-error.spec.ts:277:1 › a failed download keeps the chosen row so Download retries in one click (422ms)
  ✓  7 [chromium] › tests/model-download-error.spec.ts:308:1 › a download the shell refuses says why and stays retryable (297ms)
  ✓  8 [chromium] › tests/model-download-error.spec.ts:323:1 › a downloaded speech model can be removed and downloaded again from Settings (301ms)
  ✓  9 [chromium] › tests/model-download-error.spec.ts:359:1 › a refused speech model removal says why and keeps the Remove action (265ms)
  9 passed (5.2s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
176 passed, 10 warnings in 36.13s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```

Verdict: PASS — measured `6` against target `6` on 2026-12-30; the Settings → Models
selection failure path was fixed test-first and the gate is green.
