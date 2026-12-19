# Northstar — transcribe-my-language

- **Requirement:** measure job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's six guarantees that hold: the model row reports the languages it serves, `stt_language` round-trips and rejects an unknown value, Parakeet refuses a language it cannot serve, the setting reaches the Whisper params, a meeting note records the language it was read in, and the language row screenshot exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/transcribe-my-language.sh
```

The command lives in `scripts/northstar/transcribe-my-language.sh` (the same six legs;
the image leg checks the fresh `docs/evidence/2026-12-20/transcribe-my-language/ui-language-row.png`
captured below).

## Output

Re-run on 2026-12-20 on this tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target (`6`), so the feature's user-visible path was audited as
a user would. The Settings speech-to-text row rendered `stt_language` as a read-only
`Language: …` tag: there was no control anywhere in the window to choose `auto`, `en` or
`id`, so pinning a meeting to Indonesian still meant hand-editing `settings.json` even
though R1 stores the setting and R2/R3 enforce it.

The row now has a `Speech to text language` picker (`Detect automatically`, `English`,
`Indonesian`) whose choice is persisted through a real shell command,
`settings::stt_save_language`, which normalises through the closed `SttLanguage` set before
writing the profile. The choice is restored on reopen and the Parakeet refusal updates
from the picked language. The new behaviour is covered by the Playwright test
`the Speech to text language picker pins the language and restores it` in
`shell/ui/tests/settings-controls.spec.ts` and the Rust test
`settings::tests::stt_save_language_stores_only_the_closed_names`.

Red first — before the control existed, the test failed because the selector was absent:

```text
  1) [chromium] › tests/settings-controls.spec.ts:173:1 › the Speech to text language picker pins the language and restores it

    Error: expect(locator).toHaveValue(expected) failed

    Locator: getByLabel('Speech to text language')
    Expected: "auto"
    Timeout: 5000ms
    Error: element(s) not found
```

After the change:

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts
  4 passed (4.5s)

$ cd shell/src-tauri && cargo test --lib stt_save_language_stores_only_the_closed_names
test settings::tests::stt_save_language_stores_only_the_closed_names ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out; finished in 0.00s
```

The visible row (including the new language picker) was captured from the shipping UI with
the repo's own generator:

```bash
pnpm --dir shell/ui dev --port 5296
node shell/ui/scripts/capture-design-screens.mjs --only language \
  --out docs/evidence/2026-12-20/transcribe-my-language --base-url http://localhost:5296
```

```text
docs/evidence/2026-12-20/transcribe-my-language/ui-language-row.png (2418x1962)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
130 passed, 10 warnings in 23.15s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

Verdict: PASS — measured `6` against target `6` on 2026-12-20, and the Settings language row
now lets a person pin `auto` | `en` | `id` end to end instead of only displaying the setting.
