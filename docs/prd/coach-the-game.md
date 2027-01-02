---
feature: coach-the-game
branch: feat/coach-the-game
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: shell
visual: true
order: 120
depends: [annotate-the-screen]
---

# Coach the game

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** `shell/src-tauri/src/capture.rs:230-237` (`Window::all()`, per-window
  `app_name`, `title`, `pid`, bounds) · `:69` (`WindowMeta`) ·
  `shell/src-tauri/src/overlay.rs:241-262` (the transparent always-on-top window
  and `panel::raise_above_fullscreen`) · `shell/src-tauri/src/panel.rs:163`
  (CG ↔ AppKit flip) · `capture_image.py:39` (`MAX_EDGE_PX = 1568`) ·
  `shell/src-tauri/src/tts.rs:147` (read-aloud) · `shell/src-tauri/src/settings.rs`
  (`pause_captures`, `offline`, the `auto` flag on every capture) ·
  `server.py:868-877` (one ask in, one answer out; nothing streams)

## 1. Problem

Capturing is a hotkey and a drag: the user boxes a region, waits, reads. During a
game — or any session where the screen changes faster than a person can describe
it — that loop is unusable. By the time the region is drawn the moment is gone,
and "what just happened on screen" cannot be answered by a screenshot the user
had to aim.

The app already enumerates every window with its app name, title and bounds
(`capture.rs:230-237`) and can keep a transparent window above a full-screen app
(`overlay.rs:262`). What it cannot do is watch anything continuously: every
capture is one shot, taken when a hotkey is pressed, and the sidecar has no
notion of context that survives an ask (`server.py:868-877`).

Cost: the assistive half of the product only exists for static screens. For a
live session the user is back to alt-tabbing to a browser to read a guide, which
is the switch Ruoxi exists to remove.

## 2. Solution

Let the user nominate a window to watch — one app, opt-in, with a frame budget —
and keep a short ring buffer of its frames. A hotkey asks about the last few
seconds of that window without any cropping, the answer arrives in a small HUD
overlay (or by voice only), and a guide the answer cites can be opened in the
browser by one keystroke.

Watching is bounded by design: a fixed frame budget, a backoff when the nominated
window loses focus, and a pause switch that already exists (`pause_captures`).
The HUD is the same window machinery as the annotation layer this feature depends
on, so one implementation of "above a full-screen app, click-through, never
focused" serves both.

| Rejected | Reason |
| --- | --- |
| Watch the whole display instead of a nominated window | The user's other windows hold credentials and private messages. A window is a scope the user can reason about; a display is not. |
| Continuous video recording to disk | Storage and privacy both lose, and nothing in the product replays video. Frames live in a bounded ring buffer in memory and are dropped. |
| Cloud video/vision streaming | A live game session at 1–2 fps is still a livestream of the user's screen to a third party; offline mode must be able to hold. |
| A separate overlay app / second process | The shell already owns the overlay window, its level and its screen-space maths; a second process would duplicate all three and fight for the same permissions. |

## Northstar

- **Metric:** Count of the feature's seven shipped guarantees that hold: the watcher captures only on the frame budget and records its drops, it idles while the nominated window loses focus and resumes when frontmost, an ask answers from the buffered frames with no screen capture or crop, the sidecar carries those inline frames oldest-first within the vision budget, the HUD/voice answer mode round-trips through `Settings`, only `http(s)` guide links open from one keystroke, and the tray marks a watch, stops it, drops the buffer and writes no capture row — the blocked R7 HUD screenshot is not counted
- **Command:** `bash scripts/northstar/coach-the-game.sh` → one number on stdout, exit 0 only when the count equals the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and runs it with `--exact`, requiring `1 passed; 0 failed` in its run output; the pytest leg requires its exact node id to run and report a line starting `1 passed`; a failed leg is named on stderr with its output, and a `--list` failure is named once)
- **Target:** 7
- **Last measured:** 7 — 2026-12-30

## 3. Requirements

- [x] R1 — While a window is nominated for watching, the shell shall capture it at
  no more than the configured frame budget (default 1 frame per 2 s), and shall
  record what it dropped rather than silently skipping.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R1.md
  - Serves: "what just happened on screen" cannot be asked.
  - Gate: `cd shell/src-tauri && cargo test --lib watcher_respects_its_frame_budget` → `1 passed`
- [x] R2 — When the nominated window loses focus or is minimised, the watcher
  shall stop capturing and back off, resuming only when it is frontmost again.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R2.md
  - Serves: a watcher that burns battery on a hidden window.
  - Gate: `cd shell/src-tauri && cargo test --lib watcher_idles_when_the_window_loses_focus` → `1 passed`
- [x] R3 — When the user presses the ask hotkey, the question shall be answered
  from the buffered frames of the nominated window, with no capture of the
  screen and no crop step.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R3.md
  - Serves: the crop-and-wait loop.
  - Gate: `cd shell/src-tauri && cargo test --lib ask_uses_the_buffered_frames` → `1 passed`
- [x] R4 — While watching, the answer shall be renderable in one of two modes —
  HUD overlay above the watched window, or voice only — and the mode shall
  round-trip through `Settings`.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R4.md
  - Serves: a guide the user has to alt-tab to read.
  - Gate: `cd shell/src-tauri && cargo test --lib hud_mode_round_trips_through_settings` → `1 passed`
- [x] R5 — When the answer cites a guide URL, a single keystroke shall open it in
  the default browser, and only `http(s)` URLs shall be openable.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R5.md
  - Serves: a walkthrough the user cannot reach without leaving the game.
  - Gate: `cd shell/src-tauri && cargo test --lib guide_link_opens_only_http_urls` → `1 passed`
- [x] R6 — While watching, a tray mark and a stop control shall be visible;
  stopping shall release the stream and drop the buffer, and nothing shall be
  written to the capture store unless the user saves it.
  · evidence: docs/evidence/2026-12-15/coach-the-game/R6.md
  - Serves: an invisible watcher is a spy.
  - Gate: `cd shell/src-tauri && cargo test --lib stopping_the_watch_drops_the_buffer` → `1 passed`
- [ ] R7 — The PRD shall show the HUD over a watched window. (blocked: no requirement owns painting the HUD, and no capture backdrop is permitted; owner decisions recorded in `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md` under 2026-12-10)
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/coach-the-game/ui-hud.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. Every
requirement here touches Rust and names its own `cargo test --lib` command.

## 4. Visual

![The HUD over a watched window, with the cited guide](docs/evidence/2026-12-10/coach-the-game/ui-hud.png)

The HUD in its two lines: the answer, and the guide it can open — over a window
that is not Ruoxi's, with the panel minimised. Captured from the shipping app once
R4 lands.

## 5. Out of scope

- Game-specific knowledge, builds, overlays drawn *into* the game's own renderer,
  or anything that interacts with the game's input.
- Reading game memory, hooking, or anti-cheat-sensitive instrumentation. Ruoxi
  reads pixels and nothing else.
- Watching more than one window at a time.
- Recording a session for later, clips, or replay.
- Voice chat participation (the microphone stays push-to-talk).

## 6. History

- 2026-12-10 — PRD written. Milestone 2: the same capture path, watching instead
  of shooting.
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-15 — R1: the frame budget and its drop record
  (`shell/src-tauri/src/watcher.rs`), configured through `Settings::watch`.
  Evidence: `docs/evidence/2026-12-15/coach-the-game/R1.md`.
- 2026-12-15 — R2: the watcher observes the nominated window and idles (recording
  `inactive` drops) while it is unfocused or minimised, resuming when frontmost
  (`shell/src-tauri/src/watcher.rs`). Evidence:
  `docs/evidence/2026-12-15/coach-the-game/R2.md`.
- 2026-12-15 — R3: the watch keeps a four-frame in-memory ring and the ask answers
  from it inline as base64 PNGs, with no screen capture or crop step
  (`shell/src-tauri/src/watcher.rs`, `shell/src-tauri/src/ask.rs`,
  `src/app/interfaces/sidecar/`). Evidence:
  `docs/evidence/2026-12-15/coach-the-game/R3.md`.
- 2026-12-15 — R4: the answer mode — `AnswerMode` (`hud` | `voice`) on
  `WatchSettings`, a `Delivery` value the render path reads instead of deciding
  again, and the mode carried from settings into the running watch. Evidence:
  `docs/evidence/2026-12-15/coach-the-game/R4.md`.
- 2026-12-15 — R5: the guide keystroke opens the first cited `http(s)` URL through
  an injected-or-platform opener and refuses every other scheme before it runs
  (`shell/src-tauri/src/watcher.rs`, `shell/src-tauri/src/lib.rs`). Evidence:
  `docs/evidence/2026-12-15/coach-the-game/R5.md`.
- 2026-12-15 — R6: the active watch is marked in the tray with a live stop
  control, and stopping releases it and drops the in-memory buffer without ever
  writing a capture record (`shell/src-tauri/src/watcher.rs`,
  `shell/src-tauri/src/tray.rs`). Evidence:
  `docs/evidence/2026-12-15/coach-the-game/R6.md`.
- 2026-12-15 — R7 marked blocked on the unanswered owner decisions from 2026-12-10: R4 shipped the answer-mode choice and R5 the guide-link opener, but nothing in `shell/ui/` paints the HUD (no `hud`/`HUD` in `shell/ui/src`, `shell/ui/scripts` or `shell/ui/index.html`), and the only desktop is the owner's live session. A run may not invent the painter requirement or commit the owner's desktop, so R7 waits; R1–R6 are done and gated. Ask in `NEEDS-INPUT.md`.
- 2026-12-24 — northstar: the seven shipped guarantees hold and the northstar command reports `7` against a target of `7` (R7 excluded while blocked). Evidence: `docs/evidence/2026-12-24/coach-the-game/northstar.md`.
- 2026-12-30 — northstar: still `7` against target `7`; at-target audit added the Settings **Coach watch** section so the answer mode and frame budget are editable and persist instead of being hand-edited in `settings.json`. Evidence: `docs/evidence/2026-12-30/coach-the-game/northstar.md`.
