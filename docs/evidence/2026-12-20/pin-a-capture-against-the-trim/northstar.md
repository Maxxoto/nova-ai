# Northstar — pin-a-capture-against-the-trim

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's six end-to-end pin guarantees that hold: pin and unpin rewrite the retention and sidecar, a pin survives an index rebuild, the timeline row reports `pinned`, the shell command answers an unknown id with an error, the command is registered in the invoke handler, and an insert-time trim spares a pinned capture then takes it after unpin
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::a_pin_flips_the_retention_and_an_unknown_capture_is_left_alone capture_store::tests::a_pin_survives_a_rebuild_from_the_sidecars timeline::tests::a_row_reports_whether_its_capture_is_pinned capture_store::tests::the_pin_command_answers_an_unknown_capture capture_store::tests::an_insert_time_trim_keeps_the_pinned_capture; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; awk '/generate_handler!\[/{f=1} f{print} f&&/^[[:space:]]*\]\)/{exit}' shell/src-tauri/src/lib.rs | grep -q 'capture_store::capture_set_pinned' && n=$((n+1)); echo "$n"; test "$n" -eq 6
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-20.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path. The feature is `surface: shell`:
its visible outcome is the `pinned` flag on `TimelineRow` and the `capture_set_pinned` shell
command. `TimelineRow` serializes `pinned`, `capture_set_pinned` is registered in the
`generate_handler!` block in `shell/src-tauri/src/lib.rs`, and an unknown capture id returns
an error naming it — all six legs measured above. The timeline/Settings windows carry no pin
control to be dead: PRD §4 explicitly defers the timeline pin toggle to a separate `ui` PRD,
and no pin button or placeholder exists in `shell/ui/src`. No dead control or friction was
found, so no production change was made.

### Review response (PR #186, nova-ruoxi on `7379a88`)

- Finding 4: the Cargo legs now run `cargo test --lib --quiet -- --exact "$t"`, so a
  future test whose longer name contains one of the five names cannot inflate a leg.
- Findings 1–3 concern `SettingsWindow.tsx` (`tauri://focus` delivery, listener cleanup
  race, and `invokeTauriAsync` stability); those are answered in the pull request with
  the Tauri 2.11.5 crate evidence and fixed in the same commit.
- Finding 5 (later, trim northstar sixth leg): on 2026-12-20 the sixth leg was tightened
  to run the Playwright focus test itself instead of grepping the spec; on 2026-12-22 that
  tightened command and its measurement were recorded in
  `docs/evidence/2026-12-22/trim-the-capture-store/northstar.md`.

## Gate

```text

-- Docs: https://docs.pytest.org/en/stable/how-to/capture-warnings.html
130 passed, 10 warnings in 23.21s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 350 passed
GATE: PASS
```
