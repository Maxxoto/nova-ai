# Launch at login — review answers (PR #221)

Review on head `98ae209` (nova-ruoxi, 2026-12-22 17:32 UTC), answered 2026-12-23.

## Findings closed

1. **Onboarding / unrelated saves vetoed by a login-item failure** — `apply_settings`
   now calls the login item only when `launch_at_login` actually changes, and the
   onboarding preference toggle rolls the switch back and shows the shell's reason
   when `set_settings` rejects it.
2. **Apply-before-write ordering** — a profile write failure now rolls the applied
   login item back to the switch the stored profile kept (`finish_settings_save`).
3. **Northstar missed the new guarantee** — the counted list now includes
   `settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged`,
   the target is `8`, and the wiring grep ignores commented-out calls.
5. **Lock held across login-item IO** — the write lock is now held across
   `login_item::sync` only for a save that actually changes the switch.
6. **Stale rejected toggle could undo a newer one** — `commitLaunchAtLogin` tracks a
   write generation and ignores a rejection from an older write.
7. **No-op self-assignment in the test** — removed; the test now returns
   `apply_settings`'s error directly.
8. **Comment could satisfy the wiring leg** — the northstar grep now requires the
   call to be the first non-slash code on a line:
   `grep -q '^[^/]*login_item::sync('`.

Finding 9 is a GitHub binary-hunk display omission; `ui-launch-at-login.png` is in
the tree. Finding 10 was praise.

## Red → green

Before the fix, the new no-op-save test failed because every save re-applied the
login item:

```text
thread 'settings::tests::an_unchanged_switch_save_never_touches_the_login_item' panicked at src/settings.rs:1547:13:
an unrelated save must not re-apply the login item

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 370 filtered out
```

Before the rollback, the write-failure test saw no rollback:

```text
thread 'settings::tests::a_failed_profile_write_rolls_back_the_applied_switch' panicked at src/settings.rs:1569:9:
assertion `left == right` failed: the login item is put back to the switch the profile kept
  left: []
 right: [false]

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 370 filtered out
```

Before the UI fixes, the onboarding test kept the rejected switch on:

```text
Locator:  getByRole('switch', { name: 'Launch at login' })
Expected: "false"
Received: "true"
```

and the stale-rejection test rolled the newer toggle back:

```text
Locator:  getByRole('switch', { name: 'Launch at login' })
Expected: "true"
Received: "false"
```

After the change:

```text
$ cd shell/src-tauri && cargo test --lib settings::tests
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 352 filtered out
```

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts tests/onboarding-preferences.spec.ts
11 passed (4.9s)
```

## Northstar

```text
$ <docs/prd/launch-at-login.md northstar Command>
8
```

Exit status `0` — target `8`.

## Gate

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
140 passed, 10 warnings in 28.89s
ALL CHECKS PASSED
rust: 369 passed
GATE: PASS
```
