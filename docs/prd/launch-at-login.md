---
feature: launch-at-login
branch: feat/launch-at-login
base: stage
rfc: docs/rfc/RFC-0002-platform-shell.md
surface: shell
order: 80
depends: []
---

# Make the launch-at-login switch do what it says

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-09) — 5/5 requirements ticked, merged in [#39](https://github.com/Maxxoto/nova-ai/pull/39); evidence in [`docs/evidence/2026-12-09/launch-at-login/`](../evidence/2026-12-09/launch-at-login/)
- **Refs:** `docs/rfc/RFC-0002-platform-shell.md:70-71` (the promise) and
  `:121` (onboarding step 4) ·
  `shell/ui/src/components/onboarding/PreferencesStep.tsx:93` ("All four are
  also in Settings."), `:102-104` (the switch and its help line) ·
  `shell/src-tauri/src/settings.rs:157` (the field), `:274` (its default),
  `:589` (the round-trip assert), `:344` (`set_settings`) ·
  `shell/src-tauri/src/lib.rs:124` (the setup hook) ·
  `shell/src-tauri/tauri.conf.json:5` (`com.ruoxi.shell`), `:31`
  (`minimumSystemVersion` 10.15)

## 1. Problem

RFC-0002 §4.2 promises the app starts with the user's session, and §4.5 makes
turning that on the fourth step of onboarding:

> - Launch at login: opt-in during onboarding, via the registered platform
>   mechanism (login-items / Run-key equivalent).
> — `docs/rfc/RFC-0002-platform-shell.md:70-71`

> 4. Optional: launch at login.
> — `docs/rfc/RFC-0002-platform-shell.md:121`

Onboarding draws the switch and says what it buys:

```
$ sed -n '93p;102,104p' shell/ui/src/components/onboarding/PreferencesStep.tsx
      <p className={`${BODY} mt-2 max-w-[50ch]`}>All four are also in Settings.</p>
          label="Launch at login"
          help="Ruoxi waits in the menu bar."
          control={{ on: values.launch_at_login, onChange: (next) => onToggle("launch_at_login", next) }}
```

Nothing behind that switch registers anything. `launch_at_login` is a field the
Rust side stores and never reads:

```
$ grep -rn "launch_at_login" shell/src-tauri/src/
shell/src-tauri/src/settings.rs:157:    pub launch_at_login: bool,
shell/src-tauri/src/settings.rs:274:            launch_at_login: false,
shell/src-tauri/src/settings.rs:528:        assert!(!settings.launch_at_login);
shell/src-tauri/src/settings.rs:548:            launch_at_login: true,
shell/src-tauri/src/settings.rs:589:        assert!(back.launch_at_login && back.pause_captures);
```

Every other preference in that file has a consumer: `read_aloud` gates the
answer read-aloud (`tts.rs:147`), `offline` and `pause_captures` are the two
tray check items (`tray.rs:113`, `:121`, acted on at `:183` and `:192`),
`quota_gb` and `retention_days` become the store's policy
(`settings.rs:250-258`). This one has none, and no
platform mechanism for it exists anywhere in the shell:

```
$ grep -rn "SMAppService\|LaunchAgents\|launchctl\|autostart\|login_item" \
    shell/src-tauri/src shell/src-tauri/Cargo.toml shell/src-tauri/tauri.conf.json
$ echo $?
1
```

The only place the value is exercised is the serde round trip, which proves it
is saved, not that it does anything:

```
$ cd shell/src-tauri && cargo test --lib settings::tests::settings_roundtrip_preserves_values
running 1 test
test settings::tests::settings_roundtrip_preserves_values ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 143 filtered out; finished in 0.00s
```

This machine's user agents carry everyone else's login items and not ours,
which is what a switch that writes a JSON key and stops would predict:

```
$ ls "$HOME/Library/LaunchAgents" | wc -l
       7
$ ls "$HOME/Library/LaunchAgents" | grep -ci ruoxi
       0
```

The second half of the problem is that the switch's own caption sends the
person somewhere the switch does not exist. Onboarding says "All four are also
in Settings", Settings parses the field —
`SettingsWindow.tsx:239-240` reads `launch_at_login` into its state — and the
Settings window renders twenty labelled controls, none of them this one:

```
$ grep -c 'label="' shell/ui/src/components/settings/SettingsWindow.tsx
      20
$ grep -in 'Launch at login' shell/ui/src/components/settings/SettingsWindow.tsx
$ echo $?
1
```

`SettingsWindow.tsx:55` and `:74` still declare it, so the value travels to the
window and is never drawn.

**What it costs.** The promise is the one a menu-bar app cannot keep in any
other way: Ruoxi is an accessory app with no Dock icon (`lib.rs:126`), so
"it is running" and "it is invisible" are the same fact, and a person who turns
this on and logs back in finds an empty menu bar with no error anywhere — no
tray line, no log a person reads, no clue that the switch is decorative. The
same person who goes looking for it in Settings, as onboarding told them to,
does not find it there either. RFC-0002 §4.2's lifecycle clause is the last one
in that section with no builder.

## 2. Solution

Register the app through the mechanism macOS 10.15 can actually run: a
per-user LoginWindow launch agent. `shell/src-tauri/src/login_item.rs` owns the
whole decision as a pure function — `plan(enabled: bool, exe: &Path)` returns
`Write { plist_path, contents }`, `Remove { plist_path }`, `Unchanged` or
`Skip { reason }` — so every rule is a unit test rather than a login. The plan
is applied at startup (`lib.rs:124`, beside `tray::install`) and again after
`set_settings` saves (`settings.rs:344`), so flipping the switch in onboarding
or Settings takes effect without a relaunch, and a failure comes back to the
caller that saved the setting instead of vanishing. `Skip` is the honest answer
for a binary that is not inside an `.app` bundle: `cargo tauri dev` and
`cargo test` must never register `target/debug/nova-shell` to start at login,
because that is a broken item the person would have to remove by hand.

| Rejected | Reason |
| --- | --- |
| `SMAppService.mainApp` (the macOS 13+ API) | The bundle declares `minimumSystemVersion` 10.15 (`tauri.conf.json:31`); SMAppService does not exist below 13, and a 10.15 user would get a switch that silently does nothing — the exact defect this PRD removes |
| `tauri-plugin-autostart` | A new dependency with its own macOS route (AppleScript login items), which cannot be unit-tested and would put the decision outside this repo's tests; the plist writer is ~60 lines and fully testable |
| A system-wide `LaunchDaemon` under `/Library/LaunchDaemons` | Needs root, starts before a GUI session exists, and a menu-bar accessory app cannot draw a tray icon there |
| Register from the UI (`invoke` a command on the switch's `onChange`) | The WebView stays presentational (RFC-0002:63-64) and a second write path would drift from onboarding, which saves through `set_settings` (`OnboardingRitual.tsx:125`) |
| Start the agent with `launchctl bootstrap` when the switch is turned on | Turning the switch on should make the next login start the app, not start a second copy at the moment of the click; single-instance locking would hide the difference, which makes it worse |
| Remember the resolved path in `settings.json` | The executable moves when the app is reinstalled or the volume is renamed; the plist is generated from the running binary each time and is the only record of the path |
| Add the missing Settings toggle here | That is the `ui` surface (`shell/ui/src`), a separate PRD; the caption that points at it is named in §4 so it is not lost |

## Northstar

- **Metric:** Count of the feature's eight login-item guarantees that hold: the pure planner follows the switch, a dev binary is never registered, the agent names `com.ruoxi.shell` with `RunAtLoad` and `Aqua` and escapes awkward paths, apply writes/removes only our agent atomically, `sync` applies the saved switch and names the item on failure, saving the switch installs/removes it and returns a failure to the saver, a rejected apply leaves the saved switch unchanged, and startup plus `set_settings` both call `login_item`
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in login_item::tests::the_plan_follows_the_switch login_item::tests::a_dev_binary_is_never_registered login_item::tests::the_agent_names_this_app_and_runs_at_load login_item::tests::apply_writes_and_removes_only_our_agent login_item::tests::sync_applies_the_saved_switch_and_names_the_item_when_it_cannot settings::tests::a_failed_login_item_apply_comes_back_to_the_saver settings::tests::a_failed_login_item_apply_leaves_the_saved_switch_unchanged; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/lib.rs && awk '$0 !~ /^[[:space:]]*(\/\/|\/\*|\*)/ && /login_item::sync\(/ {f=1} END{exit !f}' shell/src-tauri/src/settings.rs; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 8` → one number on stdout, exit 0 only at the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output before it counts)
- **Target:** 8
- **Last measured:** 8 — 2026-12-30

## 3. Requirements

- [x] R1 — When the shell decides what the login item should be, the decision
  shall follow the switch: `true` plans a write of the agent file, `false`
  plans its removal, and the planner shall be pure — no filesystem access, no
  OS call — so the same inputs always produce the same plan.
  · evidence: docs/evidence/2026-12-09/launch-at-login/R1.md
  - Serves: a stored preference no code reads.
  - Gate: `cd shell/src-tauri && cargo test --lib login_item::tests::the_plan_follows_the_switch` → `1 passed`
- [x] R2 — When the running executable is not inside a macOS app bundle (its
  path has no `Contents/MacOS` component), the plan shall be `Skip` with a
  reason, even with the switch on, so a development build is never registered
  to start at login.
  · evidence: docs/evidence/2026-12-09/launch-at-login/R2.md
  - Serves: a switch that would otherwise register `target/debug/nova-shell`.
  - Gate: `cd shell/src-tauri && cargo test --lib login_item::tests::a_dev_binary_is_never_registered` → `1 passed`
- [x] R3 — The written agent shall be a property list naming label
  `com.ruoxi.shell`, the executable as its single program argument, `RunAtLoad`
  true and `LimitLoadToSessionType` `Aqua`, and a path containing `&`, `<` or a
  space shall appear XML-escaped so the file stays parseable.
  · evidence: docs/evidence/2026-12-09/launch-at-login/R3.md
  - Serves: an agent that must load in the user's GUI session, at the app that
    is actually installed.
  - Gate: `cd shell/src-tauri && cargo test --lib login_item::tests::the_agent_names_this_app_and_runs_at_load` → `1 passed`
- [x] R4 — Applying the plan shall write the agent file atomically (temporary
  file in the same directory, then rename), remove it when the switch is off,
  treat a missing file as success, and leave every other file in
  `~/Library/LaunchAgents` untouched; `Unchanged` and `Skip` shall touch
  nothing.
  · evidence: docs/evidence/2026-12-09/launch-at-login/R4.md
  - Serves: a preference file that stays trusted — half-written agents and
    deleted neighbouring agents are worse than a switch that does nothing.
  - Gate: `cd shell/src-tauri && cargo test --lib login_item::tests::apply_writes_and_removes_only_our_agent` → `1 passed`
- [x] R5 — The shell shall apply the plan at startup and after `set_settings`
  saves, and a failed apply shall return an error naming the login item to the
  caller that saved the settings rather than being logged and dropped.
  · evidence: docs/evidence/2026-12-09/launch-at-login/R5.md
  - Serves: a switch that only takes effect after someone finds and removes a
    stale file by hand.
  - Gate: `cd shell/src-tauri && grep -c 'login_item::' src/lib.rs src/settings.rs` → `src/lib.rs:1`, `src/settings.rs:2`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). Every
requirement here touches the Rust shell, so it names its own `cargo test --lib` command above as well.

## 4. Out of scope

- The missing Settings toggle and the onboarding caption that promises it
  (`PreferencesStep.tsx:93`): the `ui` surface, a separate PRD, and this PRD
  does not change the caption so the two cannot disagree about which window
  owns the control.
- The Windows `Run` key equivalent: no Windows shell build exists yet, and the
  planner returns `Skip` off macOS rather than pretending.
- Migrating to `SMAppService` if the minimum system version ever moves to 13:
  a separate decision that replaces the file, not a second mechanism beside it.
- Removing the agent on uninstall: the app has no uninstaller, and `rm -rf
  /Applications/Ruoxi.app` already leaves the plist orphaned the way every
  other macOS app does.
- Whether a launch-at-login start should be silent or show the onboarding
  ritual first: onboarding already keys off `needs_onboarding` (`lib.rs:324`),
  which is unchanged by how the app was started.
- Any telemetry or log line about the login item: RFC-0009 keeps the shell
  local, and the assert is the test, not a beacon.

## 5. History

- 2026-12-09 — PRD written: the last clause of RFC-0002 §4.2 without a builder,
  found by grepping the one settings field with no consumer in
  `shell/src-tauri/src/`.
- 2026-12-09 — R1 done: `login_item.rs` holds the label and a pure
  `plan(enabled, agents_dir)` returning `Write`/`Remove`, declared from
  `lib.rs`; the agent-file contents, the bundle check, the apply step and the
  startup/`set_settings` callers are R2–R5.
- 2026-12-09 — R2 done: `is_bundled` and `plan(enabled, exe, agents_dir)`
  return `Skip { reason }` for any path without a `Contents/MacOS` component,
  so `target/debug/nova-shell` is never registered; R1's test moved to the new
  arity with its assertions unchanged.
- 2026-12-09 — R3 done: `agent_plist(exe)` writes the four keys the requirement
  names and XML-escapes the path, and `Plan::Write` carries the contents so R4
  has a file to apply; the escaping is proved by `plutil` reading the path
  back, not by a substring of our own output.
- 2026-12-09 — R4 done: `apply(&Plan)` writes through
  `.com.ruoxi.shell.plist.tmp-<pid>` in the same directory and renames it over
  the agent, removes only `com.ruoxi.shell.plist`, and treats a missing file as
  success; `Unchanged` is an `Applied` outcome rather than a plan, because R1
  keeps the planner pure and only `apply` may look at the disk. A foreign login
  item beside ours is byte-compared through every step.
- 2026-12-09 — R5 done: `sync` resolves the running executable and
  `$HOME/Library/LaunchAgents` and applies the plan, `lib.rs` calls it once at
  startup, and `set_settings` calls it after saving and returns its error —
  which names `com.ruoxi.shell` — to the caller that saved, instead of logging
  and dropping it. An unset `HOME` or an unresolvable executable is an error,
  never a guess, so the agent cannot land where `launchd` will not read it.
- 2026-12-09 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the seven login-item guarantees (six behavior tests plus the startup/save wiring), ran the command on this Mac and measured `7` against the target `7`.
- 2026-12-20 — measure job: re-ran the command and measured `7` against target `7`; audited the user-visible path and closed the missing Settings `Launch at login` switch (the caption promised it) test-first in `SettingsWindow.tsx` / `settings-controls.spec.ts`, with visual evidence in `docs/evidence/2026-12-20/launch-at-login/`.
- 2026-12-20 — review answered: no separate `ui` PRD exists, so the refinement pass closed the Settings toggle under this feature's measure job and left the merged non-goals row historical; the northstar wiring leg now anchors to the `login_item::sync(` calls instead of exact source lines, a rejected `set_settings` rolls the switch back with the shell's reason, and the Settings test covers both toggle directions and keeps the full profile.
- 2026-12-23 — measure job: re-ran the command and measured `7` against target `7`; audited the user-visible path and fixed a rejected login-item apply so it no longer persists the attempted switch value (a reopened Settings no longer shows the switch on after the shell rejected the save), test-first in `settings.rs`, with evidence in `docs/evidence/2026-12-23/launch-at-login/`.
- 2026-12-23 — review answered: only a save that changes `launch_at_login` touches the login item now, a failed profile write rolls the applied item back, onboarding rolls a rejected preference back and shows the reason, a stale rejected toggle cannot undo a newer one, the northstar counts the rejected-apply guarantee and targets `8`, and the wiring grep ignores comments; evidence in `docs/evidence/2026-12-23/launch-at-login/review.md`.
- 2026-12-27 — measure job: re-ran the command and measured `8` against target `8`; audited the onboarding path and fixed two rejected Launch at login writes so the final rollback restores the value the shell actually persisted, test-first in `OnboardingRitual.tsx` / `onboarding-preferences.spec.ts`, with evidence in `docs/evidence/2026-12-27/launch-at-login/`.
- 2026-12-27 — review answered: the PR branch was rebased onto current `stage` so it carries only this change instead of the already-merged patches, the northstar wiring grep now ignores block-comment lines too, and the Settings launch-at-login test asserts a single `set_settings` write per toggle; evidence in `docs/evidence/2026-12-27/launch-at-login/review.md`.
- 2026-12-30 — measure job: re-ran the command and measured `8` against target `8`; audited the Settings Startup toggle, onboarding Preferences step, shell apply/rollback and startup wiring, with the launch-at-login UI specs green (8 passed) and no dead control or friction found; evidence in `docs/evidence/2026-12-30/launch-at-login/northstar.md`.
