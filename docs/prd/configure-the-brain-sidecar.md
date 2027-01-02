---
feature: configure-the-brain-sidecar
branch: feat/configure-the-brain-sidecar
base: stage
rfc: docs/rfc/RFC-0033-configure-the-brain-sidecar.md
surface: ui
visual: true
order: 310
depends: []
---

# Configure the brain sidecar

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `README.md:424-426` (“The brain needs a Python with the repo dependencies. Set `sidecar_command` to your virtualenv.”) · `shell/README.md:23-26` (override `sidecar_command` / `sidecar_args` in `settings.json`) · `shell/ui/src/components/settings/SettingsWindow.tsx:106-108`, `:150-152`, `:530-536` (fields typed, defaulted and normalised, never rendered) · `shell/src-tauri/src/settings.rs:29-35`, `:308-313` (defaults and fields) · `:526-620` (normalize has no sidecar checks) · `:927-953` (`set_settings` stores the whole profile unvalidated) · `shell/src-tauri/src/supervisor.rs:419-443` (spawn, frozen-brain default preference, log-only failure) · `shell/src-tauri/src/settings.rs:834-848` (`set_vault_path` validated-save pattern) · RFC-0033

## 1. Problem

A person on another Mac is told to point Ruoxi at a Python that has this repo's
dependencies, and there is no control in the app that sets it:

```text
$ nl -ba README.md | sed -n '424,426p'
   424	- The `.dmg` does not bundle a Python runtime. The brain needs a Python with the
   425	  repo dependencies. Set `sidecar_command` to your virtualenv. See
   426	  [Run the unsigned DMG on another Mac](#-run-the-unsigned-dmg-on-another-mac).
$ git grep -n "sidecar_command" origin/stage -- shell/ui/src
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:106:  sidecar_command: string;
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:150:  sidecar_command: "python3",
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:530:    sidecar_command:
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:531:      typeof record.sidecar_command === "string" ? record.sidecar_command : DEFAULT_SETTINGS.sidecar_command,
```

The Settings window already carries `sidecar_command` and `sidecar_args` in its state and
normaliser, but draws no row for them (`SettingsWindow.tsx:106-108`, `:150-152`,
`:530-536`). The shell's whole-profile save stores whatever string arrives without checking
it (`shell/src-tauri/src/settings.rs:927-953`), `normalize` has no rule for the sidecar
fields (`:526-620`), and a wrong value only shows up as a lost ask: `supervisor.rs:440-442`
logs `ruoxi: brain sidecar failed to spawn: …` and retries five times (`:32`) before the
panel reports the core as resting. Cost: setting up the app on a second Mac means
hand-editing `settings.json` and inspecting logs, and a typo in that edit costs the
assistant with no sentence telling the person which path failed.

## 2. Solution

Add a Brain section to the Settings window showing the saved sidecar command and arguments,
saved through a new validated `set_sidecar_config` command that refuses blank, relative,
missing, directory, non-executable or not-on-PATH commands (pointing a bare-name miss at an
absolute path) with a plain sentence and leaves the saved profile unchanged. A valid save keeps the person's spelling (so the default `python3`
still prefers a bundled frozen brain), emits the existing `settings:changed` event, and
lets the existing `brain_recycle_needed` listener restart the sidecar when the command or
arguments actually changed (RFC-0033).

| Rejected | Reason |
| --- | --- |
| Validate inside `set_settings` for every profile write | Touches every settings save and conflicts with existing round-trip tests; a dedicated command matches the vault row's precedent |
| Canonicalise the command to an absolute path | Turns the literal default `python3` into a system path and silently disables the packaged frozen-brain substitution |
| Add a native folder picker dependency | Adds a Tauri plugin and capability for a single path; the vault row already uses a text path field |
| Auto-detect the repo virtualenv | Guesses a runtime the user did not pick and breaks when the folder moves or is rebuilt |
| Show spawn errors in Settings instead of validating | A wrong path still costs a failed spawn and silent restart budget; validation catches the common typo before it is stored |

## Northstar

- **Metric:** Count of the four shipped guarantees that hold: the Settings Brain rows render saved command/arguments and save or refuse honestly, invalid commands are refused with the saved profile unchanged, a changed valid config requests one brain recycle while an unchanged one requests none, and the shipping Settings evidence image exists
- **Command:** `bash scripts/northstar/configure-the-brain-sidecar.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 4
- **Last measured:** 4 — 2026-12-31

## 3. Requirements

- [x] R1 — In **Settings → Models**, a Brain section shall show the saved `sidecar_command`
  and `sidecar_args` (arguments as whitespace-separated tokens) in editable fields with a
  Save control; saving shall call `set_sidecar_config` with the trimmed command and parsed
  arguments, adopt the returned saved profile, show the saved values when Settings is
  reopened, and on a refused save shall restore the previous saved values and show the
  shell's refusal sentence. The command field's help text shall state that a bare name is
  resolved on the GUI `PATH` (which may differ from the terminal's), that paths must be
  absolute, that `~` is not expanded, and that arguments are whitespace-separated without
  quoting; the Playwright gate asserts this help text. Changing unrelated controls shall
  preserve the saved sidecar command and arguments.
  - Serves: the Settings window already parses the sidecar fields but draws no row, so the README's documented override can only be changed by hand-editing `settings.json`.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/sidecar-settings.spec.ts --grep "the Brain section saves or refuses the sidecar command"` → `1 passed`
  - evidence: docs/evidence/2026-12-27/configure-the-brain-sidecar/R1.md
- [x] R2 — When `set_sidecar_config` is called, the shell shall validate the command before
  writing: refuse a blank command, a relative or `~/`-prefixed path, a path that does not
  exist, a directory, a non-executable file, and a bare name not found on the GUI `PATH`
  with a plain sentence naming the reason and the path/name, leaving the saved
  `sidecar_command` and `sidecar_args` unchanged; the bare-name refusal shall point at
  using an absolute path; accept an existing absolute executable path or a bare name on
  `PATH`, store the trimmed typed spelling and the UI-split arguments (dropping empty
  tokens), and accept the exact default `python3 -m app.interfaces.sidecar` when a
  bundled brain file is present even if `python3` is absent from `PATH`.
  - Serves: a blank or mistyped command reaches the profile today and fails as a silent spawn loop.
  - Gate: `cd shell/src-tauri && cargo test --lib sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile` → `1 passed`
  - evidence: docs/evidence/2026-12-27/configure-the-brain-sidecar/R2.md
- [x] R3 — When a valid `set_sidecar_config` save changes `sidecar_command` or
  `sidecar_args`, the shell shall emit `settings:changed` and the existing
  `brain_recycle_needed` path shall request exactly one brain recycle; a save with the same
  command and arguments shall emit the saved state without requesting a recycle, and a
  refused save shall emit nothing.
  - Serves: a saved sidecar change must take effect without relaunching the app, and a refused or unchanged save must not drop an in-flight ask.
  - Gate: `cd shell/src-tauri && cargo test --lib sidecar_config_save_recycles_brain_only_on_change` → `1 passed`
  - evidence: docs/evidence/2026-12-27/configure-the-brain-sidecar/R3.md
- [x] R4 — The PRD shall show the shipping Settings window with the Brain section's saved
  command and arguments fields in the dawn theme.
  - Serves: a review of a visible Settings change nobody can see
  - Gate: `test -s docs/evidence/2026-12-24/configure-the-brain-sidecar/ui-brain-settings.png` → exit 0
  - evidence: docs/evidence/2026-12-27/configure-the-brain-sidecar/R4.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same commands are
in `AGENTS.md` §4, runnable without the harness). A requirement that touches a surface the
baseline gate does not cover (Rust, the UI, packaging) names its own build command above
as well.

## 4. Visual

![The Settings window's Brain section showing the saved sidecar command and arguments fields](docs/evidence/2026-12-24/configure-the-brain-sidecar/ui-brain-settings.png)

## 5. Out of scope

- Bundling, freezing, downloading or auto-detecting Python or a virtualenv; packaging and
  `restore-the-shell-build` own the runtime, this makes the documented override reachable.
- A native file/folder picker for the command path, or exposing `ping_interval_secs`,
  environment variables and spawn logs in Settings.
- Changing the sidecar JSON-RPC protocol, spawn order, defaults, or the resting/refusal
  banner owned by `bring-the-brain-back`.
- Validating unrelated fields in `set_settings` or rejecting whole-profile saves.

## 6. History

- 2026-12-24 — PRD written from the README sidecar override instruction and the missing Settings rows on `origin/stage`.
- 2026-12-24 — Review follow-up: R2 now names relative/`~/` paths as refused and the bare-name refusal as pointing at an absolute path, reflecting the GUI `PATH` caveat.
- 2026-12-24 — Second review follow-up: R1 now requires and gates the help text covering the GUI `PATH`, absolute paths, no `~` expansion and whitespace-separated arguments.
- 2026-12-27 — R1 implemented: Settings → Models renders the Brain command/arguments rows with the GUI PATH/absolute-path/no-`~`/no-quoting help, saves through `set_sidecar_config`, adopts the returned profile, and restores the saved values with the shell's refusal sentence; gated by the new Playwright spec.
- 2026-12-27 — R2 implemented: the shell validates the sidecar command before writing (blank, relative/`~/`, missing, directory, non-executable and not-on-`PATH` refusals keep the saved profile), accepts absolute/bare executables and the bundled-brain default, and registers `set_sidecar_config`; gated by the new Rust validator test.
- 2026-12-27 — R3 implemented: `set_sidecar_config` announces a successful save through one seam that emits `settings:changed` once and nothing on refusal; the listener recycles the brain once when command or arguments changed and none when unchanged or refused; gated by the new Rust save/recycle test.
- 2026-12-27 — R4 implemented: the `brain-settings` capture group renders the shipping Settings window's Brain section with the saved sidecar command and arguments in the dawn theme; the evidence image is committed beside the R4 evidence file.
- 2026-12-31 — Northstar measured at `4` against target `4` after adding the missing `scripts/northstar/configure-the-brain-sidecar.sh` command; a valid Save brain now shows a cleared-on-edit saved status instead of silent success (test-first).
