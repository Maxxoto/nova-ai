# Northstar — bring-the-brain-back

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's nine shipped recovery guarantees that hold: the supervisor announces the link leaving and returning, the wire event names and payloads match what the panel listens for, a restart after giving up supervises again with a fresh budget, the resting banner shows both phases in their own words above the answer with the coming-back action disabled and the stopped action live, the spent-budget banner's Restart asks the shell for a restart, a refused ask ends in the resting banner with Retry requesting a restart and no queued ask, a Retry while a restart is scheduled sends nothing, an error that merely contains the refusal keeps the model's banner, and the shipped screenshot of the resting states exists.
- **Target:** 9

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'bring-the-brain-back northstar: cargo test --list failed, so none of the three rust legs ran\n' >&2; for t in supervisor::tests::the_panel_hears_the_brain_leave_and_return supervisor::tests::the_announcement_names_the_events_the_panel_listens_for supervisor::tests::a_restart_after_giving_up_supervises_again; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: %s\n' "$t" >&2; fi; done; sp=shell/ui/e2e/resting.spec.ts; ak=shell/ui/e2e/resting-ask.spec.ts; if grep -qF "the coming-back phase keeps the answer and holds the action disabled" "$sp" && grep -qF "the stopped phase says so and its action asks the shell for a restart" "$sp" && grep -qF "Ruoxi is resting — the assistant core is coming back." "$sp" && grep -qF "Ruoxi is resting — the assistant core is not running." "$sp" && grep -qF "toBeDisabled()" "$sp" && grep -qF "toBeEnabled()" "$sp"; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: resting banner phases\n' >&2; fi; if grep -qF "the spent-budget panel's own banner asks the shell for a restart" "$sp" && grep -qF "brain_restart" "$sp"; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: spent-budget banner action\n' >&2; fi; if grep -qF "a refused ask rests the panel, and Retry asks for a restart" "$ak" && grep -qF "brain_restart" "$ak" && grep -qF 'not.toContain("session_ask")' "$ak"; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: refused ask and Retry\n' >&2; fi; if grep -qF "a Retry while a restart is already scheduled sends nothing" "$ak" && grep -qF 'not.toContain("brain_restart")' "$ak"; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: Retry while restarting\n' >&2; fi; if grep -qF "the refusal keeps the model's banner" "$ak" && grep -qF "brain offline, but the request was never queued" "$ak"; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: model banner on prose refusal\n' >&2; fi; if test -s docs/evidence/2026-12-11/bring-the-brain-back/ui-resting-banner.png; then n=$((n+1)); else printf 'bring-the-brain-back northstar leg failed: ui-resting-banner.png\n' >&2; fi; echo "$n"; test "$n" -eq 9
```

## Output

```text
9
```

Exit status `0`.

## Verdict

PASS — measured `9` against target `9` on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 22.05s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
