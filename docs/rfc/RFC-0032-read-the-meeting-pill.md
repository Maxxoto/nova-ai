# RFC-0032 — Show the meeting pill's shortcut as glyphs and give its title room

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Desktop Companion) — the umbrella that currently parents `notice-a-meeting`
- **Relates to:** [RFC-0024](RFC-0024-rebind-capture-hotkeys.md) (the same accelerator-to-glyph drift across surfaces; QA #244 is cited there) · [RFC-0011](RFC-0011-memory-surface-and-input.md) (the dismiss shortcut this control mirrors)
- **Covers (PRD):** [`docs/prd/read-the-meeting-pill.md`](../prd/read-the-meeting-pill.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — QA issue #244 evidence on `origin/stage` `1a08385c`, QA build
- **Milestone:** post-M3 — a refinement to the shipped meeting indicator

---

## 1. Summary

The running-meeting pill is the one on-screen control that stops a recording. Today it
prints the shell's raw accelerator token `Alt+Shift+D` instead of the macOS glyphs the
panel and Settings already draw, and its fixed 320 px window leaves the meeting title
about ten visible characters. QA issue #244 observed `Meet - r3b-n...` beside
`Alt+Shift+D` on `origin/stage` `1a08385c`; the current tree still renders the raw value:

```text
$ nl -ba shell/ui/src/components/meeting/MeetingPill.tsx | sed -n '125,135p'
   125	        <button
   126	          type="button"
   127	          onClick={stop}
   128	          title={pill.shortcut ? `${pill.control} recording · ${pill.shortcut}` : `${pill.control} recording`}
   129	          aria-label={pill.shortcut ? `${pill.control} recording · ${pill.shortcut}` : `${pill.control} recording`}
   130	          className={`panel-meeting-stop ${FOCUS_RING}`}
   131	        >
   132	          <StopGlyph />
   133	          <span>{pill.control}</span>
   134	          {pill.shortcut ? <kbd>{pill.shortcut}</kbd> : null}
```

The panel already formats the same shell value through
`shell/ui/src/components/panel/meeting.ts:55-64` (`formatMeetingStopKey`), and the shell
reports `Alt+Shift+D` at `shell/src-tauri/src/hotkeys.rs:23`; only the pill skips the
formatter. Its window is fixed at `shell/src-tauri/src/meeting_notice.rs:569`
(`INDICATOR_W: f64 = 320.0`), which the capture harness mirrors at
`shell/ui/scripts/capture-design-screens.mjs:175` (`PILL_SIZE = { width: 320, height: 52 }`).

**The decision:** normalize the pill's shortcut through the existing
`formatMeetingStopKey` helper (so `Alt+Shift+D` and a rebound `Alt+Shift+M` become
`⌥⇧D` and `⌥⇧M` in the control, its title and its aria-label), and widen the indicator
window to 420 px so a typical Google Meet title fits beside the clock and the smaller
glyph Stop control with the clock and control still fully visible.

## 2. Motivation

- **The person reading the pill sees a broken key label.** `Alt+Shift+D` is the Tauri
  accelerator spelling, not the keys on a Mac keyboard. The panel already says `⌥⇧D`,
  so the two surfaces disagree about the same shortcut while the pill is the one the
  user clicks to stop.
- **The raw token steals the width the meeting title needs.** The eleven-character token
  makes the Stop control about 150 px wide in a 320 px window, leaving roughly ten
  characters of the title; a real browser title such as `Meet - r3b-new - Google Chrome`
  (30 characters) is cut before its meeting code, so two calls cannot be told apart
  without a hover.
- **A reviewer and a QA run already reproduced it.** QA issue #244 carries before
  screenshots (`07-pill-t5.png`) and the shipping PRD visual shows `Meet with Andi`
  with `⌥⇧D` (`docs/evidence/2026-12-10/notice-a-meeting/ui-meeting-notice.png`).

## 3. Scope

### In

1. Format the pill's reported shortcut with `formatMeetingStopKey` on read, covering the
   live shell value, the dev-QA preview and the empty-shortcut fallback, in the Stop
   button's visible `kbd`, its `title` and its `aria-label`. The panel banner already
   behaves this way (its `normalizeMeeting` runs `formatMeetingStopKey`, whose empty
   result is `⌥⇧D`); today's pill hides the `<kbd>` and drops the shortcut from its
   title and aria-label when the value is empty, so R1 brings the pill in line.
2. Widen the indicator window from 320 px to 420 px in `meeting_notice.rs` and keep the
   capture harness's `PILL_SIZE` in step, so a 30-character Google Meet title renders
   unclipped beside the clock and glyph Stop control.
3. A Playwright spec covering glyph rendering for the default, a rebound shortcut and
   the empty fallback, plus the title-fit geometry at the shell's registered width. All
   three shortcut cases live in the one test the R1 gate greps, so that gate stays
   `1 passed`.
4. A shipping evidence image of the pill with the real title, clock and glyph shortcut in
   the dawn and night themes, plus a northstar script that counts the shipped guarantees.

### Out

- Changing the dismiss shortcut, its registration, or the rebind flow in Settings
  (`rebind-capture-hotkeys` owns capture keys and RFC-0011 owns dismiss); the pill keeps
  advertising the shortcut the shell registered.
- A dynamic window width driven by measured text, or moving the pill's window anchor; a
  fixed 420 px bound covers typical meeting titles and keeps the window audit simple.
- Redesigning the prompt window, the pill's clock, the tray line or the panel warning.
- Showing the full title in the tooltip only; QA #244 asked for the title to be readable
  at rest, not hidden behind hover.

## 4. Detailed Design

### 4.1 What the system does today

- `shell/src-tauri/src/meeting_notice.rs:619` builds the pill through `pill_for`, which
  copies `crate::hotkeys::active_dismiss_hotkey()` (`shell/src-tauri/src/hotkeys.rs:38-43`)
  into `MeetingPill.shortcut`; the fallback is `DISMISS_ACCELERATOR = "Alt+Shift+D"`
  (`hotkeys.rs:23`).
- `shell/ui/src/components/meeting/MeetingPill.tsx:20-30` (`readPill`) reads `shortcut`
  as raw text, and lines 128-134 print `pill.shortcut` directly in the title, aria-label
  and `<kbd>`.
- `shell/ui/src/components/panel/meeting.ts:55-64` already maps the same accelerator
  tokens to `⌥⇧⌃⌘⇧` glyphs through `formatMeetingStopKey`, and
  `MeetingBanner.tsx:50` uses it; `MeetingPill.tsx:3` imports only `formatElapsed`.
  `MeetingPill.tsx:128-134` prints the shortcut only when it is non-empty, so an empty
  shell value paints no `<kbd>` and leaves the shortcut out of the title and aria-label;
  the panel's `normalizeMeeting` already runs the formatter and falls back to `⌥⇧D`.
- `shell/src-tauri/src/meeting_notice.rs:569` fixes `INDICATOR_W` at `320.0`;
  `shell/ui/scripts/capture-design-screens.mjs:175` fixes `PILL_SIZE` at width 320.
- `shell/ui/tests/meeting-stop-shortcut.spec.ts` tests the panel banner's formatted
  shortcut, but there is no spec for the pill's shortcut or title geometry.

### 4.2 The decision

Normalize on read in `readPill` with `formatMeetingStopKey`, and widen `INDICATOR_W` to
420 px (and `PILL_SIZE` to match) so the title has room; the Stop control's `title` and
`aria-label` use the same formatted value.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Strip `Alt+`/`Shift+` in the shell before sending | Bakes a display format into the shell's accelerator contract and breaks Settings' `Alt+Shift+M` strings | The shell owns accelerators; the UI already has one formatter used by the panel |
| Keep 320 px and show only initials or an ellipsized title with a tooltip | Keeps the meeting code hidden at rest, which is the QA finding | The title is the only way to tell two calls apart without hovering |
| Auto-size the Tauri window from the title length | Needs a measurement round-trip from the webview or a font-width estimate in Rust | A fixed 420 px fits a real 30-character title and avoids resize flicker |
| Put the shortcut only in the tooltip and remove the `<kbd>` | Hides the working shortcut from the visible control | The panel and PRD visual both promise the shortcut on the control |

### 4.3 Measurement protocol

On this Mac, render the shipping `MeetingPill` in Playwright from the production build at
the width `INDICATOR_W` declares in `shell/src-tauri/src/meeting_notice.rs`, with the
title `Meet - r3b-new - Google Chrome`, a fixed start time and `shortcut: "Alt+Shift+D"`.
The fixture is the new `shell/ui/tests/meeting-pill.spec.ts`. The deciding assertions are:
the `<kbd>` text is `⌥⇧D`, the Stop control's `aria-label` carries `⌥⇧D`, and the title
element's `scrollWidth <= clientWidth` (not clipped) while the clock and Stop remain
visible. Baseline from QA #244 is `Meet - r3b-n...` and `Alt+Shift+D`; after the change
the same fixture must show the full title and glyphs. The evidence capture
`node shell/ui/scripts/capture-design-screens.mjs --only meeting-pill --out docs/evidence/2026-12-24/read-the-meeting-pill`
produces the PRD image at the same width.

### 4.4 Packaging

No new dependency, crate, permission or bundle artifact. The change is one UI component
import and render path, one Rust window-width constant, one capture-script constant, one
Playwright spec, one northstar script and one evidence image.

### 4.5 Rollback

Revert the commit that changes `shell/ui/src/components/meeting/MeetingPill.tsx`,
`shell/src-tauri/src/meeting_notice.rs`, `shell/ui/scripts/capture-design-screens.mjs`,
the new spec, northstar script and evidence image; rebuild the UI and Rust shell. No
setting key, persisted file or command signature changes, so rollback is a code revert.

## 5. Interfaces and data structures

- `MeetingPill.tsx` imports `formatMeetingStopKey` from `../panel/meeting` and stores the
  normalized glyph string in `MeetingPillState.shortcut` inside `readPill`; an empty or
  malformed shortcut still becomes `⌥⇧D`.
- `meeting_notice::INDICATOR_W`: `320.0` → `420.0`; `INDICATOR_H` stays `52.0`.
- `capture-design-screens.mjs`: `PILL_SIZE` width `320` → `420`; new group `meeting-pill`
  writing `ui-meeting-pill.png`.
- `scripts/northstar/read-the-meeting-pill.sh`: prints one number on stdout, exit 0 only
  at the target.
- No new Tauri command, event, settings key or persisted structure.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| The capture script keeps the old 320 px viewport after the shell widens the window | Evidence image still truncates the title while the app does not | `PILL_SIZE` and `INDICATOR_W` change in the same commit; the Playwright spec reads `INDICATOR_W` from the Rust source to catch drift |
| A rebound shortcut formats differently from the panel banner | Pill shows one key, panel shows another | Both call `formatMeetingStopKey`; R1 tests the default and a rebound `Alt+Shift+M` |
| An empty shortcut paints an empty `<kbd>` or blank aria-label | Old shell payload leaves the control without a key hint | `formatMeetingStopKey` falls back to `⌥⇧D`; R1 includes the empty case |
| A very long title still overflows 420 px | Unusual window titles truncate with an ellipsis instead of breaking the pill | The 420 px bound fits a real 30-character title; `title` tooltip keeps the full text |
| The pill's window spans more screen than intended | The transparent Tauri window hit-tests its whole 420 px frame, so the extra 100 px is a clickable strip | The pill's `panel-surface` is a block flex row and stretches to fill the webview width, so the visible pill itself spans the 420 px frame (only the 4 px `.meeting-indicator-shell` padding is transparent); the window keeps its existing hit-testing and `accept_first_mouse`, and no extra dead transparent area is added outside the painted pill |

## 7. Open questions

None blocking. The shortcut string stays the shell's raw accelerator; only this view
formats it for display.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `@playwright/test` | dev dependency | `1.62.1` (`shell/ui/package.json`) | The pill spec renders the production build |
| `shell/ui/src/components/panel/meeting.ts` | existing module | current tree | The `formatMeetingStopKey` glyph formatter this view reuses |
| `docs/prd/notice-a-meeting.md` | PRD | R2/R7 | The pill contract and visual this PRD refines |
| `docs/prd/rebind-capture-hotkeys.md` | PRD | R2/R4 | The startup dismiss registration whose value the pill displays |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 | Format the pill shortcut to Mac glyphs in the control, title and aria-label, including rebound and empty fallback | `R1` | `pnpm --dir shell/ui exec playwright test tests/meeting-pill.spec.ts --grep "the pill renders the registered shortcut as Mac glyphs"` → `1 passed` |
| §4.2, §4.3, §5 | Widen `INDICATOR_W` to 420 px and lay out a real meeting title without clipping | `R2` | `pnpm --dir shell/ui exec playwright test tests/meeting-pill.spec.ts --grep "the pill shows a real meeting title at the shell window width"` → `1 passed` |
| §4.3, §4.4 | Ship the pill evidence image in dawn and night themes | `R3` | `test -s docs/evidence/2026-12-24/read-the-meeting-pill/ui-meeting-pill.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement to the shipped `notice-a-meeting` indicator. It closes QA issue #244
and makes the pill agree with the panel banner and RFC-0024's hotkey display rule; it is
independent of the open rebind-capture-hotkeys slice and can land without a new milestone.

## 11. Changelog

- 2026-12-24 — RFC written from QA issue #244 and the current `MeetingPill` render path.
- 2026-12-24 — Review feedback: corrected the character counts and the capture-script
  line citation, documented the panel's existing empty-shortcut fallback and the
  one-test R1 scope, and named the pill's full painted hit area instead of claiming
  click-through.
