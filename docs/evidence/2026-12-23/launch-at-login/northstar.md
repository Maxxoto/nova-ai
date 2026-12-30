# Northstar — launch-at-login

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's seven login-item guarantees that hold: the pure planner follows the switch, a dev binary is never registered, the agent names `com.ruoxi.shell` with `RunAtLoad` and `Aqua` and escapes awkward paths, apply writes/removes only our agent atomically, `sync` applies the saved switch and names the item on failure, saving the switch installs/removes it and returns a failure to the saver, and startup plus `set_settings` both call `login_item`
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in login_item::tests::the_plan_follows_the_switch login_item::tests::a_dev_binary_is_never_registered login_item::tests::the_agent_names_this_app_and_runs_at_load login_item::tests::apply_writes_and_removes_only_our_agent login_item::tests::sync_applies_the_saved_switch_and_names_the_item_when_it_cannot settings::tests::a_failed_login_item_apply_comes_back_to_the_saver; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if grep -q 'login_item::sync(' shell/src-tauri/src/lib.rs && grep -q 'login_item::sync(' shell/src-tauri/src/settings.rs; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 7
```

## Output

Re-run on 2026-12-23 on this tree:

```text
7
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. Flipping `Launch at login` on in Settings calls `set_settings`, which used to
write `settings.json` first and only then call `login_item::sync`. When the shell rejected
the login-item apply (for example, an unwritable `~/Library/LaunchAgents`), the UI rolled
the switch back and showed the error, but the profile on disk kept `launch_at_login: true`:
reopening Settings read the saved value back and drew the switch on again while no agent
had been installed.

Closed test-first: `settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged`
seeds a profile with the switch off, attempts to save it on with an apply that fails, and
asserts the error reaches the saver naming `com.ruoxi.shell` and the stored switch stays
off. Before the change it failed:

```text
test settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged ... FAILED

thread 'settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged' panicked at src/settings.rs:1503:9:
the saved switch stays off when the login item was not installed

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 368 filtered out
```

After the change, `apply_settings` applies the login item before assigning the new profile,
and `set_settings` keeps the previous profile when the apply returns an error:

```text
test settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 368 filtered out
```

The full settings module (17 tests, including the one-locked-write-path pin) passes.

## Verdict

PASS — measured `7` against target `7` on 2026-12-23.

## Gate

```text
140 passed, 10 warnings in 27.99s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 367 passed
GATE: PASS
```
