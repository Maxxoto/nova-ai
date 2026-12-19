# Northstar — launch-at-login

- **Requirement:** measure job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's seven login-item guarantees that hold: the pure planner follows the switch, a dev binary is never registered, the agent names `com.ruoxi.shell` with `RunAtLoad` and `Aqua` and escapes awkward paths, apply writes/removes only our agent atomically, `sync` applies the saved switch and names the item on failure, saving the switch installs/removes it and returns a failure to the saver, and startup plus `set_settings` both call `login_item`
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in login_item::tests::the_plan_follows_the_switch login_item::tests::a_dev_binary_is_never_registered login_item::tests::the_agent_names_this_app_and_runs_at_load login_item::tests::apply_writes_and_removes_only_our_agent login_item::tests::sync_applies_the_saved_switch_and_names_the_item_when_it_cannot settings::tests::a_failed_login_item_apply_comes_back_to_the_saver; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if grep -q 'login_item::sync(' shell/src-tauri/src/lib.rs && grep -q 'login_item::sync(' shell/src-tauri/src/settings.rs; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 7
```

## Output

Re-run on 2026-12-20 on this tree:

```text
7
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. Onboarding says "All four are also in Settings." (`PreferencesStep.tsx:93`),
and the Settings window already loaded `launch_at_login` into its `Settings` state
(`SettingsWindow.tsx:61`, `:382`) and sent it back on every `set_settings` write — but it
drew no control for it. A person who turned launch-at-login on during onboarding had no
way to see or change it in Settings, and the caption pointed at a control that did not
exist.

Closed test-first: `shell/ui/tests/settings-controls.spec.ts` asserts the saved
`Launch at login` switch is drawn in Settings, toggles through `set_settings` without
losing the other fields (`theme: "night"`, `panel_open_as: "panel"`), and restores the
persisted value on reload. The test failed before the change with
`element(s) not found` for `getByRole('switch', { name: 'Launch at login' })`, and passes
after it:

```text
[WebServer] $ tsc --noEmit && vite build
[WebServer] $ vite preview --port 4173

Running 2 tests using 2 workers

  ✓  2 [chromium] › tests/settings-controls.spec.ts:10:1 › settings shows no Coming Soon placeholder for an unbuilt capture list (195ms)
  ✓  1 [chromium] › tests/settings-controls.spec.ts:50:1 › the saved Launch at login switch is drawn in Settings and persists through set_settings (290ms)

  2 passed (4.1s)
```

`SettingsWindow.tsx` now draws a `Startup` section with `Launch at login` wired to
`commitLaunchAtLogin` → `set_settings` → the shell's `login_item::sync`, the same path R5
already proves. The onboarding switch's save path was also re-read
(`OnboardingRitual.tsx:125` calls `set_settings`), so both places persist through the one
command.

## Review follow-up

Review on PR #189 (`94fa05f`) raised six non-blocking findings; five were small fixes and
one was a documentation question:

- The northstar's wiring leg now checks for the `login_item::sync(` call in `lib.rs` and
  `settings.rs` instead of exact source lines, so a rustfmt rewrap no longer drops the
  metric to 6. Re-run on the same tree printed `7` and exited `0`.
- A rejected `set_settings` now rolls the `Launch at login` switch back and shows the
  shell's reason instead of leaving it claiming a state that was never applied. The new
  Playwright test failed before the change (`Received: "false"` when expecting `true`)
  and passes after it:

```text
Running 3 tests using 3 workers

  ✓  1 [chromium] › tests/settings-controls.spec.ts:10:1 › settings shows no Coming Soon placeholder for an unbuilt capture list (369ms)
  ✓  2 [chromium] › tests/settings-controls.spec.ts:123:1 › a rejected Launch at login write puts the switch back and shows the reason (425ms)
  ✓  3 [chromium] › tests/settings-controls.spec.ts:50:1 › the saved Launch at login switch is drawn in Settings and persists through set_settings (486ms)

  3 passed (4.3s)
```

The Settings test now covers both directions (saved-on → off → reload → on → reload), seeds
the full profile (`stt`, `tts`, `llm`, `answer_length`) and asserts a sibling field survives.
The capture script seeds the explicit `theme` and draws the switch on in dawn and off in
night. There is no separate `ui` PRD: the refinement pass closed the Settings gap under
this feature's measure job, and the merged non-goals row stays historical per AGENTS.md.

## Visual proof

![Settings — Startup / Launch at login on in dawn and off in night](../ui-launch-at-login.png)

Captured with `node shell/ui/scripts/capture-design-screens.mjs --only launch-at-login
--out docs/evidence/2026-12-20/launch-at-login` against `pnpm --dir shell/ui dev`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-20.

The repository gate on the same tree:

```text
130 passed, 10 warnings in 28.01s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 350 passed
GATE: PASS
```
