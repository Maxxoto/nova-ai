# Northstar — offer-whisper-large-v3-turbo

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's six guarantees that hold: the catalogue carries `whisper-large-v3-turbo-q5` with its file, size and languages, the Models screen states its download and resident cost without marking it selected by default, an empty `stt.model` still resolves `whisper-base-q5`, a selected row resolves `ggml-large-v3-turbo-q5_0.bin` or refuses when absent, the reference-Mac cost measurement exists, and the Settings → Models screenshot shows all four rows
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'offer-whisper-large-v3-turbo northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::catalog_carries_the_large_turbo_row models::tests::large_turbo_row_states_its_cost voice::model_tests::empty_selection_still_resolves_the_base_model voice::model_tests::resolve_model_path_finds_the_large_turbo_file; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md\n' >&2; fi; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6
```

## Output

Re-run on 2026-12-20 on this tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. Picking the 574 MB `Whisper large-v3-turbo` row in Settings → Models and
pressing **Download** starts `stt_download`, whose failures arrive as a `model:error`
event carrying the shell's own sentence. `useModelSetup` dropped that sentence on the
floor: `shell/src-tauri/src/models.rs:356` emitted `message`, and
`shell/ui/src/components/models/ModelRows.tsx` only cleared the progress row and reset
the picker. A failed download — a network unreachable, or a `sha256 mismatch … discarded`
from `accept_download` — left the person with no explanation and no hint to retry.

Closed test-first: `useModelSetup` now keeps a `modelError` string set from
`model:error`'s `message` (with a generic fallback when the message is empty), clears it
on the next download and on `model:done`, and `ModelsSection` / `ModelsStep` render it in
a `role="alert"` line beside the model rows. The new
`shell/ui/tests/model-download-error.spec.ts` drives the shipping Settings window through
the real invoke/event boundary: select the large row, click Download, emit `model:error`,
and require the message on screen.

- Red (before the change): `pnpm --dir shell/ui exec playwright test tests/model-download-error.spec.ts`
  fails with `Locator: getByRole('alert')`, `Expected substring: "network unreachable"`,
  `Error: element(s) not found` (`1 failed`).
- Green (after): the same command prints `1 passed (4.1s)`, and the neighbouring
  `tests/settings-controls.spec.ts` still prints `3 passed (4.4s)`.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
130 passed, 10 warnings in 22.80s
ALL CHECKS PASSED
rust: 355 passed
GATE: PASS
```

Verdict: PASS — 6/6 guarantees hold and a failed speech-model download now tells the
person why.
