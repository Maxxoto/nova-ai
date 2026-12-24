# RFC-0028 — Skip auxiliary layer-0 windows when picking the frontmost window

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi Desktop Companion)
- **Relates to:** [RFC-0022](RFC-0022-live-context-privacy.md) (extends its layer-0 picker eligibility) · [RFC-0003](RFC-0003-screen-capture.md) (the shared `frontmost_candidate` picker)
- **Covers (PRD):** [`docs/prd/skip-auxiliary-windows.md`](../prd/skip-auxiliary-windows.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — QA issue #296 evidence on `origin/stage` `a35ee53d`, debug build
- **Milestone:** post-M3 — a repair to the shipped live-context window picker

---

## 1. Summary

Live context now rejects OS chrome and non-zero window layers, but it still accepts a layer-0
auxiliary window that an app exposes beside its real content window, so it watches and sends
blank 32-point strips. `frontmost_candidate` accepts any non-minimized, non-zero-size layer-0
window outside its own process whose app name is not in `is_system_app` (preferring a focused
one, but focus is only the ranking, not an eligibility test)
(`shell/src-tauri/src/capture.rs:170-185`), and `meta_of` defaults a missing title to an empty
string (`shell/src-tauri/src/capture.rs:312-328`). QA issue #296 reproduced the result on the
running app: with Settings focused, the tray read `Live Context: Orca — last N s` while the
window server listed an untitled auxiliary strip (`win 94456, owner Orca, name "", layer 0,
x=0, y=33, w=1512, h=32`) beside the real content window (`win 94453, name "◌ Orca", layer 0,
h=949`), and a no-capture ask attached five `live frame (3024, 64) → (1568, 33)` blank strips.
The decision: a layer-0 window is only an eligible candidate when it has a non-blank title and
is at least 64 logical points tall; auxiliary strips fall through to the app's real content
window, or to no candidate at all.

## 2. Motivation

- A person asking a no-capture question gets "the five came through as blank white strips with
  no readable content" because the picker chose a 32-point auxiliary window instead of the
  TextEdit/Finder window behind Settings (QA #296). They pay for a wrong answer and cannot
  tell why.
- The tray names an app as being watched when only its empty strip is being held, so the
  privacy-facing live-context indicator is untruthful about what pixels are in memory.
- The existing layer test `capture::tests::overlay_windows_are_not_candidate_windows` proves
  only that non-zero layers and named OS chrome are rejected; no test covers same-layer
  auxiliary windows, so the hole ships green.

## 3. Scope

### In

1. `frontmost_candidate`'s eligibility gains a content-window check: a title with at least one
   non-whitespace character and a height of at least 64 logical points, alongside the existing
   minimized, size, own-process, layer-0 and system-app checks.
2. Deterministic cargo tests for the picker and for the live-context pump covering an
   auxiliary layer-0 strip beside its real content window and a list containing only auxiliary
   windows.
3. A committed screenshot of the running app showing the tray and panel naming the real content
   window while an auxiliary strip is on screen.

### Out

- Changing how the window list or `kCGWindowLayer` is read (`window_layers` and `meta_of`
  already supply `layer`, `title`, and `w`/`h`).
- Changing the settings off-list, pause switch, low-power door, or ask frame limit; those stay
  as RFC-0022 decided.
- Changing meeting detection's own window rules, which read `WindowMeta` directly and do not
  call `frontmost_candidate`.
- A general window-manager policy for all future auxiliary shapes (for example windows taller
  than 64 points with a title); no such window has been observed, and a heuristic for it has
  no fixture.

## 4. Detailed Design

### 4.1 What the system does today

- `WindowMeta` carries `pid`, `app`, `title`, `minimized`, `focused`, `w`, `h` and `layer`
  (`shell/src-tauri/src/capture.rs:139-151`).
- `frontmost_candidate` accepts a window when it is not minimized, has `w > 0` and `h > 0`,
  belongs to another process, has `layer == 0`, and its app name is not in `is_system_app`
  (`shell/src-tauri/src/capture.rs:170-185`). Focus only chooses which eligible window wins;
  it is not an eligibility term. The picker checks nothing about the title or the height
  beyond `> 0`.
- `meta_of` fills `title` with `window.title().unwrap_or_default()` and `h` with
  `window.height().unwrap_or(0)` (`shell/src-tauri/src/capture.rs:312-328`), so the auxiliary
  strip is reported as `title: ""`, `h: 32`, `layer: 0` and passes every current check.
- Both live context (`live_context.rs:558-566`, via `frontmost_candidate`) and the manual
  window capture path (`capture.rs:399-430`) use this picker. Manual fullscreen
  (`capture.rs:371-397`, `Monitor::capture_image`) and region (`capture.rs:432-472`,
  `screencapture -i`) capture do not call `frontmost_candidate`, so the new title and height
  terms cannot reject a fullscreen or region grab. `frame_from_capture`
  (`live_context.rs:570-587`) prefers `captured.app`/`captured.title` over the listed window,
  so a stale listed title cannot misname the held frame. QA #296 shows the live-context
  consequence: `live frame (3024, 64) → (1568, 33) for the model` five times, and the answer
  reports blank strips instead of the visible document.

### 4.2 The decision

Require a content-sized, titled layer-0 window in `frontmost_candidate`: the eligibility
predicate adds `!w.title.trim().is_empty()` and `w.h >= MIN_APP_WINDOW_HEIGHT`, where
`MIN_APP_WINDOW_HEIGHT` is 64 logical points.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Reject only the known auxiliary app names (`Orca`, `Electron`) | Tiny change, no fixture needed | Every Electron/Chromium app and any future app exposes the same untitled strip; a name list is the same drift that RFC-0022 fixed for `Control Center` |
| Require a non-empty title only | One string check | A titled thin strip would still be accepted, and a legitimate untitled full-height window would be rejected; height is the observed distinguishing property of a title-bar strip |
| Require height >= 64 only | One integer check | Same as title-only in reverse: a tall untitled auxiliary window would still pass, and issue #296 names both properties |
| Prefer the largest window of the same pid instead of filtering | Picks the content window without thresholds | The user's focused window can legitimately be the smaller one (a small dialog over a large document), so "largest" picks a background window; the bug is a non-content window being eligible, not a ranking problem |
| Scope the filter to live context only | Leaves manual window capture unchanged | `capture::window` has the same 32-point strip failure mode and shares the picker; one eligibility rule keeps the two paths from disagreeing |
| Clear the buffer whenever the frontmost pick changes | Hides repeated blank frames | The bad frames are never admitted with a proper picker; clearing also creates an unasked-for gap when focus legitimately moves |

### 4.3 Measurement protocol

On the automation Mac (macOS 26.0.1, Apple M4), deterministic cargo unit tests drive fixtures
with no live screen:

1. `capture::tests::auxiliary_layer0_windows_are_not_candidates` lists an untitled 1512×32
   layer-0 strip ahead of its 1512×949 titled content window and asserts the content window is
   chosen; a list containing only untitled or sub-64-point layer-0 windows returns `None`.
2. `live_context::tests::pump_skips_auxiliary_window_for_real_content_window` drives
   `pump_once` with an own-process focused window, a foreign 200×32 untitled strip, and the
   foreign content window at 800×600 titled `Document`; the pump must return
   `Held(Watch { app, secs })` for the content window and hold its frame. A second run with
   only the strip returns `NoWindow` and holds nothing.

Each gate must print `1 passed; 0 failed` from `cargo test --lib <test-name>`; the PRD's
northstar counts both tests plus the committed screenshot. A manual QA re-run follows the
reproduction in issue #296.

### 4.4 Packaging

No new dependency, crate feature, bundle artifact, or permission. The change is Rust in
`shell/src-tauri/src/capture.rs` plus tests in `capture.rs` and `live_context.rs`, in the
existing shell binary.

### 4.5 Rollback

Revert the commit that adds `MIN_APP_WINDOW_HEIGHT` and the title/height terms to
`frontmost_candidate`'s eligibility. There is no persisted setting, capture-store schema, or
migration, so reverting restores the previous layer-only picker without touching user data.

## 5. Interfaces and data structures

- `MIN_APP_WINDOW_HEIGHT: u32` — new constant in `shell/src-tauri/src/capture.rs`, value 64
  (logical points), the minimum height of an eligible layer-0 candidate. `WindowMeta.h` is
  likewise in logical points: `xcap`'s `height()` reports the same logical points the QA log
  recorded (the 1512×32pt strip was captured as 3024×64 physical pixels on a 2× display), so
  the threshold compares like with like.
- `frontmost_candidate(windows: &[WindowMeta], own_pid: u32) -> Option<usize>` — existing
  picker; eligibility adds a non-blank `title` and `h >= MIN_APP_WINDOW_HEIGHT` beside its
  current checks. No signature or `WindowMeta` field changes.
- `capture::tests::auxiliary_layer0_windows_are_not_candidates` — new cargo test for R1.
- `live_context::tests::pump_skips_auxiliary_window_for_real_content_window` — new cargo test
  for R2.
- `docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png` — committed
  screenshot of the tray/panel naming the content window, for R3.
- `docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md` — repro manifest
  beside the screenshot with `## Reproduction steps` and `## Window-server list` sections:
  the QA #296 reproduction steps and the window-server list showing the untitled layer-0 strip
  next to the chosen titled content window, for R3.
- `scripts/northstar/skip-auxiliary-windows.sh` — the three-leg northstar command for R4.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A legitimate untitled window (for example a fullscreen game or a minimal preview) loses eligibility and window capture returns no target | Manual window capture refuses an untitled window that used to be accepted | The rule is fail-closed and documented in the picker comment; full-screen and region capture do not use `frontmost_candidate`, and a titled content window is the normal case. QA re-runs the reproduction across TextEdit, Finder and the Settings window with the standard screen recording |
| A real content window is shorter than 64 points (a tiny floating toolbar) | The picker skips it and selects the window behind it | 64 points is above the 32-point title/tab strip observed in issue #296 and below any normal content window in the fixtures; the threshold is a named constant so a later measured case can adjust it |
| The changed shared picker alters manual window capture | `capture::tests::focused_foreign_window_wins` or another existing test fails | Existing tests already use titled 400–1080-point fixtures; `cargo test --lib` is the baseline gate and must stay green |
| The live-context pump picks a stale `Captured` app/title from a window that changed between listing and grab | The held frame's title disagrees with the chosen content window | `frame_from_capture` already prefers `captured.app`/`captured.title`; the R2 fixture sets them to the content window and asserts the held `LiveWindow` |
| The visual evidence is taken while only one titled window is open, so it cannot show the bug's fix | A screenshot that does not prove the auxiliary strip was skipped | R3 captures the tray and panel while a layer-0 strip window is present (for example the QA reproduction), names the content window rather than the strip owner's blank title, and commits a manifest beside the png with `## Reproduction steps` and `## Window-server list` sections recording those reproduction steps and the window-server list |

## 7. Open questions

1. Should a future change also reject title-less windows above 64 points (for example a
   borderless game)? — not blocking; no such case was observed in issue #296, and the owner can
   raise it if QA files one.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| [RFC-0022](RFC-0022-live-context-privacy.md) | RFC | implemented | Supplies the layer-0 picker and the off-list/pause/ask doors this RFC refines |
| `WindowMeta` | existing Rust type | `shell/src-tauri/src/capture.rs:139-151` | Carries the title and height the new eligibility reads |
| `xcap` | crate | existing macOS window enumeration | Supplies `Window::title()` and `Window::height()` already read by `meta_of` |
| screenshot tooling | local QA tooling | existing `qa-evidence` capture path | Produces the R3 image on the running app |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Layer-0 candidates require a non-blank title and height >= 64 points | `R1` | `cd shell/src-tauri && cargo test --lib capture::tests::auxiliary_layer0_windows_are_not_candidates` → `1 passed` |
| §4.2 | The live-context pump holds the real content window and refuses an auxiliary-only list | `R2` | `cd shell/src-tauri && cargo test --lib live_context::tests::pump_skips_auxiliary_window_for_real_content_window` → `1 passed` |
| §4.3 | The running app shows the tray and panel naming the real content window | `R3` | `test -s docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png && grep -q '^## Reproduction steps$' docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md && grep -q '^## Window-server list$' docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md` → exit 0 |
| §4.3 | The northstar counts all three guarantees | `R4` | `bash scripts/northstar/skip-auxiliary-windows.sh` → `3` |

## 10. Milestone alignment

Lands in post-M3 as a refinement of the shipped live-context-privacy feature. It does not
unblock other work; it repairs the layer-0 eligibility contract before more QA runs measure live
context from the desktop app.

## 11. Changelog

- 2026-12-24 — RFC written from QA issue #296 and the `capture.rs` picker code.
- 2026-12-24 — review feedback: aligned the eligibility wording in §1 and §4.1, recorded that
  fullscreen/region capture bypass the picker, stated `WindowMeta.h`'s logical-point unit, and
  tied R3 evidence to a repro manifest.
- 2026-12-24 — review feedback: confirmed the cited code ranges at the current head, restored
  the `is_system_app` exclusion in §1, and tied the R3 gate to the manifest's required sections.
