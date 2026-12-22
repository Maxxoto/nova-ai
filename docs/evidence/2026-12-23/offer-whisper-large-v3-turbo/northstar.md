# Northstar — offer-whisper-large-v3-turbo

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's six guarantees that hold: the catalogue carries `whisper-large-v3-turbo-q5` with its file, size and languages, the Models screen states its download and resident cost without marking it selected by default, an empty `stt.model` still resolves `whisper-base-q5`, a selected row resolves `ggml-large-v3-turbo-q5_0.bin` or refuses when absent, the reference-Mac cost measurement exists, and the Settings → Models screenshot shows all four rows
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'offer-whisper-large-v3-turbo northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::catalog_carries_the_large_turbo_row models::tests::large_turbo_row_states_its_cost voice::model_tests::empty_selection_still_resolves_the_base_model voice::model_tests::resolve_model_path_finds_the_large_turbo_file; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md\n' >&2; fi; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6
```

## Output

Re-run on 2026-12-23 on the synced `stage` tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. Picking the 574 MB `Whisper large-v3-turbo` row in Settings → Models and
pressing **Download** failed with `model:error` (`network unreachable`, or a checksum
refusal from `accept_download`). The alert explained the failure, but the handler also
called `setSttChoice(null)`: the picker snapped back to the already-selected Whisper Base
row and the **Download** button disappeared, so retrying a 574 MB download meant finding
the row in the list again. A rejected `stt_download` invoke was worse — `startSttDownload`
swallowed the rejection with `.catch(() => setSttDownload(null))`, so the progress row
vanished with no explanation at all.

Closed test-first: a failed download now keeps the chosen row and its **Download** button
for a one-click retry, and a rejected `stt_download` invoke surfaces the shell's reason in
the same `role="alert"` line (`Download failed — …`). Two new tests in
`shell/ui/tests/model-download-error.spec.ts` drive the shipping Settings window through
the real invoke/event boundary.

- Red (before the change): `pnpm --dir shell/ui exec playwright test tests/model-download-error.spec.ts`
  ran `2 failed, 3 passed` — the picker no longer had value `whisper-large-v3-turbo-q5`
  after `model:error` (`toHaveValue` failed), and the refused invoke left no
  `role="alert"` element carrying `disk is full`.
- Green (after): the same command prints `5 passed (4.4s)`.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
140 passed, 10 warnings in 31.93s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 372 passed
GATE: PASS
```

Verdict: PASS — 6/6 guarantees hold, and a failed download now stays retryable and says why.
