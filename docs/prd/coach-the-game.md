---
feature: coach-the-game
branch: feat/coach-the-game
base: stage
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

## 3. Requirements

- [x] R1 — While a window is nominated for watching, the shell shall capture it at
  no more than the configured frame budget (default 1 frame per 2 s), and shall
  record what it dropped rather than silently skipping.
  · evidence: docs/evidence/2026-12-10/coach-the-game/R1.md
  - Serves: "what just happened on screen" cannot be asked.
  - Gate: `cd shell/src-tauri && cargo test --lib watcher_respects_its_frame_budget` → `1 passed`
- [x] R2 — When the nominated window loses focus or is minimised, the watcher
  shall stop capturing and back off, resuming only when it is frontmost again.
  · evidence: docs/evidence/2026-12-10/coach-the-game/R2.md
  - Serves: a watcher that burns battery on a hidden window.
  - Gate: `cd shell/src-tauri && cargo test --lib watcher_idles_when_the_window_loses_focus` → `1 passed`
- [x] R3 — When the user presses the ask hotkey, the question shall be answered
  from the buffered frames of the nominated window, with no capture of the
  screen and no crop step.
  - Serves: the crop-and-wait loop.
  - Gate: `cd shell/src-tauri && cargo test --lib ask_uses_the_buffered_frames` → `1 passed`
  - evidence: docs/evidence/2026-12-10/coach-the-game/R3.md
- [x] R4 — While watching, the answer shall be renderable in one of two modes —
  HUD overlay above the watched window, or voice only — and the mode shall
  round-trip through `Settings`. · evidence: docs/evidence/2026-12-10/coach-the-game/R4.md
  - Serves: a guide the user has to alt-tab to read.
  - Gate: `cd shell/src-tauri && cargo test --lib hud_mode_round_trips_through_settings` → `1 passed`
- [x] R5 — When the answer cites a guide URL, a single keystroke shall open it in
  the default browser, and only `http(s)` URLs shall be openable. · evidence: docs/evidence/2026-12-10/coach-the-game/R5.md
  - Serves: a walkthrough the user cannot reach without leaving the game.
  - Gate: `cd shell/src-tauri && cargo test --lib guide_link_opens_only_http_urls` → `1 passed`
- [x] R6 — While watching, a tray mark and a stop control shall be visible;
  stopping shall release the stream and drop the buffer, and nothing shall be
  written to the capture store unless the user saves it. · evidence: docs/evidence/2026-12-10/coach-the-game/R6.md
  - Serves: an invisible watcher is a spy.
  - Gate: `cd shell/src-tauri && cargo test --lib stopping_the_watch_drops_the_buffer` → `1 passed`
- [ ] R7 — The PRD shall show the HUD over a watched window. (blocked: nothing paints an
  answer HUD, and the only desktop here is the owner's live session. `AnswerMode::Hud`
  decides the delivery (`shell/src-tauri/src/watcher.rs:107`) but no page renders it —
  `shell/ui/src/App.tsx:259-265` knows `panel`, `onboarding`, `overlay`, `annotation`,
  `settings` and `timeline`, and `hud` appears nowhere under `shell/ui/`; `Delivery` is read
  only inside `watcher.rs` and its tests; `docs/DESIGN.md` carries no HUD component. The
  image also needs a real window under the HUD, which means a composited capture of the
  owner's screen. See `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md`, 2026-12-10.)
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

Not yet shown: R4 landed the mode, not the paint — nothing renders an answer HUD
(`App.tsx:259-265` has no `hud` view, `Delivery` is read only inside `watcher.rs`),
so this image has nothing to photograph. R7 is blocked with that reason and the
capture decision in `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md` (2026-12-10).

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
- 2026-12-10 — R5 landed: the answer's cited `http(s)` guide is remembered and
  opened by `Alt+Shift+G`, through a `GuideLink` that no unvalidated string can
  become.
- 2026-12-10 — R3 landed: the watch keeps a four-frame ring buffer and the ask
  answers from it inline, so a coach ask captures nothing and crops nothing.
- 2026-12-10 — R1: the frame budget and its drop record
  (`shell/src-tauri/src/watcher.rs`), configured through `Settings::watch`.
  Evidence: `docs/evidence/2026-12-10/coach-the-game/R1.md`.
- 2026-12-10 — R2: the focus backoff — `Presence` from the window the capture
  paths already enumerate, `DropReason::Backoff` counted apart from the budget,
  and a slower poll while the window is not frontmost. Evidence:
  `docs/evidence/2026-12-10/coach-the-game/R2.md`.
- 2026-12-10 — R4: the answer mode — `AnswerMode` (`hud` | `voice`) on
  `WatchSettings`, a `Delivery` value the render path reads instead of deciding
  again, and the mode carried from settings into the running watch. Evidence:
  `docs/evidence/2026-12-10/coach-the-game/R4.md`.
- 2026-12-10 — R6: watching is visible and stoppable — a tray mark naming the
  watched window and its frame count, a live stop control beside it, and a
  `Watcher::stop` that releases the capture path and drops the buffer without a
  single write to the capture store. Evidence:
  `docs/evidence/2026-12-10/coach-the-game/R6.md`.
- 2026-12-10 — R7 blocked: the picture has nothing to show and nowhere to be taken.
  R1–R6 built the budget, the backoff, the buffered ask, the mode, the guide and the tray;
  R4's `AnswerMode::Hud` decides *that* an answer is painted, and nothing paints it (no
  `hud` view in `App.tsx:259-265`, `Delivery` read only inside `watcher.rs` and its tests,
  no HUD component in `DESIGN.md`). R5's evidence already hands that line to R7 —
  "The HUD line that shows the URL is R7's painting" — while R7's own text asks only for the
  image, so whether the paint is R7's scope is the owner's call, not a run's. The second
  half is the capture: a HUD over a real window needs a composited shot of this machine's
  desktop, which is the owner's own session. Both decisions are in `NEEDS-INPUT.md`
  (2026-12-10); nothing was ticked on a sentence.
