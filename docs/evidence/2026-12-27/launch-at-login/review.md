# Launch at login — PR #342 review answer

Review on head `5d898e1f` (nova-ruoxi, 2026-12-27 02:05 UTC), answered 2026-12-27.

## Findings closed

1. **Omitted patch bodies (blocking)** — the branch carried older commits whose
   content had already reached `stage` through #189/#221, so GitHub showed their
   commit messages in the PR list while omitting their diffs. The branch was
   reset onto current `stage` and the one new commit re-applied on top, so the
   PR now carries only `c21ba276` (`fix(ui): restore the persisted
   launch-at-login value in onboarding`) and its diff shows the complete change.
2. **Apply-before-write rollback** — already fixed at head: `finish_settings_save`
   in `shell/src-tauri/src/settings.rs` rolls the applied login item back when
   the locked profile write fails.
3. **Only-when-changed login-item apply** — already fixed at head:
   `apply_settings` calls `apply_login_item` only when
   `previous.launch_at_login != next.launch_at_login`.
4. **Stale rejected Setting toggle** — already fixed at head:
   `commitLaunchAtLogin` tracks `launchWriteSeq` and ignores a rejection
   superseded by a newer click.
5. **Northstar wiring grep and target** — the PRD target is `8` with all seven
   behavior tests counted; the wiring check now skips comment lines (including
   block-comment continuations) via `awk`.
6. **Dropped login-item failure on write error** — already fixed at head:
   `apply_settings` returns the login-item error before mutating `current`, so
   `update_path` skips the write and the actionable login-item reason reaches
   the saver.
7. **Duplicate-write test gap** — the Settings launch-at-login test now asserts
   exactly one `set_settings` write per toggle instead of `> 0`.

## Proof

```text
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts tests/onboarding-preferences.spec.ts
  27 passed (5.6s)

$ <northstar command from docs/prd/launch-at-login.md>
8
# exit 0

$ bash ~/.orca/automations/nova-ai-loop/gate.sh
169 passed, 10 warnings in 27.69s
ALL CHECKS PASSED
rust: 458 passed
GATE: PASS
```

## Approval follow-up (nova-ruoxi, 2026-12-27 02:15 UTC)

1. **Missing success-branch test (suggestion)** — added `a successful Launch at
   login toggle survives a later rejected toggle in onboarding` to
   `shell/ui/tests/onboarding-preferences.spec.ts`: load off, toggle on
   succeeds, toggle off rejects, switch rolls back to the persisted `on`.
2. **Other preference write paths (question)** — only `handleToggle` writes
   preferences; `handleContinue` only advances steps and the `get_settings`
   effect seeds `persistedPreferences` from disk.
3. **Deliberate success/catch asymmetry (suggestion)** — added a comment above
   the onboarding success handler explaining that a superseded write which
   still succeeded changed disk and must be recorded as the persisted value.
4. **PRD history ordering (nitpick)** — moved the 2026-12-27 measure entry
   below the 2026-12-23 review entry so the list is chronological.

## Proof

```text
$ pnpm --dir shell/ui exec playwright test tests/onboarding-preferences.spec.ts tests/settings-controls.spec.ts
  28 passed (6.0s)

$ <northstar command from docs/prd/launch-at-login.md>
8
# exit 0

$ bash ~/.orca/automations/nova-ai-loop/gate.sh
169 passed, 10 warnings in 25.37s
ALL CHECKS PASSED
rust: 458 passed
GATE: PASS
```
