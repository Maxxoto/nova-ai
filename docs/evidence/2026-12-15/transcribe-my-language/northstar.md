# Northstar — transcribe-my-language

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's six guarantees that hold: the model row reports the languages it serves, `stt_language` round-trips and rejects an unknown value, Parakeet refuses a language it cannot serve, the setting reaches the Whisper params, a meeting note records the language it was read in, and the language row screenshot exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'transcribe-my-language northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::the_model_row_reports_its_languages settings::tests::stt_language_round_trips_and_rejects_unknown voice::tests::parakeet_refuses_a_language_it_cannot_serve voice::tests::the_setting_reaches_the_whisper_params; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: %s\n' "$t" >&2; fi; done; if out=$(uv run pytest -q tests/unit/test_meeting_note.py::test_the_note_records_its_language --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: tests/unit/test_meeting_note.py::test_the_note_records_its_language\n' >&2; fi; if test -s docs/evidence/2026-12-10/transcribe-my-language/ui-language-row.png; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-15.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 21.58s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
