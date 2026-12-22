# Northstar — kokoro-one-voice

- **Requirement:** measure job — the northstar was last measured 2026-12-15 and was due again.
- **Metric:** Count of the feature's seven shipped guarantees that hold: one engine with no `say` path or legacy voice commands, a legacy `engine`/macOS-voice profile migrates, the chosen device resolves and names the provider it got, flash-attention policy resolves before a session, invalid enums reset on load, ten described English voices sit behind the language/device/flash rows, and the shipped voice-row screenshot exists.
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'kokoro-one-voice northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if ! grep -rq 'Command::new("say")' shell/src-tauri/src shell/src-tauri/examples && ! grep -rqE 'tts_list_voices|tts_test_voice' shell/src-tauri/src shell/src-tauri/examples && t settings::tests::a_legacy_tts_engine_key_is_dropped_on_load; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: one engine\n' >&2; fi; if t settings::tests::normalize::a_system_engine_and_a_macos_voice_are_migrated; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: legacy migration\n' >&2; fi; if t tts_backend::tests::the_setting_resolves_to_the_device_it_names && t tts_backend::tests::the_load_line_names_the_backend_and_the_provider_it_got && t tts_backend::tests::the_vendored_engine_names_coreml_and_accepts_metal; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: chosen device\n' >&2; fi; if t tts_backend::tests::the_flash_setting_resolves_to_the_policy_it_names && t tts_backend::tests::the_policy_is_the_variable_onnxruntime_reads_before_a_session; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: flash attention policy\n' >&2; fi; if t settings::tests::normalize_resets_invalid_enums_and_keeps_valid; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: invalid enum reset\n' >&2; fi; if t tts_voice::tests::catalogue_is_ten_voices_five_female_five_male && t tts_voice::tests::every_catalogue_voice_exists_in_the_shipped_pack && t tts_voice::tests::hidden_engine_voice_cannot_reach_the_picker && t tts_voice::tests::unknown_language_reads_as_english && grep -qF 'Voice language' shell/ui/src/components/models/ModelRows.tsx && grep -qF 'Voice device' shell/ui/src/components/models/ModelRows.tsx && grep -qF 'Flash attention' shell/ui/src/components/models/ModelRows.tsx; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: ten described voices\n' >&2; fi; if test -s docs/evidence/2026-12-11/kokoro-one-voice/ui-voice-row.png; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: ui-voice-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-20.

The at-target audit of the feature's user-visible Settings path found one gap:
a fresh profile stores `tts.voice = ""` and the shell speaks the language default
(`af_heart`), but the Settings voice picker showed a disabled `Choose a voice`
placeholder and hid the `Test` button until a voice was picked — the default was
invisible and untestable. Settings now shows and tests the effective default
voice. The new test was red before the change (picker value `""` instead of
`af_heart`):

```text
[chromium] › tests/settings-controls.spec.ts › a fresh voice profile shows the default voice and can be tested
Error: expect(locator).toHaveValue(expected) failed
Locator:  getByLabel('Text to speech voice')
Expected: "af_heart"
Received: ""
```

and green after it, with the rest of the Settings controls spec:

```text
Running 6 tests using 5 workers
  6 passed (5.3s)
```

The repository gate on the same tree:

```text
130 passed, 10 warnings in 28.46s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```
