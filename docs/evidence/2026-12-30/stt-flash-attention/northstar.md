# Northstar — stt-flash-attention

- **Requirement:** `measure` job — the northstar was due a measurement (7 days since 2026-12-23).
- **Metric:** Count of the feature's six guarantees that hold: `auto` resolves each family from the verdict recorded for that family, the init line names the family from the recorded verdict, the init line names the family on an explicit backend, an explicit `blas` never takes the GPU, Low Power Mode declines Metal, and the shipped flash-attention constant agrees with the single verdict in `R4.md`
- **Target:** 6

## Command

Run from the repository root:

```bash
out=$(cd shell/src-tauri && cargo test --lib -- --exact stt_backend::tests::auto_resolves_each_family_from_its_own_verdict stt_backend::tests::the_line_names_the_family_from_the_recorded_verdict stt_backend::tests::the_line_names_the_family_on_an_explicit_backend stt_backend::tests::stt_backend_blas_never_uses_the_gpu stt_backend::tests::stt_backend_auto_declines_metal_in_low_power_mode stt_backend::tests::the_flash_constant_matches_the_recorded_verdict 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 6
```

## Output

Re-ran the command above on this branch on 2026-12-30:

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-30.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the engine decision and
init line for both model families, the explicit `stt_backend`/`stt_flash_attn` settings
round-trip, and the Low Power Mode and explicit `blas` declines. Both transcription entry
paths resolve the family before taking the decision, and the settings UI owns no row for
these values (out of scope per §5). The audit found no dead control or friction to fix.
