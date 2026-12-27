# Northstar — launch-at-login

- **Requirement:** measure job — the northstar was due a measurement (4 days since 2026-12-23).
- **Metric:** Count of the feature's eight login-item guarantees that hold: the pure planner follows the switch, a dev binary is never registered, the agent names `com.ruoxi.shell` with `RunAtLoad` and `Aqua` and escapes awkward paths, apply writes/removes only our agent atomically, `sync` applies the saved switch and names the item on failure, saving the switch installs/removes it and returns a failure to the saver, a rejected apply leaves the saved switch unchanged, and startup plus `set_settings` both call `login_item`
- **Target:** 8

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in login_item::tests::the_plan_follows_the_switch login_item::tests::a_dev_binary_is_never_registered login_item::tests::the_agent_names_this_app_and_runs_at_load login_item::tests::apply_writes_and_removes_only_our_agent login_item::tests::sync_applies_the_saved_switch_and_names_the_item_when_it_cannot settings::tests::a_failed_login_item_apply_comes_back_to_the_saver settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/lib.rs && awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/settings.rs; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 8
```

## Output

Re-run on 2026-12-27 on this tree:

```text
8
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. In onboarding's Preferences step, the Launch at login switch tracked write
generations so a stale rejection could not undo a newer click, but each rejection rolled
back to the value captured before that click — an optimistic value from an earlier click,
not the value the shell actually persisted. Two rejected writes in a row therefore left
the switch showing "on" while `settings.json` stayed off and no login agent existed.

Closed test-first: `shell/ui/tests/onboarding-preferences.spec.ts` parks two
`set_settings` writes, rejects both, and asserts the switch returns to the persisted
`false` with the shell's reason shown. Before the change it failed:

```text
Locator:  getByRole('switch', { name: 'Launch at login' })
Expected: "false"
Received: "true"
```

`OnboardingRitual.tsx` now records the last shell-confirmed preference values (initialized
from `get_settings` and updated after each successful write) and rolls a rejected toggle
back to that persisted value. After the change:

```text
Running 27 tests using 5 workers

  27 passed (5.4s)
```

## Verdict

PASS — measured `8` against target `8` on 2026-12-27.

## Gate

```text
Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 458 passed
GATE: PASS
```
