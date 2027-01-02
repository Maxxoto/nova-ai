# Northstar — launch-at-login

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-27).
- **Metric:** Count of the feature's eight login-item guarantees that hold: the pure planner follows the switch, a dev binary is never registered, the agent names `com.ruoxi.shell` with `RunAtLoad` and `Aqua` and escapes awkward paths, apply writes/removes only our agent atomically, `sync` applies the saved switch and names the item on failure, saving the switch installs/removes it and returns a failure to the saver, a rejected apply leaves the saved switch unchanged, and startup plus `set_settings` both call `login_item`
- **Target:** 8

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in login_item::tests::the_plan_follows_the_switch login_item::tests::a_dev_binary_is_never_registered login_item::tests::the_agent_names_this_app_and_runs_at_load login_item::tests::apply_writes_and_removes_only_our_agent login_item::tests::sync_applies_the_saved_switch_and_names_the_item_when_it_cannot settings::tests::a_failed_login_item_apply_comes_back_to_the_saver settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/lib.rs && awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/settings.rs; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 8
```

## Output

Re-run on 2026-12-30 on this tree:

```text
8
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would:

- Settings → Startup renders the stored `launch_at_login` value, writes the whole profile
  through `set_settings`, rolls a rejected apply back to the shell-confirmed value and
  shows the shell's reason; reopening restores the saved state.
- Onboarding's Preferences step toggles the same setting through `set_settings`, rolls a
  rejected apply back to the persisted value (including two rejections in a row), and
  shows the reason.
- The shell applies the switch at startup and on every save that changes it, writes and
  removes only `com.ruoxi.shell.plist`, skips development binaries, and leaves
  `settings.json` unchanged when the login-item apply is rejected.

The launch-at-login UI specs cover those paths and passed:

```bash
pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts tests/onboarding-preferences.spec.ts -g "Launch at login"
```

```text
Running 8 tests using 5 workers

  8 passed (5.5s)
```

No dead control, broken persistence path or user-visible friction was found; no code
change was needed beyond refreshing the measurement.

## Verdict

PASS — measured `8` against target `8` on 2026-12-30.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
176 passed, 10 warnings in 37.23s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
