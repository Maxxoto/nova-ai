# RFC-0033 — Configure the brain sidecar in Settings with validated path and arguments

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform shell) — this RFC refines the sidecar spawn configuration it describes
- **Relates to:** [RFC-0025](RFC-0025-keep-the-brain-running-on-setting-changes.md) (settings changes that recycle the brain; this RFC reuses its spawn-read classifier and listener) · [RFC-0016](RFC-0016-bring-the-brain-back.md) (resting banner when the sidecar cannot come back)
- **Covers (PRD):** [`docs/prd/configure-the-brain-sidecar.md`](../prd/configure-the-brain-sidecar.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — `origin/stage` `e628fba9` working tree, debug build
- **Milestone:** post-M3 — a refinement to the shipped Settings window and the documented sidecar override

---

## 1. Summary

Settings already carries the sidecar command and its arguments through its type, defaults
and normalizer, and the shell stores, validates nothing, and spawns them; but no Settings
control renders them, so a person following the README's own instruction to point the app
at a virtualenv has to hand-edit `settings.json` and gets no refusal for a wrong path.

```text
$ git grep -n "sidecar_command" origin/stage -- shell/ui/src
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:106:  sidecar_command: string;
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:150:  sidecar_command: "python3",
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:530:    sidecar_command:
origin/stage:shell/ui/src/components/settings/SettingsWindow.tsx:531:      typeof record.sidecar_command === "string" ? record.sidecar_command : DEFAULT_SETTINGS.sidecar_command,
```

The README tells the person to do it (`README.md:424-425`: “Set `sidecar_command` to your
virtualenv”) and `shell/README.md:23-26` says to override it in `settings.json`, while
`shell/src-tauri/src/settings.rs:308-313` defines the fields and `supervisor.rs:419-443`
uses them. Nothing checks the command before it is written: `settings.rs:526` normalizes
enums and hotkeys but never `sidecar_command` or `sidecar_args`, and `set_settings` at
`settings.rs:927-953` replaces the whole profile without validation. A blank or mistyped
command therefore lands on disk, and `supervisor.rs:440-442` logs
`ruoxi: brain sidecar failed to spawn: …` and retries five times in the background
(`supervisor.rs:32`), with the only explanation in the app log.

**The decision:** add a Settings → Models “Brain sidecar” block with a command path and an
arguments field, saved through one new validated command `set_sidecar_config` (modelled on
`set_vault_path` at `settings.rs:834-848`) that refuses blank, missing, directory or
non-executable commands with a plain sentence before writing the profile; the existing
`settings:changed` listener and `brain_recycle_needed` classifier (`settings.rs:642-651`)
then recycle the sidecar when the saved command or arguments actually changed.

## 2. Motivation

- **A person on a second Mac is told to set a value no surface lets them set.** The README
  known-gaps section says "Set `sidecar_command` to your virtualenv" (`README.md:424-425`)
  and the shell README says to override it in `settings.json` (`shell/README.md:23-26`);
  the Settings window already parses the fields (`SettingsWindow.tsx:106-108`, `:150-152`,
  `:530-536`) but draws no row for them.
- **A mistyped command costs a silent restart loop.** `set_settings` stores any string
  (`settings.rs:927-953`), the supervisor spawns it (`supervisor.rs:435`), logs only to
  the app log on failure (`supervisor.rs:440-442`) and burns the five-restart budget
  (`supervisor.rs:32`) before the resting banner appears.
- **The default must keep preferring the frozen brain.** `sidecar_is_default()` at
  `settings.rs:40-43` is what lets the packaged app substitute `resources/brain/brain`
  (`supervisor.rs:423-431`); an editor that canonicalises `python3` to `/usr/bin/python3`
  would silently disable that preference.
- **RFC-0025 already treats these fields as spawn-read.** `brain_recycle_needed`
  (`settings.rs:642-651`) includes `sidecar_command` and `sidecar_args`, so a validated
  save can reuse the existing recycle path instead of inventing a restart route.

## 3. Scope

### In

1. One pure validator in `shell/src-tauri/src/settings.rs` for command and arguments:
   trim the command, reject empty, resolve a bare name on `PATH` or accept an absolute
   path, require an existing regular executable file, and accept the exact default
   `python3 -m app.interfaces.sidecar` when a staged bundled brain exists.
2. One new Tauri command `set_sidecar_config(app, command, args) -> Result<Settings,
   String>` that validates before writing, persists through the existing locked `update`,
   emits `settings:changed`, and leaves the saved profile untouched on refusal; register
   it in `lib.rs` beside `set_settings`.
3. A “Brain” section in the Settings window with a command field, an arguments field
   (whitespace-separated tokens, default `-m app.interfaces.sidecar`), a Save control, the
   saved state shown after reopening, and the shell's refusal sentence with the previous
   saved values restored when the save is refused.
4. A Playwright spec for the rows' render/save/refusal/restore path and a Rust unit test
   for validation plus the one-recycle-on-change rule.
5. Evidence image of the shipping Settings window with the saved Brain section and a
   northstar script counting the shipped guarantees.

### Out

- Bundling, freezing or downloading Python, or detecting an existing virtualenv
  automatically; `restore-the-shell-build` and packaging own the runtime, this only makes
  the documented override reachable.
- A native folder chooser for the command path; a path field matches the existing vault
  row and adds no Tauri dialog dependency.
- Exposing `ping_interval_secs`, environment variables, or a live spawn-error log in the
  Settings window; the resting banner and tray own spawn failure reporting
  (`bring-the-brain-back`).
- Changing the sidecar JSON-RPC protocol, the spawn argument order, or the default
  `python3 -m app.interfaces.sidecar` values.
- Editing `set_settings` to validate every profile the UI sends; the dedicated command
  keeps existing whole-profile saves and their tests untouched.

## 4. Detailed Design

### 4.1 What the system does today

| Moment | Today | Evidence |
| --- | --- | --- |
| profile fields exist | `sidecar_command: String`, `sidecar_args: Vec<String>`, `ping_interval_secs: u64` with `python3` and `["-m","app.interfaces.sidecar"]` defaults | `shell/src-tauri/src/settings.rs:29-35`, `:308-313` |
| Settings knows the fields | typed, defaulted and normalised in the window state, never rendered in JSX | `shell/ui/src/components/settings/SettingsWindow.tsx:106-108`, `:150-152`, `:530-536` |
| whole-profile save | `set_settings` replaces the profile with whatever the UI sends; `normalize` does not check the sidecar fields | `shell/src-tauri/src/settings.rs:927-953`, `:526-620` |
| spawn | prefers the bundled brain only while `sidecar_is_default()`, otherwise runs `Command::new(sidecar_command).args(sidecar_args)` | `shell/src-tauri/src/supervisor.rs:419-443`, `:1053-1064`, `settings.rs:40-43` |
| failure | logs `ruoxi: brain sidecar failed to spawn: {e}` and retries up to `MAX_RESTARTS = 5` | `shell/src-tauri/src/supervisor.rs:440-442`, `:32` |
| recycle path | `brain_recycle_needed` already includes both fields; the state-change listener observes `settings:changed` | `shell/src-tauri/src/settings.rs:642-651`, RFC-0025 §4.1 |
| validated-save precedent | `set_vault_path` validates, updates the locked profile, emits `settings:changed`, returns `Settings` | `shell/src-tauri/src/settings.rs:834-848` |

### 4.2 The decision

Add one validated command and one Settings section: `validate_sidecar_config` (pure)
checks the trimmed command and argument list, `set_sidecar_config` calls it before the
locked `update`, emits `settings:changed` on success and returns the saved profile; the
Settings window draws the saved command and whitespace-joined arguments, saves through
`set_sidecar_config`, and adopts the returned profile or restores the previous values
with the refusal sentence.

Validation rules:

- Trim the command. An empty command is refused with
  `sidecar command is empty — enter the Python executable, for example /path/.venv/bin/python`.
- A command that contains a path separator `/` (or `\` on Windows) is classified as a
  path and must be absolute according to `Path::is_absolute` semantics for the host OS;
  a relative path (including `~/…`, which is not tilde-expanded) is refused with
  `sidecar command must be an absolute path: <path>` instead of being resolved against
  the app's working directory, which differs between `tauri dev` and a packaged launch.
  An absolute path must exist, be a regular file (not a directory) and be executable
  (`mode & 0o111 != 0` on Unix). Each failure names the path and the reason
  (`sidecar command does not exist: …`, `sidecar command is not a file: …`,
  `sidecar command is not executable: …`).
- A bare command name is searched on `PATH` using `std::env::split_paths`; found entries
  must pass the same regular/executable checks, and a miss is refused with
  `sidecar command not found on PATH: <name> — use an absolute path`. The check runs in
  the GUI app's inherited environment, which on macOS omits terminal-only entries such
  as Homebrew and pyenv, so a bare name that works in a terminal may be refused; the
  refusal sentence therefore points at an absolute path, and the field help text says so:
  it states that a bare name is resolved on the GUI `PATH` (which may differ from the
  terminal's), that paths must be absolute, that `~` is not expanded, and that arguments
  are whitespace-separated without quoting.
- When the trimmed command is `python3` and the UI-split arguments equal `-m` and
  `app.interfaces.sidecar` and a bundled brain file exists at
  `resource_dir()/brain/brain`, the config is accepted without a `python3` on `PATH`, so
  the packaged default remains savable on a Python-free Mac.
- Arguments are owned by the UI: it splits the field on ASCII whitespace and sends
  `args: Vec<String>` already split, no shell quoting or expansion interpreted, and an
  empty argument list is allowed (the command alone may be a launcher). The validator
  drops empty tokens and trims each argument. The command keeps the person's typed
  spelling (`python3` stays `python3`) so `sidecar_is_default()` still selects the
  bundled brain.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Validate inside `set_settings` for every whole-profile write | Touches every settings save and breaks tests that round-trip synthetic commands such as `python3.12` | A dedicated command matches `set_vault_path`'s precedent and validates only the row that can produce an edited command |
| Resolve and store the canonical absolute command | Replaces `python3` with `/usr/bin/python3` or a Homebrew path | `sidecar_is_default()` compares the literal `python3`; canonicalising disables the packaged frozen-brain substitution |
| Add a Tauri dialog/folder picker dependency | New plugin and capability in the bundle | A path field removes the manual JSON edit with zero new packaging, and the vault row already uses the same shape |
| Auto-detect a venv under the repo | Guesses a runtime the user did not pick and expires when the folder moves | Explicit saved path is the contract the README already documents |
| Refuse every save while offline or while a source exists on disk | Extra policy rules | Only the executable's existence/executability is knowable without spawning; runtime failures remain the supervisor's banner |

### 4.3 Measurement protocol

On this Mac, count the four guarantees in the PRD's northstar command
`scripts/northstar/configure-the-brain-sidecar.sh`: (1) the Playwright spec proves the
Brain rows render saved values, call `set_sidecar_config`, and restore/report a refusal;
(2) the Rust test `sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile`
passes; (3) the Rust test `sidecar_config_save_recycles_brain_only_on_change` passes; (4)
the shipping Settings evidence image exists. Each leg runs deterministically with no
network and no sleep; the command prints the count on stdout and exits 0 only at 4.

### 4.4 Packaging

No new crate, no Tauri plugin, no binary or asset change. The command and validator ship
in the existing Rust shell; the two rows ship in the existing `shell/ui` bundle; the
Settings capture uses the existing Playwright harness.

### 4.5 Rollback

Revert the PR. A profile that holds a saved command remains valid JSON; to return to the
defaults by hand, delete `sidecar_command` and `sidecar_args` from `settings.json` (a
fresh load reads the `python3 -m app.interfaces.sidecar` defaults). No schema migration or
new field exists to undo.

## 5. Interfaces and data structures

- `pub fn validate_sidecar_config(command: &str, args: &[String], bundled_brain: bool) -> Result<(String, Vec<String>), String>` in `shell/src-tauri/src/settings.rs` — trims the command, trims and drops empty argument tokens (the UI has already split them), applies §4.2 rules; returns the spelling and arguments to store.
- `#[tauri::command] pub fn set_sidecar_config(app: tauri::AppHandle, command: String, args: Vec<String>) -> Result<Settings, String>` — validates before `update`, emits `settings:changed`, returns the saved `Settings`; added to `invoke_handler` in `shell/src-tauri/src/lib.rs`.
- Refusal sentences: `sidecar command is empty — enter the Python executable, for example /path/.venv/bin/python`; `sidecar command must be an absolute path: <path>`; `sidecar command does not exist: <path>`; `sidecar command is not a file: <path>`; `sidecar command is not executable: <path>`; `sidecar command not found on PATH: <name> — use an absolute path`.
- UI state/command: Settings window calls `invokeTauriAsync("set_sidecar_config", { command, args })`; reads `sidecar_command`/`sidecar_args` from the existing `get_settings` payload and `settings:changed` event; no new persisted field.
- Failure log (existing, unchanged): `ruoxi: brain sidecar failed to spawn: {e}`.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A stale Settings write from another row drops the just-saved sidecar config | `setField` sends the whole profile from `settingsRef` | The command emits `settings:changed` with the returned `Settings`; the window's existing listener updates `settingsRef`, and the save handler adopts the returned `Settings` before clearing the unsaved note |
| A bare name that works in the terminal (`python3.12`, a pyenv or Homebrew interpreter) is refused by the GUI's narrower `PATH` | A person pastes a bare interpreter name that fails the app's lookup | Refusal says to use an absolute path and field help text warns the GUI `PATH` differs from the terminal; an absolute path is accepted directly |
| A relative or `~`-prefixed path depends on the launch working directory or tilde expansion | `~/.venv/bin/python` or `.venv/bin/python` passes in `tauri dev` and fails in the bundle, or vice versa | Relative paths (including `~/…`) are refused with `sidecar command must be an absolute path: <path>`; no tilde expansion is implied |
| `/usr/bin/env`-style launchers or system Python on a Homebrew Mac | A saved path resolves but the spawned process fails | Validation checks what it can without spawning; the supervisor's existing log and resting banner report runtime failure, and this RFC does not promise runtime typechecking |
| Bare `python3` not found on a Python-free packaged Mac | Saving the untouched default would be refused | The bundled-brain exception in §4.2 accepts the exact default when `resource_dir()/brain/brain` exists; a non-default command still requires a real executable |
| Argument splitting surprises a path with spaces | A token splits at the space | The documented arguments are `-m app.interfaces.sidecar`; path spaces belong in the command field which is not split. The UI splits the arguments field on ASCII whitespace, sends `args: Vec<String>`, and the help text says whitespace-separated and quotes are not interpreted |
| Validation changes the stored value or triggers unnecessary recycles | Saving the same values restarts the sidecar or rewrites `python3` | Store the trimmed user spelling, and compare before/after with `brain_recycle_needed`; unchanged config emits no changed spawn-read field and requests no recycle |
| Windows executable checks | Unix mode bits do not exist | On non-Unix, accept an existing regular file for a path/bare resolution and classify paths by `Path::is_absolute` (both `\` and `/` separators); the Unix executable-bit check is `#[cfg(unix)]` |

## 7. Open questions

1. Should a later PRD add a native file picker beside the command field? — The owner can decide after this reaches real users; a text row matches the vault row today and adds no dependency.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| RFC-0025 settings listener | RFC | implemented on `stage` | `settings:changed` → `brain_recycle_needed` already recycles on sidecar field changes |
| `set_vault_path` validated-save pattern | internal | `shell/src-tauri/src/settings.rs:834-848` | Same validate-before-update/emit/return shape, no new machinery |
| Tauri command macro / Playwright harness | existing build tools | unchanged | Existing command and UI test infrastructure |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 | Settings → Brain rows render the saved command/arguments, save through `set_sidecar_config`, and restore the previous values with the shell refusal | `R1` | `pnpm --dir shell/ui exec playwright test tests/sidecar-settings.spec.ts --grep "the Brain section saves or refuses the sidecar command"` → `1 passed` |
| §4.2, §5 | Shell validator refuses empty/relative/missing/directory/non-executable/not-on-PATH commands and leaves the saved profile unchanged; accepts absolute executable and bare PATH name; preserves the typed spelling and bundled default | `R2` | `cd shell/src-tauri && cargo test --lib sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile` → `1 passed` |
| §4.2, §6 | A valid changed save emits `settings:changed` and requests one recycle via `brain_recycle_needed`; an unchanged save requests none | `R3` | `cd shell/src-tauri && cargo test --lib sidecar_config_save_recycles_brain_only_on_change` → `1 passed` |
| §4.3 | The shipping Settings window shows the Brain section with saved values in the PRD visual | `R4` | `test -s docs/evidence/2026-12-24/configure-the-brain-sidecar/ui-brain-settings.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement. It unblocks the README's "Run the unsigned DMG on another Mac"
instruction (`README.md:424-426`) and gives the packaging work (`restore-the-shell-build`)
a reachable override while a frozen runtime is absent. It does not change the milestone
order or depend on `bring-the-brain-back`, though it emits into the same existing listener.

## 11. Changelog

- 2026-12-24 — RFC written from the README sidecar override instruction and the missing Settings rows on `origin/stage` `e628fba9`.
- 2026-12-24 — Review follow-up: require absolute paths (refuse relative and `~/…`), note the GUI `PATH` caveat and point the refusal at an absolute path, and assign argument splitting to the UI with the validator filtering empty tokens.
- 2026-12-24 — Second review follow-up: classify paths per OS via `Path::is_absolute` (including Windows `\`), require the field help text to cover the GUI `PATH`, absolute/no-`~` rules and whitespace arguments, align argument terminology, and replace "pip-installed Python" with pyenv/Homebrew.
