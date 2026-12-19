# Northstar — stt-flash-attention

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's six guarantees that hold: `auto` resolves each family from the verdict recorded for that family, the init line names the family from the recorded verdict, the init line names the family on an explicit backend, an explicit `blas` never takes the GPU, Low Power Mode declines Metal, and the shipped flash-attention constant agrees with the single verdict in `R4.md`
- **Target:** 6

## Command

Run from the repository root:

```bash
out=$(cd shell/src-tauri && cargo test --lib -- --exact stt_backend::tests::auto_resolves_each_family_from_its_own_verdict stt_backend::tests::the_line_names_the_family_from_the_recorded_verdict stt_backend::tests::the_line_names_the_family_on_an_explicit_backend stt_backend::tests::stt_backend_blas_never_uses_the_gpu stt_backend::tests::stt_backend_auto_declines_metal_in_low_power_mode stt_backend::tests::the_flash_constant_matches_the_recorded_verdict 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 6
```

## Output

Re-run on 2026-12-20 on this tree:

```text
6
```

Exit status `0`. Raw test tail:

```text
running 6 tests
test stt_backend::tests::stt_backend_blas_never_uses_the_gpu ... ok
test stt_backend::tests::stt_backend_auto_declines_metal_in_low_power_mode ... ok
test stt_backend::tests::the_line_names_the_family_on_an_explicit_backend ... ok
test stt_backend::tests::auto_resolves_each_family_from_its_own_verdict ... ok
test stt_backend::tests::the_line_names_the_family_from_the_recorded_verdict ... ok
test stt_backend::tests::the_flash_constant_matches_the_recorded_verdict ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 348 filtered out; finished in 0.00s
```

## Verdict

PASS — measured `6` against target `6` on 2026-12-20.

## Usability audit and refinement

At target, the feature's user-visible path was audited. Both the push-to-talk
ask path (`voice::transcribe_utterance`) and the meeting recorder seam
(`meeting_capture::meeting_start` → `voice::transcribe`) go through
`transcribe_with_settings`, so `stt.backend` and `stt.flash_attn` reach the
engine together and the init line is logged before the model loads. The PRD's
§5 deliberately keeps `stt_backend` / `stt_flash_attn` out of the Settings UI
(a row for either is a separate PRD), so there is no control in this feature
window that is dead or unwired, and no friction was found to fix. No code
changed in this run.
