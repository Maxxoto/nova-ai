# Northstar — transcribe-my-language

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's six guarantees that hold: the model row reports the languages it serves, `stt_language` round-trips and rejects an unknown value, Parakeet refuses a language it cannot serve, the setting reaches the Whisper params, a meeting note records the language it was read in, and the language row screenshot exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/transcribe-my-language.sh
```

## Output

Re-run on 2026-12-23 on this tree:

```text
6
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target (`6`), so the feature's user-visible path was audited as
a user would. The Parakeet refusal sentence (R3, shown both by the shell and beside the
Settings voice row) ended with "Pick a Whisper model in Settings → Voice input, or set the
language to English." The Settings window has no "Voice input" section — the speech models
and language picker live in **Settings → Models** — so the refusal sent a person to a place
they cannot find. The no-voice-model refusal carried the same stale pointer.

The refusal now names `Settings → Models` in `shell/src-tauri/src/voice.rs` and the
Settings mirror in `shell/ui/src/components/models/ModelRows.tsx`. The Rust refusal test
asserts the pointer names the real section and the UI test asserts the refusal renders it,
red first:

```text
$ cd shell/src-tauri && cargo test --lib voice::tests::parakeet_refuses_a_language_it_cannot_serve
test voice::tests::parakeet_refuses_a_language_it_cannot_serve ... FAILED
panicked at src/voice.rs:811:9:
the pointer names the Settings section that actually exists:
Parakeet 0.6B cannot transcribe Indonesian: it serves English only. Pick a Whisper model in Settings → Voice input, or set the language to English.

$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts -g "the Speech to text language picker pins the language and restores it"
  1) [chromium] › tests/settings-controls.spec.ts:230:1 › the Speech to text language picker pins the language and restores it
    Error: expect(locator).toBeVisible() failed
    Locator: getByText(/Pick a Whisper model in Settings → Models/)
    Error: element(s) not found
```

After the change:

```text
$ cd shell/src-tauri && cargo test --lib voice::tests::parakeet_refuses_a_language_it_cannot_serve
test voice::tests::parakeet_refuses_a_language_it_cannot_serve ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 373 filtered out; finished in 0.00s

$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts -g "the Speech to text language picker pins the language and restores it"
  1 passed (4.2s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
140 passed, 10 warnings in 42.17s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 372 passed
GATE: PASS
```

Verdict: PASS — measured `6` against target `6` on 2026-12-23, and the refusal now points
at the Settings section that actually exists.

## Review pass

The review of PR #231 found the image leg pinned to the 2026-12-20 capture, so a
measurement after the refusal sentence change would certify a stale picture. Recaptured the
row from the shipping UI into this directory and changed the northstar image leg to follow
the newest `docs/evidence/*/transcribe-my-language/ui-language-row.png` capture:

```bash
node shell/ui/scripts/capture-design-screens.mjs --only language \
  --out docs/evidence/2026-12-23/transcribe-my-language --base-url http://localhost:5299
```

```text
docs/evidence/2026-12-23/transcribe-my-language/ui-language-row.png (2418x1958)
```

The same pass made `stt_save_language` refuse an unknown value with an error instead of
silently storing `auto`, changed the overwrite test to start from `en` before the unknown
value, and made the refused-write UI mock reject with a plain string like a
`Result<(), String>` command does.

```text
$ cd shell/src-tauri && cargo test --lib stt_save_language_stores_only_the_closed_names
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 377 filtered out; finished in 0.00s

$ cd shell/src-tauri && cargo test --lib voice::tests::parakeet_refuses_a_language_it_cannot_serve
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 377 filtered out; finished in 0.00s

$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts -g "language"
3 passed (4.4s)

$ bash scripts/northstar/transcribe-my-language.sh
6
$ echo $?
0
```

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
142 passed, 10 warnings in 41.12s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 376 passed
GATE: PASS
```
