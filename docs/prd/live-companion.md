---
feature: live-companion
branch: feat/live-companion
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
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

## Northstar

- **Metric:** Count of the feature's seven shipped guarantees that hold: the shell keeps a bounded ring buffer of the frontmost window's frames, an ask with no capture is answered from that buffer with the window and seconds it used, pause and the off-list stop it while the tray shows it, low power or a sleeping display stops it and waking resumes over what it held, nothing is remembered unless saved and saving records the frames used, the panel's context row names live context, and the shipped screenshot exists
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'live-companion northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; p(){ out=$(uv run pytest -q "$1" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '1 passed'; }; if t live_context::tests::ring_buffer_drops_the_oldest_frame; then n=$((n+1)); else printf 'live-companion northstar leg failed: ring buffer\n' >&2; fi; if p tests/unit/test_live_context.py::test_answers_from_the_buffer_with_its_source; then n=$((n+1)); else printf 'live-companion northstar leg failed: answer from buffer\n' >&2; fi; if t live_context::tests::live_context_respects_pause_and_the_off_list; then n=$((n+1)); else printf 'live-companion northstar leg failed: pause and off-list\n' >&2; fi; if t live_context::tests::live_context_stops_under_low_power; then n=$((n+1)); else printf 'live-companion northstar leg failed: low power\n' >&2; fi; if p tests/unit/test_live_context.py::test_nothing_is_remembered_unless_asked; then n=$((n+1)); else printf 'live-companion northstar leg failed: nothing remembered\n' >&2; fi; if t panel::tests::panel_context_row_names_live_context; then n=$((n+1)); else printf 'live-companion northstar leg failed: context row\n' >&2; fi; if test -s docs/evidence/2026-12-10/live-companion/ui-live-context.png; then n=$((n+1)); else printf 'live-companion northstar leg failed: ui-live-context.png\n' >&2; fi; echo "$n"; test "$n" -eq 7` → one number on stdout, exit 0 only at the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output, each pytest leg requires `1 passed`, a failed leg is named on stderr, and a `--list` failure is named once)
- **Target:** 7
- **Last measured:** 7 — 2026-12-23

## 3. Requirements

- [x] R1 — While live context is on, the shell shall keep a ring buffer of the
  frontmost window's frames and titles covering at most the configured window
  (default 60 s at 1 frame per 2 s), dropping the oldest frame first and never
  growing past its bound.
  · evidence: docs/evidence/2026-12-15/live-companion/R1.md
  - Serves: "the last few minutes" has no path.
  - Gate: `cd shell/src-tauri && cargo test --lib ring_buffer_drops_the_oldest_frame` → `1 passed`
- [x] R2 — When the user asks without capturing anything, the answer shall be
  grounded in that buffer and say which window and how many seconds of it the
  answer used.
  · evidence: docs/evidence/2026-12-15/live-companion/R2.md
  - Serves: a question the user should not have to set up.
  - Gate: `uv run pytest -q tests/unit/test_live_context.py -k answers_from_the_buffer_with_its_source` → `1 passed`
- [x] R3 — While live context is on, the tray shall show it, `pause_captures`
  shall stop it, and any app on the user's off-list shall never enter the buffer.
  · evidence: docs/evidence/2026-12-15/live-companion/R3.md
  - Serves: an always-on watcher that cannot be seen or scoped.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context_respects_pause_and_the_off_list` → `1 passed`
- [x] R4 — While the machine is on low power or the display is asleep, the buffer
  shall stop capturing and say so, resuming without losing what it held.
  - Serves: a companion that costs battery to be present.
  - Gate: `cd shell/src-tauri && cargo test --lib live_context_stops_under_low_power` → `1 passed`
  · evidence: docs/evidence/2026-12-15/live-companion/R4.md
- [x] R5 — While live context is on, nothing shall be written to memory or the
  capture store unless the user saves it, and saving shall record which frames
  the answer used.
  - Serves: context that becomes a permanent record without being asked.
  - Gate: `uv run pytest -q tests/unit/test_live_context.py -k nothing_is_remembered_unless_asked` → `1 passed`
  · evidence: docs/evidence/2026-12-15/live-companion/R5.md
- [x] R6 — While the panel answers from live context, it shall say so in the
  panel's context row (window name, seconds) instead of the capture chip it shows
  today.
  - Serves: an answer whose provenance is invisible.
  - Gate: `cd shell/src-tauri && cargo test --lib panel_context_row_names_live_context` → `1 passed`
  · evidence: docs/evidence/2026-12-15/live-companion/R6.md
- [x] R7 — The PRD shall show the panel answering from live context.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/live-companion/ui-live-context.png` → exit 0
  · evidence: docs/evidence/2026-12-15/live-companion/R7.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1, R3, R4
and R6 touch Rust and name their own `cargo test --lib` command above.

## 4. Visual

![The panel answering from live context, with the window and seconds it used](docs/evidence/2026-12-10/live-companion/ui-live-context.png)

The panel's context row showing "Terminal — last 40 s" instead of a capture, with
the tray mark that says live context is on. Captured from the shipping app once R6
lands.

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
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-15 — R1 landed on a branch re-cut from stage: `live_context.rs` holds the bounded ring buffer (`LiveContext`, `LiveWindow`, `LiveFrame`, `LiveEntry`) with `LiveContextSettings` off by default and clamped to 5–600 s, proven by `ring_buffer_drops_the_oldest_frame` and the repository gate.
- 2026-12-15 — R2 landed: `session.ask` carries `live_context` frames (base64 PNGs with per-frame window and timestamp), the sidecar attaches the newest five within the 1568 px vision budget, marks them untrusted in the prompt, and prefixes the answer with `Live context: <window>, last <n> s.`, proven by `answers_from_the_buffer_with_its_source` and the repository gate.
- 2026-12-15 — R3 landed: `LiveContext::admit` is the one door into the buffer and refuses with `LiveSkip::{Off, Paused, OffList}` — `pause_captures` stops the feed without dropping what it held, an app named in `live_context.off_list` never enters it, and no frame enters while the switch is off. The tray grows its own record row (`LIVE_ITEM_ID`) naming the state or the window and seconds held, proven by `live_context_respects_pause_and_the_off_list`, `the_live_row_says_what_the_tray_is_holding` and the repository gate.
- 2026-12-15 — R4 landed: `LiveContext::retune_power` feeds low-power and display-sleep state into the buffer; either stops admission with `LiveSkip::{LowPower, DisplayAsleep}` and the tray row says which, while waking resumes over the entries already held, proven by `live_context_stops_under_low_power`, `the_live_row_says_what_the_tray_is_holding` and the repository gate.
- 2026-12-15 — R5 landed: a live-context answer is not a record until the user saves it. The sidecar hands back `live_source` (`window`, `seconds`, `refs` — one `live:<app>@<at_ms>` per frame it read) and never writes the frames anywhere; `log_episodic` leaves a screen-derived turn out of the episodic store; and the panel's Save button records those refs as the note's `source_refs`, so a saved answer says which frames it came from, proven by `nothing_is_remembered_unless_asked`, the supervisor tests and the repository gate.
- 2026-12-15 — R6 landed: a live-context answer names its source in the panel's context row. `panel::live_context_row` formats `<window> — last <seconds> s`; the supervisor keeps `live_source.window` and `live_source.seconds` and sends the formatted `context_row` on `panel:complete`; the panel renders it in place of the capture row and capture chip, proven by `panel_context_row_names_live_context`, the UI type-check and the repository gate.
- 2026-12-15 — R7 landed: the panel answering from live context is shown. The evidence image (`docs/evidence/2026-12-10/live-companion/ui-live-context.png`) is the shipping panel in the dawn and night themes, its context row reading `Terminal — last 40 s` in place of the capture chip, rendered by the real Vite build through the capture generator's new `live-context` group and the panel's `?live_context=` dev-QA seeding; proven by the image gate and the repository gate.
- 2026-12-15 — Northstar added: 7/7 shipped guarantees measured on `feat/live-companion` (the five requirement tests, the two sidecar tests, and the PRD screenshot), proven by the northstar command printing `7` and the repository gate.
- 2026-12-20 — measure job: re-ran the northstar command on this Mac and measured `7` against the target `7` (PASS), recorded in `docs/evidence/2026-12-20/live-companion/northstar.md`. The at-target audit found the shell reads `live_context.enabled`, `window_secs` and `off_list` from settings while `lib.rs` says the switch is turned on in Settings, yet the Settings window had no live-context controls at all — enabling it or naming an app to never watch meant hand-editing `settings.json`. Settings now flips the switch, picks the window and saves the off-list through `set_settings`, proven by `Live context settings turn it on, pick the window and save the off-list`.
- 2026-12-20 — answered the PR #202 review: turning live context off now clears the held frames (`retune` calls `clear`, proved by the off assertion in `live_context_respects_pause_and_the_off_list`); the sidecar ignores live frames when a capture id is present (capture wins, proved by `test_a_capture_ask_does_not_claim_the_live_window`); the off-list keeps one matcher (`off_list_matches`) with `is_off_listed` pinned by the off-list test; the `remembers_turn` and `log_episodic` docs are back on their functions; and R5 evidence now says the `sips` scratch file is a transient 0700 temp file. The wiring, five-frame cap and `saturating_sub` were already at the head.
- 2026-12-20 — answered the second PR #202 pass: the capture-wins test now seeds `cap_chosen` and asserts the capture reaches the model while the live frame does not; `test_resize_png_removes_its_scratch_on_error_and_cancel` pins scratch cleanup on resample failure and cancellation; and `clear`'s doc names switch-off via `retune` as its only caller.
- 2026-12-23 — measure job: re-ran the northstar command on this Mac and measured `7` against the target `7` (PASS), recorded in `docs/evidence/2026-12-23/live-companion/northstar.md`. The at-target audit of the Settings controls found that changing the Window picker updated the saved profile and came back on reopen but did not reach the running buffer: `LiveContext::retune` re-read the switch, pause and off-list but left `window_ms` at its start value, so a person who shortened the window kept the old length in memory until a relaunch. `retune` now adopts the saved window and drops the frames that no longer fit, oldest first, proven by `moving_the_window_in_settings_bound_takes_effect_without_a_relaunch`.
