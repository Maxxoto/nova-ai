---
feature: live-companion
branch: feat/live-companion
base: stage
surface: shell
visual: true
order: 130
depends: [coach-the-game]
---

# Live companion

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** `shell/src-tauri/src/settings.rs` (`pause_captures`, `offline`,
  `panel_open_as`) · `shell/src-tauri/src/capture.rs:230-237` (window enumeration
  with `app_name`, `title`, `pid`) · `shell/src-tauri/src/panel.rs` (the panel's
  placement, level and `flip_cg_to_appkit` at `:163`) · `shell/src-tauri/src/memory.rs`
  (the two stores) · `src/app/interfaces/sidecar/server.py:868-877` (four methods,
  none carrying context between asks) · `src/app/infrastructure/tools/desktop.py`
  (`memory_search`, `capture_lookup`, `timeline_query`) · RFC-0006 (memory),
  RFC-0007 (agent brain)

## 1. Problem

Every interaction starts from zero. The user points at something, asks, and the
next question starts over — the app has no idea what was on the screen a minute
ago, and no idea what the user was doing unless they captured it. Even with the
capture store full, the app cannot *discuss*: `session.ask` takes a transcript
and a list of capture ids (`ask.rs:204-205`) and the sidecar keeps nothing
between calls.

So "why did that fail?", "what was I reading?", "what changed?" — questions whose
answer is *the last few minutes* — have no path at all. The user has to capture
again to ask about something the app already saw.

Cost: the product is a camera that must be aimed, not a companion that is present.
The user's own screen is context they cannot hand to it without a hotkey.

## 2. Solution

Keep a bounded, local, opt-in record of the user's own recent screen context — a
rolling window of low-rate frames and window titles, held in memory and never
written unless asked — so any question can be answered against "what I have been
looking at" without a capture, a crop or a hotkey. The panel grows one honest
state: what context it is answering from, and where that context came from.

This is the milestone that makes the previous two feel like one product: the
watcher in M2 becomes the general case (any window, not only a nominated game),
the annotation channel in M1.2 becomes how an answer points at a live screen, and
the memory store gains meeting notes and sessions as first-class sources.

| Rejected | Reason |
| --- | --- |
| Silent, always-on full-screen recording that is later searchable | The product's premise is that nothing is captured that the user did not ask for (`README.md`: "no capture you did not ask for"). An always-on buffer is defensible only if it is bounded, visible, and discarded unless saved — which is what this PRD specifies, and what the rejected version is not. |
| Store every frame to the capture store | Storage grows without the user's act, the timeline fills with frames nobody asked for, and the retention policy would delete the user's deliberate captures to make room for them. |
| On-device OCR over the buffer so it is searchable | Real value, but it is a text-extraction project of its own: it needs an OCR model, an index and its own retention story. This PRD answers questions from frames; it does not index them. |
| Keep the buffer in the sidecar | The sidecar is a stateless stdio process the shell supervises and recycles; a 60-second frame buffer belongs to the process that owns the screen and survives the sidecar restarting. |

## 3. Requirements

- [x] R1 — While live context is on, the shell shall keep a ring buffer of the
  frontmost window's frames and titles covering at most the configured window
  (default 60 s at 1 frame per 2 s), dropping the oldest frame first and never
  growing past its bound.
  · evidence: docs/evidence/2026-12-10/live-companion/R1.md
  - Serves: "the last few minutes" has no path.
  - Gate: `cd shell/src-tauri && cargo test --lib ring_buffer_drops_the_oldest_frame` → `1 passed`
- [x] R2 — When the user asks without capturing anything, the answer shall be
  grounded in that buffer and say which window and how many seconds of it the
  answer used.
  · evidence: docs/evidence/2026-12-10/live-companion/R2.md
  - Serves: a question the user should not have to set up.
  - Gate: `uv run pytest -q tests/unit/test_live_context.py -k answers_from_the_buffer_with_its_source` → `1 passed`
- [x] R3 — While live context is on, the tray shall show it, `pause_captures`
  shall stop it, and any app on the user's off-list shall never enter the buffer.
  · evidence: docs/evidence/2026-12-10/live-companion/R3.md
  - Serves: an always-on watcher that cannot be seen or scoped.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context_respects_pause_and_the_off_list` → `1 passed`
- [x] R4 — While the machine is on low power or the display is asleep, the buffer
  shall stop capturing and say so, resuming without losing what it held.
  · evidence: docs/evidence/2026-12-10/live-companion/R4.md
  - Serves: a companion that costs battery to be present.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context_stops_under_low_power` → `1 passed`
- [x] R5 — While live context is on, nothing shall be written to memory or the
  capture store unless the user saves it, and saving shall record which frames
  the answer used.
  · evidence: docs/evidence/2026-12-10/live-companion/R5.md
  - Serves: context that becomes a permanent record without being asked.
  - Gate: `uv run pytest -q tests/unit/test_live_context.py -k nothing_is_remembered_unless_asked` → `1 passed`
- [x] R6 — While the panel answers from live context, it shall say so in the
  panel's context row (window name, seconds) instead of the capture chip it shows
  today.
  · evidence: docs/evidence/2026-12-10/live-companion/R6.md
  - Serves: an answer whose provenance is invisible.
  - Gate: `cd shell/src-tauri && cargo test --lib panel_context_row_names_live_context` → `1 passed`
- [x] R7 — The PRD shall show the panel answering from live context.
  · evidence: docs/evidence/2026-12-10/live-companion/R7.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/live-companion/ui-live-context.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1, R3, R4
and R6 touch Rust and name their own `cargo test --lib` command above.

## 4. Visual

![The panel answering from live context, with the window and seconds it used](docs/evidence/2026-12-10/live-companion/ui-live-context.png)

The panel's context row showing `Terminal — last 40 s`, marked live, in place of a
capture chip — in the panel's dawn theme and its night theme, captured from the
shipping panel (`shell/ui/scripts/capture-design-screens.mjs --only live`). The
tray mark that says live context is on is native menu-bar UI, which the gallery
cannot render; R3's gate proves that state, and
`docs/evidence/2026-12-10/live-companion/R3.md` records it.

## 5. Out of scope

- OCR, text extraction or search over the buffer; it answers from pixels.
- Cloud sync of live context, or any upload of the buffer while offline mode is on.
- Remembering anything automatically; memory writes stay user-initiated.
- Watching more than the frontmost window, or any window on the off-list.
- Acting on the screen (clicks, typing) — the write path stays text insertion,
  and the pointing channel stays the annotation layer.
- The meeting secretary and the game coach themselves; this PRD generalises the
  watching they introduce, it does not replace them.

## 6. History

- 2026-12-10 — PRD written. Milestone 3: the app stops being a camera that must
  be aimed.
- 2026-12-10 — R1 landed: `shell/src-tauri/src/live_context.rs` keeps a bounded
  ring buffer of the frontmost window's frames and titles, off by default, with
  the window clamped to 5–600 s; `Settings::live_context` carries the switch and
  the window.
- 2026-12-10 — R2 landed: `AskParams.live_context` carries the buffer's newest frames, the
  ask attaches them inside RFC-0003 §4.5's vision budget (`capture_image.resize_png`), and the
  answer opens with the window and the seconds it was read from.
- 2026-12-10 — R3 landed: `LiveContext::admit` is the one door into the buffer and it refuses
  with `LiveSkip::{Off, Paused, OffList}` — `pause_captures` stops the feed without dropping
  what it held, an app named in `live_context.off_list` never enters it, and no frame enters
  while the switch is off. The tray grows its own record row (`LIVE_ITEM_ID`) with
  `LiveMark::label()`, so "is it watching me?" is answered in the menu bar.
- 2026-12-10 — R4 landed: `LivePower { Normal, LowPower, Asleep }` is a fourth door into the
  buffer, decided from the machine (`power::current()`: a sleeping display via
  `CGDisplay::is_asleep`, otherwise Low Power Mode via `NSProcessInfo`) rather than from a
  setting. A stopped buffer keeps its frames and its span, so plugging back in resumes where it
  left off, and the tray row says which state stopped it.
- 2026-12-10 — R5 landed: a live-context answer is not a record. The sidecar hands back
  `live_source` (`window`, `seconds`, `refs` — one `live:<app>@<at_ms>` per frame it read) and
  never writes the frames anywhere; `log_episodic` leaves a screen-derived turn out of the
  episodic store; and the panel's Save button records those refs as the note's `source_refs`,
  so a saved answer says which frames it came from.
- 2026-12-10 — R6 landed: the panel's context row names live context. The shell
  composes the row from the answer's own `live_source` (`panel::live_context_row`:
  `Terminal — "make test" — last 8 s`), ships it on `panel:complete`, and the panel
  draws it in place of the capture row — marked live, cleared when the next
  question starts. A capture answer keeps the row it always had.
- 2026-12-10 — R7 landed: the capture generator grew a `live` group, so
  `--only live` writes `ui-live-context.png` — the panel answering at
  `?live=Terminal&secs=40` in both themes — and `compose()` takes its bottom row as
  optional for a group that is panels only. The PRD's image is now a file that
  exists instead of a path nobody had produced; the tray mark stays R3's, since a
  native menu is not a page.
