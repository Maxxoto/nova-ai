---
feature: live-context-privacy
branch: feat/live-context-privacy
base: stage
rfc: docs/rfc/RFC-0022-live-context-privacy.md
surface: shell
visual: false
order: 240
depends: []
---

# Keep live context to the user's own windows

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA bug issues #253 (`live context captures system overlay windows`) and #254
  (`off-listing an app keeps its held frames and asks send them`) ·
  `shell/src-tauri/src/capture.rs:149-163` (`is_system_app` and `frontmost_candidate`) ·
  `shell/src-tauri/src/live_context.rs:280-292` (`retune`) ·
  `shell/src-tauri/src/live_context.rs:603-620` (`ask_snapshot`) · RFC-0022

## 1. Problem

Live context promises the frontmost user window, and **Never watch these apps** promises that an
off-listed app is never watched or sent. Both promises fail on the running app.

The window picker trusts an incomplete app-name list and never checks the window layer:

```text
$ nl -ba shell/src-tauri/src/capture.rs | sed -n '149,162p'
   149  fn is_system_app(app: &str) -> bool {
   150      matches!(
   151          app,
   152          "" | "Window Server" | "Dock" | "SystemUIServer" | "ControlCenter" | "WindowManager"
   153      )
   154  }
...
   159  pub fn frontmost_candidate(windows: &[WindowMeta], own_pid: u32) -> Option<usize> {
   160      let eligible = |w: &WindowMeta| {
   161          !w.minimized && w.w > 0 && w.h > 0 && w.pid != own_pid && !is_system_app(&w.app)
   162      };
```

`Control Center` (with the space macOS actually reports) and `Notification Center` pass the
filter, and menu-bar extras are layer-25 windows that `frontmost_candidate` still accepts. The QA
reproduction on the built app shows the tray changing from `TextEdit` to `Control Center`, and a
no-capture ask attaching five 68×66 overlay frames instead of the user's document; a notification
banner replaces the window with a 3024×1964 Notification Center frame.

The off-list only gates new admissions; frames already held are not purged, and asks copy them
without consulting the list:

```text
$ nl -ba shell/src-tauri/src/live_context.rs | sed -n '280,292p'
   280      pub fn retune(&mut self, settings: &Settings) {
   281          let was_enabled = self.enabled;
   282          self.enabled = settings.live_context.enabled;
   283          self.paused = settings.pause_captures;
   284          self.off_list = settings.live_context.off_list.clone();
   285          self.window_ms = settings.live_context.window_ms().max(1);
   286          if was_enabled && !self.enabled {
   287              self.clear();
   288          } else {
   289              // A shorter window picked in Settings takes effect now, not at the
   290              // next launch: drop the frames that no longer fit, oldest first.
   291              self.evict_past_bounds();
   292          }
   293      }
```

```text
$ nl -ba shell/src-tauri/src/live_context.rs | sed -n '607,620p'
   607      let entries = with_shared(|live| {
   608          if live.closed().is_some() || live.is_empty() {
   609              return None;
   610          }
   611          let start = live.entries().len().saturating_sub(ASK_FRAME_LIMIT);
   612          Some(
   613              live.entries()
   614                  .iter()
   615                  .skip(start)
   616                  .cloned()
   617                  .collect::<Vec<LiveEntry>>(),
   618          )
   619      })?;
   620      Some(ask_frames(&entries))
```

After the user added `TextEdit` to **Never watch these apps** and saved, the next no-capture ask
still carried `TextEdit — "live-qa-note.txt", last 11 s, 5 frame(s) attached` and the five frames,
because passing `ask_snapshot` and `retune` never drops entries. Cost: answers grounded in the
wrong pixels, and a privacy control that leaves the sensitive app's screen in memory and sends it
to the model for the rest of the buffer window.

## 2. Solution

Make live-context window eligibility require a normal application window (macOS window layer 0)
and exclude macOS's real system chrome names (`Control Center`, `Notification Center`, the Dock,
Window Server, SystemUIServer, WindowManager), and make the off-list take effect immediately:
`retune` drops held frames belonging to apps on the new off-list, and `ask_snapshot` filters out
any entry matching the current off-list before selecting frames. Existing normal user windows in
the buffer stay intact, and pause/off/power doors are unchanged (RFC-0022).

| Rejected | Reason |
| --- | --- |
| Add only the two missing app-name strings and keep the picker name-only | Menu-bar extras and future overlays still qualify; the window layer already states whether a window is a normal app window |
| Clear the whole live-context buffer whenever the off-list changes | Drops unrelated user windows the person still expects live context to answer from |
| Keep filtering the off-list only at admission time | Held frames already in memory still leave on the next ask, which is the observed privacy bug |
| Turn the live-context switch off when an off-list app is saved | Punishes configuring the control and still leaves the picker wrong |

## Northstar

- **Metric:** Count of the feature's three shipped guarantees that hold: OS chrome/overlay windows
  are never eligible live-context candidates, an off-list change purges matching held frames
  immediately, and an ask snapshot never attaches frames from an off-listed app
- **Command:** `bash scripts/northstar/live-context-privacy.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-24

## 3. Requirements

- [x] R1 — While live context picks a window, the shell shall treat only normal application windows
  (macOS window layer 0) as frontmost candidates and shall exclude `Control Center`,
  `Notification Center`, `Window Server`, `Dock`, `SystemUIServer`, `WindowManager` and the
  existing `ControlCenter` name, so a held frame comes from the user's normal window or the tray
  stays `Waiting` instead of naming OS chrome.
  - Serves: live context answers only from the user's normal window, never OS chrome or overlays.
  - Gate: `cd shell/src-tauri && cargo test --lib capture::tests::overlay_windows_are_not_candidate_windows` → `1 passed` · evidence: docs/evidence/2026-12-24/live-context-privacy/R1.md
- [x] R2 — When the saved live-context off-list gains an app, the shell shall immediately drop every
  held frame belonging to that app from the buffer and rebuild the tray mark from the remaining
  entries, while keeping frames from other apps and still refusing new frames from the
  off-listed app.
  - Serves: saving an app to the private off-list immediately removes its held frames from memory.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context::tests::off_list_change_purges_held_frames` → `1 passed` · evidence: docs/evidence/2026-12-24/live-context-privacy/R2.md
- [x] R3 — When an ask takes live frames, the shell shall filter the snapshot against the buffer's
  current off-list so no frame from an off-listed app is attached, while keeping the existing
  pause, off, low-power and display-sleep doors.
  - Serves: an ask never attaches frames from an off-listed app, even when a settings change races
    the ask.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context::tests::ask_snapshot_drops_off_listed_frames` → `1 passed` · evidence: docs/evidence/2026-12-24/live-context-privacy/R3.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same commands are in
`AGENTS.md` §4). R1–R3 touch the Rust shell and name their own `cargo test --lib` gates above.

## 4. Out of scope

- Changing the Settings off-list text field or the live-context switch controls.
- Changing the manual capture picker or meeting detection window rules.
- Keeping buffer frames across an off-list save for an app that is not off-listed is required, but
  no new Settings or tray control is added.
- Recapturing frames that were dropped.

## 5. History

- 2026-12-24 — PRD written from QA issues #253 and #254 and the source lines in `capture.rs` and
  `live_context.rs`.
- 2026-12-24 — Restored section numbering and aligned the `Serves` lines to the guarantees in
  response to review.
- 2026-12-24 — R1 implemented: `WindowMeta.layer` read from `kCGWindowLayer`, system chrome
  names completed and `frontmost_candidate` requires layer 0; gate
  `capture::tests::overlay_windows_are_not_candidate_windows` passed.
- 2026-12-24 — R2 implemented: `LiveContext::retune` purges held frames for apps on the saved
  off-list immediately while keeping other apps' frames and rebuilding the tray mark; gate
  `live_context::tests::off_list_change_purges_held_frames` passed.
- 2026-12-24 — R3 implemented: `ask_snapshot` filters held frames against the buffer's current
  off-list under the same lock while keeping the off, pause, low-power and display-sleep doors;
  gate `live_context::tests::ask_snapshot_drops_off_listed_frames` passed.
- 2026-12-24 — Northstar measured 3/3: added the missing checked-in command
  `scripts/northstar/live-context-privacy.sh`, the three guarantees pass, and the Settings
  controls were audited through the passing Playwright Settings test
  (`docs/evidence/2026-12-24/live-context-privacy/northstar.md`).
