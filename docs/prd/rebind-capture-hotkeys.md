---
feature: rebind-capture-hotkeys
branch: feat/rebind-capture-hotkeys
base: stage
rfc: docs/rfc/RFC-0024-rebind-capture-hotkeys.md
surface: ui
visual: true
order: 250
depends: []
---

# Rebind the capture shortcuts

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `README.md:42` ("You can rebind all three keys in Settings.") ·
  `shell/src-tauri/src/hotkeys.rs:19` (`ALL_ACCELERATORS` constants) ·
  `shell/src-tauri/src/lib.rs:469` (static registration) ·
  `shell/src-tauri/src/settings.rs:259-260`, `:286-287` (only PTT and dismiss are settings) ·
  `shell/ui/src/components/settings/SettingsWindow.tsx:1819-1837` (only two hotkey rows) ·
  `shell/ui/src/components/onboarding/types.ts:81`, `:92-96` (static onboarding keys) · RFC-0024

## 1. Problem

The README's Capture row tells a person the three capture shortcuts can be rebound in
Settings, and RFC-0002 §4.3 calls the hotkeys configurable:

```
$ grep -n "rebind all three" README.md
42:| **Capture** | <kbd>⌥⇧R</kbd> boxes a region. <kbd>⌥⇧W</kbd> takes the frontmost window. <kbd>⌥⇧F</kbd> takes the whole screen. You can rebind all three keys in Settings. |
```

But the shell hardcodes them and Settings owns only push-to-talk and dismiss:

```
$ grep -n "ALL_ACCELERATORS" shell/src-tauri/src/hotkeys.rs
19:pub const ALL_ACCELERATORS: [&str; 3] = ["Alt+Shift+R", "Alt+Shift+W", "Alt+Shift+F"];
$ grep -n "with_shortcuts" shell/src-tauri/src/lib.rs
469:        .with_shortcuts(hotkeys::ALL_ACCELERATORS)
$ grep -n "dismiss_hotkey\|ptt_hotkey" shell/src-tauri/src/settings.rs | head -4
259:    #[serde(default = "default_dismiss_hotkey")]
260:    pub dismiss_hotkey: String,
286:    #[serde(default = "default_ptt_hotkey")]
287:    pub ptt_hotkey: String,
```

Settings → Voice and answers draws only `Push-to-talk hotkey` and `Dismiss hotkey`
(`SettingsWindow.tsx:1819-1837`); no source file in `shell/ui/src` names a capture-hotkey
setting. The onboarding Accessibility why-line says `So ⌥⇧R works while you are inside
another app` (`types.ts:81`) and the Ready step renders the static
`REGISTERED_CAPTURE_ACCELERATORS[0]` (`ReadyStep.tsx:29-30,83`).

Cost: a person whose region, window or full-screen shortcut collides with another macOS app
cannot move it without editing code, even though the same Settings window already offers
working Change rows for PTT and dismiss. The onboarding preview then describes the fixed
defaults instead of what the shell actually registered.

## 2. Solution

Persist the three capture accelerators as `Settings` fields (`capture_region_hotkey`,
`capture_window_hotkey`, `capture_fullscreen_hotkey`) with the existing `Alt+Shift+R/W/F`
defaults, register the saved values at startup, and dispatch a fired shortcut to its capture
intent through that saved table. Add a capture-hotkey validator that refuses unmappable keys
and clashes with another capture slot, push-to-talk or dismiss, and have the existing PTT and
dismiss validators read the same saved capture fields instead of the hardcoded constants.
Expose three working Change rows in Settings → Voice and answers through the existing
`HotkeyRow` and `set_settings` path, and have onboarding read the saved keys from
`get_settings`. Changes apply on the next start, the same contract PTT and dismiss already
state.

| Rejected | Reason |
| --- | --- |
| Remove the README sentence instead of adding the controls | Leaves users with a real shortcut conflict no escape hatch, and RFC-0002 §4.3 already calls the hotkeys configurable |
| Make capture shortcuts live-rebind without restart | PTT and dismiss already require a restart; two contracts for global shortcuts add unregister/register races for no gain |
| One shared prefix setting for all three gestures | Cannot move one conflicting gesture and still needs per-gesture conflict checks against PTT/dismiss |
| Let a capture shortcut be unset | A capture gesture with no key is hidden functionality; every slot keeps one mappable key |
| Keep onboarding showing the defaults | It would keep telling a user to press a key the shell no longer registers |

## Northstar

- **Metric:** Count of the six guarantees that hold: each capture accelerator has a persisted default with round-trip and load collision normalize, the shell registers and dispatches the saved accelerators at startup, conflicts across capture/PTT/dismiss and unmappable keys are refused, Settings exposes three working rows that persist or roll back honestly, onboarding shows the saved capture accelerators, and the committed Settings image shows the three rows
- **Command:** `bash scripts/northstar/rebind-capture-hotkeys.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 6
- **Last measured:** not yet measured

## 3. Requirements

- [x] R1 — The shell `Settings` shall store `capture_region_hotkey`,
  `capture_window_hotkey` and `capture_fullscreen_hotkey` with defaults
  `Alt+Shift+R`, `Alt+Shift+W` and `Alt+Shift+F`, round-trip them through
  `get_settings`/`set_settings`, and on load normalize a blank or unmappable value back to
  that slot's default and resolve any collision with another capture slot, push-to-talk or
  dismiss deterministically (RFC-0024 §4.6) so the five loaded shortcuts are distinct.
  - The gate test shall assert defaults and round-trip, blank/unmappable fallback, a
    capture-vs-capture collision, a capture-vs-PTT and capture-vs-dismiss collision, and the
    `Alt+Shift+V`/blank-PTT/`Alt+Shift+R` step-3 re-walk from RFC-0024 §4.6, not round-trip
    alone.
  - Serves: capture shortcuts are compile-time constants, so a person cannot move a key that collides with another app.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_hotkeys_default_round_trip_and_normalize` → `1 passed`
- [x] R2 — At startup the shell shall derive the three capture accelerators from
  `configured_capture_accelerators(&Settings)` and map each configured accelerator back to
  its `CaptureIntent` (region, window, full screen) through
  `intent_for_configured_accelerator`, so a rebound key fires its own gesture after restart
  rather than matching fixed `r/w/f` letters.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R2.md
  - Serves: a saved shortcut must be the one the shell registers and the gesture it fires must follow its slot.
  - Gate: `cd shell/src-tauri && cargo test --lib configured_capture_hotkeys_dispatch_their_intents` → `1 passed`
- [x] R3 — When a capture accelerator is validated, the shell shall refuse a blank or
  unmappable chord and any chord that normalizes equal to another saved capture accelerator,
  the push-to-talk chord or the dismiss chord, with a plain sentence; the PTT and dismiss
  validators shall likewise refuse the saved capture accelerators.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R3.md
  - Serves: a clash would leave one gesture dead, and the current PTT/dismiss checks only know the old constants.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_hotkey_conflicts_cover_capture_ptt_and_dismiss` → `1 passed`
- [x] R4 — In **Settings → Voice and answers**, the UI shall draw `Capture region`,
  `Capture window` and `Capture full screen` hotkey rows from the saved settings; each row's
  Change control shall record a chord, validate it, persist the full settings through
  `set_settings`, show the existing "Applies on the next start." note, and keep the previous
  key on screen with the refusal sentence when validation or saving fails.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R4.md
  - Serves: the only Settings hotkey rows are PTT and dismiss, while README promises all three capture keys are rebindable.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts --grep "Capture hotkeys show saved chords and persist or refuse honestly"` → `1 passed`
- [x] R5 — The onboarding Ready step and the Accessibility permission reason shall show the
  saved capture accelerators from `get_settings` instead of the static `Alt+Shift+R/W/F`
  list, so a rebound region key is what setup tells the user to press.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R5.md
  - Serves: onboarding would keep naming the default keys after a rebind.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/onboarding-preferences.spec.ts --grep "Onboarding shows the saved capture hotkeys"` → `1 passed`
- [x] R6 — The PRD shall show **Settings → Voice and answers** with the three capture
  hotkey rows and their saved keycaps.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R6.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/rebind-capture-hotkeys/ui-capture-hotkeys.png` → exit 0
- [x] R7 — At startup the shell shall register each configured capture accelerator in its
  own `on_shortcut` slot through a `register_capture_accelerators(register)` helper that
  attempts all three slots even when one is refused, reports the refused chord in the
  helper's result and logs `ruoxi: capture hotkey ... register failed`, instead of passing
  the list to `Builder::with_shortcuts` whose first refusal aborts the plugin.
  · evidence: docs/evidence/2026-12-24/rebind-capture-hotkeys/R7.md
  - Serves: one key owned by another app must not take the other two capture gestures down at startup.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_hotkeys_register_each_slot_independently` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`. R1–R3 and R7 touch the Rust shell and name their own `cargo test --lib`
commands; R4–R5 touch the UI and name their Playwright specs; R6 names its image gate.

## 4. Visual

![Settings → Voice and answers showing the Capture region, Capture window and Capture full screen hotkey rows](docs/evidence/2026-12-24/rebind-capture-hotkeys/ui-capture-hotkeys.png)

The target image shows the shipping Settings window at the Voice and answers section with the
three capture shortcut rows between the PTT row and the Dismiss row, their saved keycaps
rendered and the "Applies on the next start." note visible.

## 5. Out of scope

- Live re-registration of global shortcuts without an app restart.
- Rebindable tray capture items or an unset/disabled capture shortcut.
- Changing the default `Alt+Shift+R/W/F` shortcuts.
- A generic shortcut editor for future actions beyond the three capture gestures.
- Windows/Linux native shortcut changes beyond the existing shared Tauri path.

## 6. History

- 2026-12-24 — R1 implemented: capture hotkey fields, defaults, round-trip and §4.6 load normalization; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R1.md`.
- 2026-12-24 — R7 implemented: per-slot capture accelerator registration helper reports and logs each refusal while attempting the other two slots; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R7.md`.
- 2026-12-24 — PRD written.
- 2026-12-24 — Review: R1 now covers load collision normalization and R2 pins startup registration to `configured_capture_accelerators(&Settings)` with per-shortcut failure logging; RFC-0024 §4.1 line ranges reconciled and §4.6 added.
- 2026-12-24 — Second review: R1's gate enumerates the §4.6 collision cases, R2 covers only the configured-table dispatch its test checks, per-slot independent registration and refusal logging moved to R7 with its own gate, and RFC-0024 §3/§4.1/§4.6/§5 line ranges and the §4.6 termination invariant were corrected.
- 2026-12-24 — R2 implemented: configured capture table, configured-table intent dispatch, and startup registration/dispatch from the saved accelerators; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R2.md`.
- 2026-12-24 — R3 implemented: capture-hotkey validator refusing blank/unmappable chords and collisions with other saved capture slots, PTT and dismiss; PTT/dismiss validators now read the saved capture fields; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R3.md`.
- 2026-12-24 — R4 implemented: Settings → Voice and answers draws Capture region, Capture window and Capture full screen rows from the saved settings, each validating through `validate_capture_hotkey` and persisting/rolling back through `set_settings`; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R4.md`.
- 2026-12-24 — R5 implemented: onboarding reads the saved region, window and full-screen capture accelerators from `get_settings`, shows all three on the Ready step and names the saved region chord in the Accessibility why-line; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R5.md`.
- 2026-12-24 — R6 implemented: added the `capture-hotkeys` capture group and committed Settings → Voice and answers with the three capture rows, saved keycaps and next-start note in both themes; evidence `docs/evidence/2026-12-24/rebind-capture-hotkeys/R6.md`.
