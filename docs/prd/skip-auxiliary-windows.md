---
feature: skip-auxiliary-windows
branch: feat/skip-auxiliary-windows
base: stage
rfc: docs/rfc/RFC-0028-skip-auxiliary-windows.md
surface: shell
visual: true
order: 270
depends: [live-context-privacy]
---

# Skip auxiliary windows

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA bug issue #296 (`live context captures an app's layer-0 auxiliary strip`) ·
  `shell/src-tauri/src/capture.rs:170-185` (`frontmost_candidate`) ·
  `shell/src-tauri/src/capture.rs:312-328` (`meta_of`) ·
  `shell/src-tauri/src/live_context.rs:558-566` (`front_window`) · RFC-0028

## 1. Problem

The shipped `live-context-privacy` feature promises that a held live-context frame comes from
the user's normal application window or the tray stays `Waiting`, but a layer-0 **auxiliary**
window still wins the picker. QA issue #296 reproduced it on the debug build at `a35ee53d`:

- With Ruoxi — Settings focused, the tray row became `Live Context: Orca — last N s` even
  though the visible user window was TextEdit/Finder behind Settings. `CGWindowListCopyWindowInfo`
  showed why: the app exposed an on-screen auxiliary window
  `win 94456, owner Orca, name "", layer 0, x=0, y=33, w=1512, h=32` (the 32pt full-width
  strip) alongside its real content window `win 94453, name "◌ Orca", layer 0, h=949`.
- A no-capture PTT ask (`What is on my screen?`) attached five blank strips instead of the
  visible document:

```
py | live frame (3024, 64) → (1568, 33) for the model
py | live frame (3024, 64) → (1568, 33) for the model
py | live frame (3024, 64) → (1568, 33) for the model
py | live frame (3024, 64) → (1568, 33) for the model
py | live frame (3024, 64) → (1568, 33) for the model
```

The picker's eligibility accepts any non-minimized, non-zero-size, own-process-excluded,
layer-0 window (`shell/src-tauri/src/capture.rs:170-185`), and `meta_of` reports an absent
title as the empty string with the window's 32pt height (`shell/src-tauri/src/capture.rs:312-328`).
The answer said: *"all five came through as blank white strips with no readable content...
nothing I can tell you about what's on your screen."* Cost: a no-capture ask is grounded in
useless pixels, the tray names an app as watched when only its empty strip is held, and the
private live-context indicator is untruthful.

## 2. Solution

Make the shared frontmost-window picker require a content-sized, titled layer-0 window: a
candidate must have a title with at least one non-whitespace character and a height of at
least 64 logical points, alongside the existing minimized, size, own-process, layer-0 and
system-app checks. An untitled 32pt auxiliary strip is skipped, so the picker selects the
app's real content window when one is visible and returns no candidate (tray `Waiting`) when
only auxiliary windows are listed. Because the window-layer snapshot covers on-screen windows
only, a titled layer-0 window on a hidden Space (or one that appears between the two reads)
has no layer entry and fails closed as ineligible rather than trusting a stale layer. The
live-context pump, the manual window capture path and
the tray/panel labels all read the one corrected picker; no new control, storage, or sidecar
method is added. RFC-0028 records the rule and the alternatives.

| Rejected | Reason |
| --- | --- |
| Reject only the known auxiliary app names | Every Electron/Chromium app exposes the same untitled strip; a name list drifts exactly like the system-app list fixed in RFC-0022 |
| Require only a non-empty title | A titled thin strip would pass and a legitimate untitled full-height window would be dropped; both observed properties matter |
| Require only a minimum height | A tall untitled auxiliary window would still pass |
| Pick the largest window of the same process instead of filtering | A small focused dialog over a large document is legitimate; the defect is that a non-content window is eligible, not that the ranking is wrong |
| Fix live context only and leave the shared picker | Manual window capture would still grab a 32pt strip and the two paths would disagree |
| Clear the buffer whenever the frontmost window changes | Hides the symptom and drops legitimate held frames; with the corrected picker the strips are never admitted |

## Northstar

- **Metric:** Count of the feature's three shipped guarantees that hold: auxiliary layer-0
  windows are never frontmost candidates while a real content window is chosen, the live-context
  pump holds the content window and refuses an auxiliary-only list, and the committed screenshot
  shows the tray and panel naming the content window
- **Command:** `bash scripts/northstar/skip-auxiliary-windows.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — While the shell picks a frontmost window, `frontmost_candidate` shall accept only a
  layer-0 window whose title contains a non-whitespace character and whose height is at least
  64 logical points, so an untitled 32pt auxiliary strip is skipped in favour of its app's
  titled content window, and a list containing only auxiliary/untitled/sub-64pt layer-0 windows
  yields no candidate instead of a blank strip.
  - Serves: "a no-capture ask attached five blank strips instead of the visible document."
  - Gate: `cd shell/src-tauri && cargo test --lib capture::tests::auxiliary_layer0_windows_are_not_candidates` → `1 passed`
  - Evidence: [docs/evidence/2026-12-24/skip-auxiliary-windows/R1.md](../evidence/2026-12-24/skip-auxiliary-windows/R1.md)
- [x] R2 — When the live-context pump runs with an own-process focused window and a foreign
  app exposing an untitled layer-0 auxiliary strip beside its titled content window, it shall
  hold the content window's frame and name, and when the list contains only the auxiliary strip
  it shall return `NoWindow` and admit nothing.
  - Serves: "the tray names the auxiliary app as watched and the ask sends its blank frames."
  - Gate: `cd shell/src-tauri && cargo test --lib live_context::tests::pump_skips_auxiliary_window_for_real_content_window` → `1 passed`
  - Evidence: [docs/evidence/2026-12-24/skip-auxiliary-windows/R2.md](../evidence/2026-12-24/skip-auxiliary-windows/R2.md)
- [x] R3 — The PRD shall show the running app's tray and panel naming the real content window
  instead of the untitled layer-0 strip while live context is on, tied to the QA #296
  reproduction by a manifest beside the screenshot with `## Reproduction steps` and
  `## Window-server list` sections recording the reproduction steps and the window-server list
  showing the untitled layer-0 strip next to the chosen titled content window.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png && grep -q '^## Reproduction steps$' docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md && grep -q '^## Window-server list$' docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md` → exit 0
  - Evidence: [docs/evidence/2026-12-24/skip-auxiliary-windows/R3.md](../evidence/2026-12-24/skip-auxiliary-windows/R3.md)
- [x] R4 — The repository shall carry `scripts/northstar/skip-auxiliary-windows.sh` that prints
  the count of the three guarantees and exits 0 only at the target, checking both cargo tests,
  the committed screenshot and its repro manifest.
  - Serves: the northstar number must be reproducible on this Mac after the feature lands.
  - Gate: `bash scripts/northstar/skip-auxiliary-windows.sh` → `3`
  - Evidence: [docs/evidence/2026-12-24/skip-auxiliary-windows/R4.md](../evidence/2026-12-24/skip-auxiliary-windows/R4.md)

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same commands are in
`AGENTS.md` §4). R1 and R2 touch the Rust shell and name their own `cargo test --lib` gates
above; `shell/src-tauri` must compile and pass `cargo test --lib`; R3 names its
image-and-manifest gate; R4 adds a bash script with its own gate.

## 4. Visual

![The tray and panel naming TextEdit's real content window instead of an untitled layer-0 auxiliary strip while live context is on](docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png)

## 5. Out of scope

- Changing how the window list or `kCGWindowLayer` is read (`window_layers` / `meta_of`).
- Changing the live-context off-list, pause, low-power, or ask-frame-limit rules from RFC-0022.
- Changing meeting detection's own window rules (`shell/src-tauri/src/meeting.rs`).
- Adding any new Settings control, tray item, or sidecar method.
- A general policy for future auxiliary shapes taller than 64pt with a title; no such window
  has been observed.

## 6. History

- 2026-12-24 — PRD written from QA issue #296 and the `capture.rs` picker code.
- 2026-12-24 — review feedback: R3 now requires a repro manifest beside the screenshot, R4
  checks it too, and the baseline paragraph no longer counts R4 as Rust-shell code.
- 2026-12-24 — review feedback: verified the cited capture/live-context line ranges, required
  the manifest's reproduction and window-list sections in the R3 gate, and rewrapped the
  baseline paragraph.
- 2026-12-24 — R1 implemented: `frontmost_candidate` now requires a non-blank title and a
  height of at least 64 logical points (`MIN_APP_WINDOW_HEIGHT`) alongside the existing
  layer-0/system/own-process checks; unit test covers the untitled 32pt strip beside its
  titled content window, auxiliary-only lists, blank titles, sub-64pt height and the 64pt
  boundary.
- 2026-12-24 — R2 implemented: `pump_skips_auxiliary_window_for_real_content_window`
  proves the live-context pump holds the titled content window when an auxiliary strip is
  listed beside it and returns `NoWindow` without capturing when only the strip is listed.
- 2026-12-24 — R3 evidenced: the running debug build named Yab's titled Gmail content window
  in the tray (`Live Context: Yab — last 55 s`) and panel (`Yab — "Inbox - ..." —
  last 18 s`) while the untitled 1512×68 layer-0 auxiliary strip was on the window server;
  the committed screenshot and repro manifest sit beside each other, and the sidecar attached
  five 3024×1898 content frames, never the 3024×136 strip.
- 2026-12-24 — R4 implemented: `scripts/northstar/skip-auxiliary-windows.sh` counts the two
  Rust guarantee tests, the committed screenshot and its repro manifest, prints `3` on
  stdout, exits 0 only at the target, and keeps diagnostics on stderr.
- 2026-12-24 — review feedback: pinned the off-Space/unread-layer fail-closed rule with a test
  and PRD note, made `set_settings` sync the saved profile into the live-context buffer
  synchronously, documented that xcap reports logical points, removed the raw dictionary cast
  in `window_layers`, redacted personal details from the R3 screenshot and manifest, and
  extracted the shared Rust-test helper in `scripts/northstar/lib.sh`.
- 2026-12-24 — northstar measured: `bash scripts/northstar/skip-auxiliary-windows.sh` printed `3` and exited 0 (`Last measured: 3 — 2026-12-24`); audit of the picker, live-context pump and manual capture path found no dead control or friction, and evidence is in `docs/evidence/2026-12-24/skip-auxiliary-windows/northstar.md`.
- 2026-12-31 — northstar measured: `bash scripts/northstar/skip-auxiliary-windows.sh` printed `3` and exited 0 (`Last measured: 3 — 2026-12-31`); the Settings live-context controls and picker/pump path were audited and found wired with no dead control or friction, evidence in `docs/evidence/2026-12-31/skip-auxiliary-windows/northstar.md`.
