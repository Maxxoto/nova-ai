# RFC-0025 — Recycle the brain only when a setting changed what the sidecar reads at spawn

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle) — this RFC refines the shell's settings-change supervision path
- **Relates to:** [RFC-0007](RFC-0007-agent-brain.md) (the spawn-time LLM environment) · [RFC-0016](RFC-0016-bring-the-brain-back.md) (the resting banner and restart budget) · [RFC-0009](RFC-0009-privacy-offline.md) (the offline flag injected at spawn)
- **Covers (PRD):** [`docs/prd/keep-the-brain-running-on-setting-changes.md`](../prd/keep-the-brain-running-on-setting-changes.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — this tree at `origin/stage` `463861e3`, `cargo test --lib` and the QA debug-build log from issue #257
- **Milestone:** post-M3 — a repair to a promise the app already makes, ahead of every cosmetic item

---

## 1. Summary

The shell recycles the Python sidecar on **every** `settings:changed` event, so changing a preference the running sidecar never reads from its spawn environment still kills the process, flashes the resting banner and makes the next ask wait for a fresh spawn. The listener has no field check:

```
$ grep -rn "settings:changed" shell/src-tauri/src
shell/src-tauri/src/lib.rs:385:            tauri::Listener::listen(app, "settings:changed", |_event| {
shell/src-tauri/src/tray.rs:716:                        let _ = app.emit("settings:changed", &s);
shell/src-tauri/src/tray.rs:728:                        let _ = app.emit("settings:changed", &s);
shell/src-tauri/src/panel.rs:858:/// Deliberately no `settings:changed` emit and no `reposition`: the window
shell/src-tauri/src/settings.rs:647:    let _ = app.emit("settings:changed", &settings);
shell/src-tauri/src/settings.rs:744:    let _ = app.emit("settings:changed", &settings);
$ sed -n '383,387p' shell/src-tauri/src/lib.rs
            // Settings changes recycle the brain: offline/model/key are read
            // from the environment at spawn, so a flip must respawn to apply.
            tauri::Listener::listen(app, "settings:changed", |_event| {
                supervisor::request_brain_restart();
            });
```

Only `settings.rs` and `tray.rs` emit the event; the `panel.rs` hit is a comment recording the deliberate silence on drag persistence. No other module in `shell/src-tauri/src` emits it.

QA issue #257 toggled **Answer length** — a value `ask::with_answer_length` reads from the profile on each ask — and measured a sidecar recycle on every click: `ruoxi: brain settings changed — recycling sidecar`, then `brain resting (restarting)`, then a new `brain sidecar spawned (...)`. The log line comes from `supervisor.rs:372`; the epoch it watches is bumped by `request_brain_restart()` at `supervisor.rs:300`.

**The decision:** classify a settings change against the fields the sidecar reads at spawn (`offline`, `llm.base_url`, `llm.model`, `llm.vision_model`, `vault_path`, `sidecar_command`, `sidecar_args`, `ping_interval_secs`). Only a change to one of those requests a brain recycle; a per-use preference is saved and announced without touching the running sidecar. Explicit keychain paths keep their existing direct `request_brain_restart()` calls.

## 2. Motivation

- **A person changing a preference loses the assistant for a spawn.** `Answer length`, theme, layout, read-aloud, default scope, capture policy, push-to-talk and speech settings all emit `settings:changed` and all reach `supervisor::request_brain_restart()` (`lib.rs:385-387`). QA #257 saw the panel banner say *Ruoxi is resting — the assistant core is coming back* while the previous answer was still on screen, and `make-the-answer-length-count.md` §2 says the length travels with each `session.ask`, so no respawn was ever needed.
- **An ask started in that window pays the spawn latency.** `BrainLink` loses its online sidecar until `supervise_once` reaches the next iteration and spawns again (`supervisor.rs:316`, `:369-373`); the user's next question waits for Python startup instead of using the warm brain.
- **The quiet point protects the ask already streaming.** `supervise_once` checks the epoch only before popping the next request and `stream_ask` runs inline (`supervisor.rs:366-374`, `:438-456`), so a save during an answer does not kill that answer; the recycle lands after it, before the next ask. The cost is losing the warm sidecar between asks, not a dropped token.
- **The comment promises a narrower rule than the code implements.** `lib.rs:383-384` says offline/model/key are read from the environment at spawn; `llm.rs:88-107` shows the actual spawn environment is just those fields plus vault, while `tray.rs:710-730`, `settings.rs:647`, `:744` emit the event for every preference. A reviewer reading the comment cannot tell why a theme flip kills the sidecar.
- **The tray duplicates the trigger.** Pause Captures and Offline Mode each emit `settings:changed` (`tray.rs:716`, `:728`), so even a capture pause without Settings open recycles the brain through the same unconditional listener.
- **The fix must not go the other way.** Turning off the listener entirely would leave Offline Mode, the model endpoint or the vault path stuck in the old process environment until an app restart; those fields are genuinely read only at spawn (`llm.rs:92-107`, `supervisor.rs:963-975`).

## 3. Scope

### In

1. A pure classifier `settings::brain_recycle_needed(before: &Settings, after: &Settings) -> bool` that is true exactly when one of the spawn-read fields changes: `offline`, `llm.base_url`, `llm.model`, `llm.vision_model`, `vault_path`, `sidecar_command`, `sidecar_args`, `ping_interval_secs`.
2. One decision helper `supervisor::note_settings_change(last: &Mutex<Settings>, next: &Settings) -> bool` that compares against the last announced profile, updates the baseline, calls `request_brain_restart()` only when the classifier is true, and reports the decision.
3. The shell's `settings:changed` listener owns a baseline seeded from `settings::load` at setup and calls that helper; a payload that cannot be read as `Settings` is logged and recycles conservatively, while the event payload stays the `Settings` object the UI already consumes.
4. Unit tests covering every category of field — per-use preferences keep the epoch unchanged, every spawn-read field increments it, a repeated announcement of the same spawn-read value does not, and a silent `llm_save_config` write followed by a per-use announcement still leaves the epoch unchanged — plus the existing keychain recycles remaining green.
5. One captured image showing the result panel keeping its displayed answer with no resting banner while Answer length is toggled in Settings.

### Out

- **Changing the restart budget, backoff or pump loop** — RFC-0002 §4.7 and RFC-0016 own those; this RFC only decides when `request_brain_restart()` is called.
- **Changing the explicit keychain restart paths** — `search.rs:179`, `:196` and `llm.rs:62` request a recycle for credentials that never enter `Settings`; they stay direct calls.
- **Changing whether `llm_save_config` or `llm_clear_api_key` recycle the brain** — they stay silent and non-recycling; `llm_save_config` refreshes the listener baseline so its spawn-read write cannot misclassify a later per-use save.
- **Suppressing or reshaping `settings:changed`** — the Settings window and panel rely on the event (SettingsWindow.tsx:1302, App.tsx:695); the payload shape stays unchanged.
- **Debouncing or coalescing multiple recycles across generations** — the pump already recycles once at the next quiet point (`supervisor.rs:366-374`); its contract is untouched.
- **Settings UI copy, layout or new controls** — no visible control is added; the image proves the existing Answer length control no longer interrupts the panel.

## 4. Detailed Design

### 4.1 What the system does today

Every settings mutation that emits `settings:changed` reaches one unconditional listener (`lib.rs:383-387`). The emit sites are:

| Emit site | Change |
| --- | --- |
| `settings.rs:744` (`set_settings`) | every field saved by the Settings window, including `answer_length`, theme, layout, hotkeys, speech, store policy, launch-at-login, meeting summary, live context, annotations, watch |
| `settings.rs:647` (`set_vault_path`) | `vault_path` only |
| `tray.rs:716` (`pause_captures`) | pause switch |
| `tray.rs:728` (`offline_mode`) | offline switch |

The listener only calls `supervisor::request_brain_restart()` (`supervisor.rs:300-302`), which increments `BRAIN_EPOCH`; `supervise_once` loads settings at spawn (`supervisor.rs:316`), builds the sidecar command from `sidecar_command`/`sidecar_args` (`supervisor.rs:963-975`) with `llm::env_for_sidecar` (`llm.rs:78-120`) and breaks to respawn when the epoch differs at a quiet point (`supervisor.rs:366-374`).

`llm_save_config` (`llm.rs:118-145`) writes `llm.base_url`, `llm.model` and `llm.vision_model` through `settings::update` without emitting `settings:changed` or calling `request_brain_restart()`, and `llm_clear_api_key` (`llm.rs:147-160`) writes `llm.api_key_set` the same way. Those silent writes change spawn-read fields without an event, so the listener must refresh its stored baseline after them (`supervisor::sync_settings_baseline`); otherwise the next per-use event diffs against a stale baseline and recycles the brain. Their current silent, non-recycling behaviour stays unchanged.

The spawn-read fields are exhaustive by these three readers:

- `env_from_parts` (`llm.rs:88-120`): `offline`, `llm.base_url`, `llm.model`, `llm.vision_model`, `vault_path` (plus the Keychain API key and search key, which have their own explicit restart paths).
- `SidecarProcess::spawn` (`supervisor.rs:963-975`): `sidecar_command`, `sidecar_args`.
- `supervise_once`'s ping loop (`supervisor.rs:316-317`): `ping_interval_secs`.

Everything else in `Settings` (`settings.rs:250-342`) is read at the point of use by a command or UI pass: `answer_length` (`ask.rs`), `read_aloud` (`tts.rs`), `theme`, `panel_*`, `ptt_hotkey`, `dismiss_hotkey`, `pause_captures`, `default_scope`, `stt`, `tts`, `refresh`, store policy, `meeting_context_summary`, `launch_at_login`, `live_context`, `annotation`, `watch`, `needs_onboarding`, `search_key_set`, `llm.api_key_set`.

### 4.2 The decision

Use one pure diff over exactly the spawn-read fields at the `settings:changed` listener, and keep the last announced `Settings` so an event that repeats an already-seen spawn-read value is not treated as a change. Because `llm_save_config` and `llm_clear_api_key` write through `settings::update` without emitting the event, they call `supervisor::sync_settings_baseline` with the saved `Settings` after the write so the baseline matches the profile on disk without requesting a recycle; the next `settings:changed` is then diffed only for the change it announces.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Exempt `answer_length` in `lib.rs` | One `if` in the listener | The next per-use setting (theme, read aloud, pause captures) returns to the same bug; the rule stays a list of guesses |
| Call `request_brain_restart()` only from each command that owns a spawn-read field | Touch `set_settings`, `set_vault_path`, tray toggles and future emitters | Every new writer has to remember the rule; the central listener already sees all of them |
| Compare the output of `llm::env_for_sidecar` before/after | Reuses the spawn builder | Reads the Keychain on every settings event (a prompt can block), and misses `sidecar_command`, `sidecar_args` and `ping_interval_secs` |
| Stop recycling on settings changes and require an app restart | Delete the listener | Offline Mode, model endpoint and vault path would silently stop applying when saved, regressing a shipped promise |
| Hide the resting banner during a restart | UI-only change | The sidecar is still killed and the next ask still waits for a spawn; the disruption is hidden, not removed |

### 4.3 Measurement protocol

On the Apple M4 / macOS 26.0.1 build of this tree, one `cargo test --lib` run covers the classifier fixture: default `Settings` with one field changed per case; decision number is 0 for every per-use field and 1 for every spawn-read field. A regression fixture performs a silent `llm_save_config` write and then announces a per-use preference, expecting the epoch to stay unchanged. The live fixture is the QA debug build with an answer on the panel: open Settings and click Answer length Short → Normal → Short three times while reading the app log. Baseline from issue #257 is 1 `brain settings changed — recycling sidecar` and 1 new `brain sidecar spawned` line per click; the accepted result is 0 recycles and 0 new spawns across the three clicks, with the panel keeping its answer and no resting banner. The classifier gate and the visual gate are named in PRD §3 and mapped in §9.

### 4.4 Packaging

No new crate, feature flag, vendored library or binary. The change is inside the existing `shell` Rust binary, adds no dependency to `Cargo.toml`, and leaves the packaged artifact size unchanged.

### 4.5 Rollback

Revert `lib.rs`'s listener to the pre-change two-line unconditional call and delete the classifier/helper plus their tests. There is no profile-schema change, no new persisted field, and no migration: restoring the old listener returns the app to the §4.1 behaviour on the next build.

## 5. Interfaces and data structures

- `settings::brain_recycle_needed(before: &Settings, after: &Settings) -> bool` — pure comparison over `offline`, `llm.base_url`, `llm.model`, `llm.vision_model`, `vault_path`, `sidecar_command`, `sidecar_args`, `ping_interval_secs`; no Keychain read.
- `supervisor::note_settings_change(last: &std::sync::Mutex<Settings>, next: &Settings) -> bool` — compares `last` with `next`, replaces `last` with `next`, calls `request_brain_restart()` and returns true only when `brain_recycle_needed` is true.
- `supervisor::sync_settings_baseline(last: &std::sync::Mutex<Settings>, next: &Settings)` — replaces the baseline without requesting a recycle; `llm_save_config` and `llm_clear_api_key` call it after their silent `settings::update` write.
- Shared listener baseline — one `Mutex<Settings>` owned by `supervisor` so the listener and silent writers share it, seeded from `settings::load(app.handle())` before the listener is registered; the event payload continues to be the serialized `Settings` object.
- Existing `supervisor::request_brain_restart()` (`supervisor.rs:300`), `supervisor::brain_epoch()` test seam (`supervisor.rs:305-308`), and log line `ruoxi: brain settings changed — recycling sidecar` (`supervisor.rs:372`) are unchanged.
- Existing explicit restart calls in `search.rs:179`, `:196`, `llm.rs:62` remain direct calls and are not routed through the classifier.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A spawn-read field is missing from the classifier | User saves Offline Mode or model endpoint and the running sidecar keeps the old env until app restart | The spawn-read table in §4.1 is compared against `env_from_parts`, `SidecarProcess::spawn` and `supervise_once`; the fixture mutates every listed field and asserts a recycle |
| A Keychain key changes without a `Settings` field difference, so the classifier returns false | Saving a search key would stop reaching the new sidecar | Keep the explicit `request_brain_restart()` calls and the existing `search.rs` tests; classifier never owns credential changes |
| Listener receives a malformed or unknown payload | A bad event either crashes the callback or is silently ignored and leaves stale spawn env | Parse failure logs and requests a recycle conservatively instead of panicking or skipping |
| Baseline not seeded before the listener registers | App launch triggers an unnecessary spawn | Seed the mutex from `settings::load` inside setup before registering the listener; test an initial same-profile announcement returns false |
| A writer updates a spawn-read field without emitting `settings:changed` (`llm_save_config` writes `llm.base_url`, `llm.model`, `llm.vision_model` through `settings::update`) | The next per-use `settings:changed` diffs against a stale baseline and recycles, restoring the bug this RFC removes | `llm_save_config` and `llm_clear_api_key` call `sync_settings_baseline` after their `settings::update`; a test does a silent model-config write then a per-use announcement and asserts the epoch is unchanged |
| Two spawn-read saves arrive before the pump reaches its quiet point | One extra restart request | `BRAIN_EPOCH` is only an inequality check against the spawned epoch (`supervisor.rs:366-374`), so the pump still recycles once; no double spawn |
| UI loses a state update when `settings:changed` is not followed by a respawn | Theme, pause toggle or offline indicator stops updating | The event emission and payload are unchanged; only the listener's restart decision changes, and SettingsWindow.tsx:1302 / App.tsx:695 keep consuming the same payload |

## 7. Open questions

None. The field classification follows the existing spawn readers; if review finds a spawn-read field outside `Settings`, it belongs in the §4.1 table and the classifier test in the same change.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| [RFC-0002](RFC-0002-platform-shell.md) | RFC | current | Supervisor spawn/restart contract this listener refines |
| [RFC-0007](RFC-0007-agent-brain.md) | RFC | current | Defines the brain's spawn environment and per-request answer settings |
| [RFC-0016](RFC-0016-bring-the-brain-back.md) | RFC | current | Resting banner surface shown during a recycle |
| [RFC-0009](RFC-0009-privacy-offline.md) | RFC | current | Offline flag injected into the sidecar environment |
| `tauri` | crate | existing workspace `Cargo.toml` | Event listener and app handle; no new crate |
| `serde_json` | crate | existing workspace `Cargo.toml` | Deserializing the `settings:changed` payload already emitted by the shell |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Per-use preferences save and announce without requesting a recycle, including after a silent model-config write | `R1` | `cd shell/src-tauri && cargo test --lib settings::tests::per_use_change_keeps_the_brain_running` → `1 passed` |
| §4.1 / §4.2 | Spawn-read fields still request one recycle; explicit keychain paths untouched | `R2` | `cd shell/src-tauri && cargo test --lib settings::tests::spawn_read_change_recycles_the_brain` → `1 passed` |
| §3 In 5 | The panel keeps its answer with no resting banner across an Answer length toggle | `R3` | `test -s docs/evidence/2026-12-24/keep-the-brain-running-on-setting-changes/ui-panel.png` → exit 0 |

## 10. Milestone alignment

post-M3. This repairs a shipped preference path (`make-the-answer-length-count`) and the shared Settings save path, so it lands ahead of new UI surface work and has no dependency on RFC-0016's implementation; the two touch the same supervisor only at the restart request, which stays `request_brain_restart()`.

## 11. Changelog

- 2026-12-24 — RFC written with the PRD from QA issue #257 and the current `settings:changed` listener.
- 2026-12-24 — Review revision: recursive grep proof, quiet-point scope, three spawn readers, and listener baseline refresh after silent `llm_save_config`/`llm_clear_api_key` writes.
