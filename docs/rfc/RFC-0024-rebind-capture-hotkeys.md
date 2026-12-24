# RFC-0024 — Make the three capture shortcuts persisted, validated settings

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle)
- **Relates to:** [RFC-0011](RFC-0011-memory-surface-and-input.md) (extends D3's conflict rules to three configurable capture shortcuts) · [RFC-0017](RFC-0017-honour-the-pause-switch.md) (the paused-capture caveat is unchanged)
- **Covers (PRD):** [`docs/prd/rebind-capture-hotkeys.md`](../prd/rebind-capture-hotkeys.md)
- **Measured on:** macOS 26.0.1 on Apple M4 (automation Mac), source tree at `origin/stage` `a35ee53d`, 2026-12-24
- **Milestone:** post-M2 — an improvement to a shipped feature

---

## 1. Summary

README promises that the three capture shortcuts are rebindable
(`README.md:42`: "You can rebind all three keys in Settings."), and RFC-0002 §4.3 calls the
hotkeys "default, configurable". Today they are compile-time constants:
`shell/src-tauri/src/hotkeys.rs:19` fixes
`ALL_ACCELERATORS = ["Alt+Shift+R", "Alt+Shift+W", "Alt+Shift+F"]`, `lib.rs:469` registers
that array directly with the global-shortcut plugin, and `Settings` stores only
`ptt_hotkey` and `dismiss_hotkey` (`shell/src-tauri/src/settings.rs:259-260`, `:286-287`).
Settings draws only those two `HotkeyRow`s (`shell/ui/src/components/settings/SettingsWindow.tsx:1819-1837`),
the onboarding preview prints the static list (`shell/ui/src/components/onboarding/types.ts:92-96`),
and the Accessibility why-line still says `So ⌥⇧R works while you are inside another app`
(`types.ts:81`).

**The decision:** give each capture gesture its own string setting with the shipped
`Alt+Shift+R/W/F` defaults, register those configured strings at startup and dispatch an
event through the configured accelerator table rather than the fixed letter table, add a
capture-hotkey validator covering clashes with each other, push-to-talk and dismiss, and
render three working change rows in Settings that feed the same `set_settings` path. The
onboarding shortcuts preview reads the saved values too.

## 2. Motivation

- **A person whose capture shortcut conflicts with an app has no escape hatch.** macOS
  apps and window managers take `⌥⇧R/W/F`; the Settings window has Change rows for PTT and
  dismiss but no row for the three capture keys, so the only way to move them is a code
  edit. Cost: a capture gesture that cannot fire, or one that steals another app's key.
- **README and RFC-0002 both describe a control that does not exist.** A person following
  the Capture row in README opens Settings and finds nothing to rebind, which is a support
  question and a broken promise.
- **Conflict validation is already lying about the capture table.** `validate_ptt_hotkey`
  (`hotkeys.rs:214-229`) checks against the hard-coded `ALL_ACCELERATORS` (`hotkeys.rs:19`).
  Once capture keys
  can change, refusing a PTT/dismiss key that used to be a default but is no longer saved
  blocks a free chord, while allowing a PTT key equal to a newly saved capture key makes one
  gesture dead.
- **Onboarding would describe the defaults after a rebind.** `ReadyStep.tsx:29-30,83` and
  the Accessibility why-line keep speaking `Alt+Shift+R/W/F` when the shell registers
  something else, the same drift class QA #244 reported for the meeting pill's shortcut.

## 3. Scope

### In

1. Three persisted `Settings` fields — `capture_region_hotkey`,
   `capture_window_hotkey`, `capture_fullscreen_hotkey` — each defaulting to the existing
   `Alt+Shift+R/W/F`, normalised on load, and round-tripping through `get_settings` /
   `set_settings`.
2. Startup registration of the configured capture accelerators, with the handler mapping a
   fired shortcut back to its `CaptureIntent` through the configured table instead of the
   fixed `r/w/f` letters.
3. A `validate_capture_hotkey` shell command that refuses an unmappable accelerator and any
   collision with another capture slot, push-to-talk or dismiss; the existing PTT and dismiss
   validators read the saved capture fields instead of the constants.
4. Three Settings → Voice and answers rows (`Capture region`, `Capture window`,
   `Capture full screen`) that record a chord, call the validator, save the full settings
   via `set_settings`, show the existing "Applies on the next start." note, and keep the
   previous key with the refusal sentence when validation or saving fails.
5. The onboarding Ready shortcut list and Accessibility why-line reading the saved capture
   accelerators from `get_settings`.
6. A northstar script counting the six shipped guarantees and deterministic tests for each.

### Out

- **Live re-registration without restart:** PTT and dismiss already say "Applies on the
  next start" and register once in `lib::run`; making capture shortcuts hot-swap alone would
  create two different contracts for global shortcuts.
- **Rebinding the tray capture items or deleting a shortcut:** the three capture gestures
  keep one accelerator each; "unset" is not a supported state because a capture feature with
  no key is a hidden feature.
- **Windows/Linux native shortcut behaviour beyond the shared Tauri shortcut path:** the
  setting and validation are platform-neutral; the Windows registration is unchanged in
  shape.
- **Changing the defaults or the pause/offline gates:** `Alt+Shift+R/W/F` stay the shipped
  defaults, and RFC-0017's paused-capture refusal is untouched.
- **A generic shortcut customization screen for every future action:** only the three
  capture gestures get rows here.

## 4. Detailed Design

### 4.1 What the system does today

- `hotkeys.rs:19` is the single source of the capture shortcuts; `accelerator(intent)`
  (`:45-51`) and `intent_from_accelerator` (`:68-82`, over the shared `accelerator_tokens`
  normalization at `:57-66`) read the same `r/w/f` tokens.
- `lib.rs:464-481` builds the global-shortcut plugin with
  `.with_shortcuts(hotkeys::ALL_ACCELERATORS)` and maps `shortcut.to_string()` through
  `intent_from_accelerator`. The plugin's setup loops `manager.register(shortcut)?` over the
  builder's list (`tauri-plugin-global-shortcut-2.3.2/src/lib.rs:401-410`), so the first
  refused accelerator aborts the plugin and startup. The dismiss shortcut is registered
  separately through `app.global_shortcut().on_shortcut(...)` in `lib.rs:392-437` from
  `settings.dismiss_hotkey`, logs a refusal and lets the app continue; PTT reads
  `settings.ptt_hotkey` (`lib.rs:225`).
- `Settings` (`settings.rs:250-342`) has `dismiss_hotkey` and `ptt_hotkey` only.
  `Settings::normalize` (`settings.rs:347-433`) falls back to `default_ptt_hotkey()` when
  `ptt_keycode` cannot map the stored value; there is no capture slot to normalize.
- `hotkeys::validate_ptt_hotkey` (`:214-229`) rejects the constants in `ALL_ACCELERATORS`;
  `validate_dismiss_hotkey` (`:242-249`) rejects the same constants plus the saved PTT key.
- `SettingsWindow.tsx:104-105` mirrors only `ptt_hotkey` and `dismiss_hotkey` in its
  `Settings` type, and `:1819-1837` renders only the two `HotkeyRow`s. `HotkeyRow` already
  implements chord capture, Escape cancel, inline error feedback and saving
  (`:929-1100`).
- Onboarding fetches `get_settings` for `ptt_hotkey` (`OnboardingRitual.tsx:79-94`) but
  `ReadyStep` imports `REGISTERED_CAPTURE_ACCELERATORS[0]` (`ReadyStep.tsx:29-30`) and
  `PermissionStep` renders the static `why` string (`types.ts:81`).

### 4.2 The decision

Make the three capture accelerators settings, register the configured values at startup, and
validate every global shortcut against the saved set.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep the three capture accelerators hardcoded and remove the README sentence | One doc edit | Removes a useful escape hatch for a real key conflict and contradicts RFC-0002 §4.3's configurable table |
| Re-register capture shortcuts live on save | New unregister/register race against in-flight gestures | PTT and dismiss already require a restart; one contract for global keys is simpler and avoids a half-applied shortcut set |
| Store only a single "capture prefix" so users change one modifier | One setting | Does not let a user move one gesture out of a conflicting chord, and conflicts with PTT/dismiss still need a per-gesture table |
| Keep the PTT/dismiss validators checking `ALL_ACCELERATORS` | No changes there | Refuses keys the user no longer binds and accepts a PTT key equal to a saved capture key |
| Derive intent from the shortcut's letter instead of the saved slot | No settings-table lookup | A rebound key (e.g. `Ctrl+Shift+1` for region) would not match `r/w/f`; the intent must come from the configured slot |

### 4.3 Measurement protocol

The northstar command counts six guarantees on this Mac with deterministic Rust and
Playwright tests plus the committed Settings image: the defaults and round-trip normalize
including the §4.6 collision cases (`cargo test --lib capture_hotkeys_default_round_trip_and_normalize`),
the configured table dispatches each intent (`configured_capture_hotkeys_dispatch_their_intents`)
and registers each slot independently (`capture_hotkeys_register_each_slot_independently`),
conflicts are refused across capture/PTT/dismiss (`capture_hotkey_conflicts_cover_capture_ptt_and_dismiss`),
the Settings rows persist and roll back (`settings-controls.spec.ts`), onboarding shows the
saved region key (`onboarding-preferences.spec.ts`), and the image exists. No timing claim
is made; each check is pass/fail.

### 4.4 Packaging

No new crate, binary or asset. The settings JSON schema gains three optional string keys with
serde defaults, so an existing profile loads unchanged and writes the defaults back on the
next save. Settings UI gains three existing `HotkeyRow` instances; no new window or route.

### 4.5 Rollback

Remove the three fields and their three `HotkeyRow`s, restore the static
`.with_shortcuts(hotkeys::ALL_ACCELERATORS)` registration at `lib.rs:469` and the fixed
intent table, and drop the new validation command. A user who wants the
old behavior can set the three fields to `Alt+Shift+R/W/F`; unknown or blank values already
normalize back to those defaults, so clearing the keys in `settings.json` is the manual
rollback.

### 4.6 Load-time collision normalization

`Settings::normalize` runs on every read (`settings.rs:544`), so a hand-edited file cannot
leave two gestures sharing one chord. It resolves in a fixed order and logs each replaced
value with `ruoxi: ...` once per field per process (a `OnceLock` guard around the log line):
normalize is pure and does not rewrite `settings.json`, so repeated loads and Settings
validation reads do not repeat the line.

1. Walk the capture slots in Region → Window → Fullscreen order. A slot whose value is blank
   or unmappable takes its own default (`Alt+Shift+R/W/F`); a slot whose value equals an
   already accepted capture slot takes the first free chord among its own default followed by
   the other two capture defaults in Region → Window → Fullscreen order. At most two chords
   are accepted before each slot, so one of the three defaults is always free.
2. Normalize push-to-talk and dismiss in that order. A value that is blank, unmappable, or
   equals an accepted capture slot or the other of the two resets to its own default
   (`Alt+Shift+V` or `Alt+Shift+D`). A hand-edited `ptt_hotkey` of `Alt+Shift+R` therefore
   resets to `Alt+Shift+V` while the region slot keeps its default.
3. If an accepted capture slot held the default step 2 needed (for example a hand-edited
   `capture_region_hotkey` of `Alt+Shift+V`), that capture slot takes its own default and the
   capture slots are re-walked by step 1's rule. The pass repeats until all five chords are
   distinct.

A valid non-default chord that collides with no other slot is preserved. The pass always
terminates because the two chord sets are disjoint: a moved capture slot only ever lands on
one of the three capture defaults (`Alt+Shift+R/W/F`), while a reset PTT or dismiss slot only
ever lands on its own default (`Alt+Shift+V` or `Alt+Shift+D`). Step 1 gives the capture
slots three distinct defaults and step 2 gives PTT and dismiss two distinct defaults outside
that set, so no reset can re-collide with a capture default; the pass repeats only to re-walk
capture slots after a capture slot gave up `V` or `D` to a reset.

## 5. Interfaces and data structures

- `Settings.capture_region_hotkey: String`, default `Alt+Shift+R`
- `Settings.capture_window_hotkey: String`, default `Alt+Shift+W`
- `Settings.capture_fullscreen_hotkey: String`, default `Alt+Shift+F`
- existing `ALL_ACCELERATORS` kept as the default constants; new
  `configured_capture_accelerators(&Settings) -> [(CaptureIntent, String); 3]`
- `hotkeys::intent_for_configured_accelerator(shortcut: &str, configured: &[(CaptureIntent, String)]) -> Option<CaptureIntent>`
- `hotkeys::validate_capture_hotkey(intent, accel, settings) -> Result<(), String>`
- New Tauri command `validate_capture_hotkey { intent, accel } -> Result<(), String>`
- `hotkeys::register_capture_accelerators(configured: &[(CaptureIntent, String)], register: impl FnMut(&str) -> Result<(), String>) -> Vec<(String, String)>`
  — attempts every configured capture accelerator once, returns `(accelerator, error)` for
  each refusal and logs `ruoxi: capture hotkey ... register failed`, so a unit test can pass
  a refusing registrar and assert the other slots still ran
- `lib.rs` passes each configured capture accelerator from
  `configured_capture_accelerators(&Settings)` to
  `register_capture_accelerators`, whose registrar calls
  `app.global_shortcut().on_shortcut(...)` — the same path dismiss uses at `lib.rs:392-437` —
  and dispatches through `intent_for_configured_accelerator`; it does not use the
  `Builder::with_shortcuts` list, whose setup aborts the whole plugin on the first
  `manager.register(shortcut)?` failure (`tauri-plugin-global-shortcut-2.3.2/src/lib.rs:401-410`)
- `SettingsWindow.tsx` `Settings` type gains the three strings; the Voice and answers section
  renders rows named `Capture region`, `Capture window`, `Capture full screen`
- Onboarding `ReadyStep` takes the saved capture keys (and `PermissionStep` / `PermissionStepSpec`
  receives the saved region key for the Accessibility why-line)

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A saved capture key collides with PTT/dismiss or another capture key | One of the global shortcuts silently never fires | `validate_capture_hotkey` refuses before save; `Settings::normalize` resolves load collisions by §4.6, keeping the five loaded chords distinct |
| Startup registration fails because macOS or another plugin owns the key | A gesture stops working after restart with no message | Each configured capture accelerator registers independently through `app.global_shortcut().on_shortcut(...)` (§5); a refusal logs `ruoxi: capture hotkey ... register failed` and leaves the other two registered |
| A hand-edited `settings.json` has a blank or unmappable capture key | Capture stops or a panic at startup | Normalize each slot to its default with `ptt_keycode`-style mappability check, matching `normalize_falls_back_for_unmappable_ptt_hotkey` |
| UI saves a new capture key while PTT validation still checks old constants | A valid PTT key is refused or an invalid one accepted | Both validators read the saved capture fields through `settings::load` |
| Onboarding still shows the defaults after a rebind | User is told the wrong key during setup | Onboarding reads the three fields from the same `get_settings` payload it already fetches |
| A refused `set_settings` write leaves the row showing the new key | Settings shows a shortcut the shell will not register | Reuse `HotkeyRow`'s existing validation/persist/keep-previous path and assert rollback in the Playwright test |

## 7. Open questions

1. None blocking this slice — the default keys, the restart contract and the three slots are
   settled by the shipped behavior and RFC-0011 D3.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `tauri-plugin-global-shortcut` | crate | as pinned in `shell/src-tauri/Cargo.toml` | already registers global shortcuts; no new dependency |
| `serde` defaults | crate | existing | optional string keys in `settings.json` |
| Playwright | dev dependency | existing `shell/ui` setup | UI controls tests |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 / §4.6 / §5 | three persisted capture hotkey fields with defaults, round-trip, and load collision normalize | `R1` | `cd shell/src-tauri && cargo test --lib capture_hotkeys_default_round_trip_and_normalize` → `1 passed` |
| §4.2 / §5 | derive the configured capture accelerator table and dispatch each entry to its intent | `R2` | `cd shell/src-tauri && cargo test --lib configured_capture_hotkeys_dispatch_their_intents` → `1 passed` |
| §4.2 / §5 | register each configured capture accelerator independently, report and log refusals, keep the remaining slots | `R7` | `cd shell/src-tauri && cargo test --lib capture_hotkeys_register_each_slot_independently` → `1 passed` |
| §4.2 / §6 | cross-gesture conflict validation | `R3` | `cd shell/src-tauri && cargo test --lib capture_hotkey_conflicts_cover_capture_ptt_and_dismiss` → `1 passed` |
| §5 | three working Settings rows persist and roll back honestly | `R4` | `pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts --grep "Capture hotkeys show saved chords and persist or refuse honestly"` → `1 passed` |
| §4.2 / §5 | onboarding reads saved capture accelerators | `R5` | `pnpm --dir shell/ui exec playwright test tests/onboarding-preferences.spec.ts --grep "Onboarding shows the saved capture hotkeys"` → `1 passed` |
| §4.3 | committed Settings image shows the three rows | `R6` | `test -s docs/evidence/2026-12-24/rebind-capture-hotkeys/ui-capture-hotkeys.png` → exit 0 |

## 10. Milestone alignment

Post-M2 improvement to the shipped shell; it makes the README's Capture promise and RFC-0002
§4.3's configurable hotkey table true. It is independent of the open in-place-writing work
and lands on `stage` without a new milestone.

## 11. Changelog

- 2026-12-24 — RFC written.
- 2026-12-24 — Review response: reconciled `validate_ptt_hotkey` line references, defined load-time collision normalization (§4.6), and replaced the `with_shortcuts` registration plan with per-shortcut `on_shortcut` registration that logs refusals.
- 2026-12-24 — Second review response: attributed each `hotkeys.rs` citation to the exact symbol, corrected the remaining ranges against the tree (`lib.rs:464-481`, `lib.rs:392-437`, `settings.rs:250-342`, plugin `:401-410`), replaced §4.6's termination argument with the disjoint-defaults invariant, made the normalize logging once-per-field-per-process, and moved independent per-slot registration and refusal logging into its own gated `R7` (`register_capture_accelerators`).
