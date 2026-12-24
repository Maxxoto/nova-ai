---
feature: keep-the-brain-running-on-setting-changes
branch: feat/keep-the-brain-running-on-setting-changes
base: stage
rfc: docs/rfc/RFC-0025-keep-the-brain-running-on-setting-changes.md
surface: shell
visual: true
order: 250
depends: []
---

# Keep the brain running when a preference changes

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #257 (`toggling Answer length recycles the brain and flashes resting banner`) · `shell/src-tauri/src/lib.rs:383-387` (unconditional `settings:changed` listener) · `shell/src-tauri/src/supervisor.rs:300` (`request_brain_restart`), `:366-374` (quiet-point recycle and log line) · `shell/src-tauri/src/settings.rs:647`, `:744` (emit sites) · `shell/src-tauri/src/tray.rs:716`, `:728` (tray emits) · `shell/src-tauri/src/llm.rs:78-120` (spawn environment) · `shell/src-tauri/src/supervisor.rs:963-975` (sidecar command env) · `docs/prd/make-the-answer-length-count.md:20-27` (the answer length travels with each ask) · RFC-0025

## 1. Problem

The shipped Settings window saves a preference and immediately recycles the assistant core, even when the running sidecar already reads that preference per request. QA issue #257 reproduced this on the Answer length control: clicking **Short** or **Normal** writes settings, emits `settings:changed`, and the unconditional listener requests a brain restart:

```
$ sed -n '383,387p' shell/src-tauri/src/lib.rs
            // Settings changes recycle the brain: offline/model/key are read
            // from the environment at spawn, so a flip must respawn to apply.
            tauri::Listener::listen(app, "settings:changed", |_event| {
                supervisor::request_brain_restart();
            });
```

The running app logged a sidecar recycle and respawn on every click:

```
ruoxi: brain settings changed — recycling sidecar
ruoxi: brain resting (restarting)
ruoxi: brain sidecar spawned (... pid Some(81947) ...)
```

The panel showed **Ruoxi is resting — the assistant core is coming back.** while the previous answer was still displayed, and the next ask waited for a fresh sidecar (`shell/src-tauri/src/supervisor.rs:366-374`). Answer length is not read from the spawn environment: it travels with each `session.ask` (PRD `make-the-answer-length-count` §2), so the recycle was pure interruption.

The same trigger covers every other preference save (`settings.rs:744`), the vault picker (`:647`), Pause Captures (`tray.rs:716`) and Offline Mode (`tray.rs:728`). The pump recycles at its quiet point (`supervisor.rs:366-374`), so an ask already streaming finishes, but the save still kills the warm sidecar right after it. Cost: a person changing theme, layout, read-aloud, default scope, capture policy or a hotkey loses the warm sidecar between asks, flashes the resting banner, pays Python startup latency on the next ask, and sees a warning that looks like the assistant crashed.

## 2. Solution

Tell the running sidecar apart from the saved profile: a preference the sidecar reads on use is persisted and announced to the UI without recycling the brain, while a change to a value the sidecar only receives in its spawn environment or command still recycles once at the supervisor's quiet point. The existing Settings and tray controls keep working, the panel keeps its answer without the resting banner across ordinary preference saves, and offline mode, vault path and sidecar command changes saved through the announced path still take effect on save; model-config saves (`llm_save_config`) stay on their current path. RFC-0025 carries the classifier and listener seam.

| Rejected | Reason |
| --- | --- |
| Skip the recycle only for Answer length | The next per-use preference (theme, read aloud, pause captures) restores the same interruption; the exception is a guess rather than a rule |
| Remove the `settings:changed` listener | Theme/offline/pause UI updates depend on the event, and Offline Mode, model endpoint and vault path would stop applying until app restart |
| Restart the brain from every spawn-read control and drop the central listener | Every current and future writer must remember the rule; the listener already sees all emitted saves |
| Just suppress the resting banner during a recycle | Hides the warning but still kills the sidecar and still makes the next ask wait for a spawn |
| Require quitting and reopening the app for every settings change | Regresses the shipped promise that saving a setting applies now |

## Northstar

- **Metric:** Count of sidecar recycles triggered by flipping a per-use preference (Answer length Short → Normal → Short with the panel open), measured as `brain settings changed — recycling sidecar` / new `brain sidecar spawned` lines in the app log
- **Command:** `bash scripts/northstar/keep-the-brain-running-on-setting-changes.sh` → one number on stdout, exit 0
- **Target:** 0
- **Last measured:** 0 — 2026-12-24

## 3. Requirements

- [x] R1 — When a preference the running sidecar reads on use is saved (including Answer length, Read aloud, theme, panel layout, push-to-talk and dismiss hotkeys, default scope, capture pause, speech settings, store policy, meeting summary, launch-at-login, live context, annotations and watch — whether or not a silent `llm_save_config` write changed spawn-read fields since the last announcement), the shell shall persist the value and emit `settings:changed` without requesting a brain recycle or spawning a new sidecar.
  - Serves: toggling Answer length — and every other per-use preference — recycles the brain and flashes the resting banner.
  - Gate: `cd shell/src-tauri && cargo test --lib settings::tests::per_use_change_keeps_the_brain_running` → `1 passed` · evidence: docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/R1.md
- [x] R2 — When a value read at sidecar spawn changes through an announced settings save (Offline Mode, LLM base URL, model or vision model, vault path, sidecar command, sidecar arguments or ping interval), the shell shall request exactly one brain recycle, while saving or clearing a Keychain search key keeps its existing recycle path and `llm_save_config` / `llm_clear_api_key` keep their current silent, non-recycling behaviour.
  - Serves: without a recycle, a saved offline flag, model endpoint or vault path would stay stuck in the old sidecar environment until app restart.
  - Gate: `cd shell/src-tauri && cargo test --lib settings::tests::spawn_read_change_recycles_the_brain` → `1 passed` · evidence: docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/R2.md
- [x] R3 — The PRD shall show the result panel keeping its displayed answer with no resting banner while Answer length is toggled in Settings.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/ui-panel.png` → exit 0 · evidence: docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/R3.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R2 touch the Rust shell and name their own `cargo test --lib` commands above, and `shell/src-tauri` must compile and pass `cargo test --lib`; R3 names its image gate.

## 4. Visual

![The result panel keeping its displayed answer with no resting banner while Answer length is toggled in Settings](docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/ui-panel.png)

The shipping result panel with an answer and the Settings Answer length control set to Normal, with no resting banner and the sidecar log showing no recycle across the toggle.

## 5. Out of scope

- Changing the supervisor's restart budget, backoff or quiet-point policy (RFC-0002 §4.7 and RFC-0016).
- Changing whether model-config saves (`llm_save_config`, `llm_clear_api_key`) recycle the brain; they stay silent and non-recycling, and `llm_save_config` refreshes the listener baseline so its spawn-read write cannot misclassify a later per-use save.
- Changing the payload or name of the `settings:changed` event consumed by the Settings window and panel.
- Adding or restyling any Settings control, copy, tab or menu item.
- Altering the sidecar's spawn environment variable names or the sidecar process itself.

## 6. History

- 2026-12-24 — PRD written with RFC-0025 from QA issue #257 and the unconditional `settings:changed` recycle.
- 2026-12-24 — Review answered: recursive emitter grep, quiet-point wording, three spawn-read readers, and `llm_save_config` baseline refresh so its silent spawn-read write cannot stale the classifier.
- 2026-12-24 — R1 landed: `settings::brain_recycle_needed`, the listener baseline helper and `llm_save_config`/`llm_clear_api_key` silent baseline refresh; per-use saves leave the brain epoch untouched.
- 2026-12-24 — R2 landed: every spawn-read field requests exactly one recycle on change (repeated announcements do not), and the silent LLM config/key helpers stay non-recycling while the explicit keychain path remains.
- 2026-12-24 — R3 landed: the `brain-running` capture group renders the shipping panel keeping its answer with no resting banner beside Settings → Voice and answers on Answer length Normal in both themes, and the PRD embeds the image.
- 2026-12-24 — Northstar measured 0 recycles against target 0: added the missing
  checked-in command `scripts/northstar/keep-the-brain-running-on-setting-changes.sh`
  and its Short → Normal → Short listener-path fixture, and audited the Answer length
  control through the passing Playwright Settings test
  (`docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/northstar.md`).
