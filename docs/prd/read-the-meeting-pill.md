---
feature: read-the-meeting-pill
branch: feat/read-the-meeting-pill
base: stage
rfc: docs/rfc/RFC-0032-read-the-meeting-pill.md
surface: ui
visual: true
order: 300
depends: []
---

# Read the meeting pill

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #244 (`notice-a-meeting`: live pill truncates the meeting title and
  prints `Alt+Shift+D` instead of `⌥⇧D`) · `docs/prd/notice-a-meeting.md` R2/R7 (the
  running indicator names the meeting and shows the stop control) ·
  `shell/ui/src/components/meeting/MeetingPill.tsx:120` (title span is `truncate`) ·
  `:128-134` (raw `pill.shortcut` in title, aria-label and `<kbd>`) ·
  `shell/ui/src/components/panel/meeting.ts:55-64` (`formatMeetingStopKey` already used by
  the panel banner) · `shell/src-tauri/src/meeting_notice.rs:569` (`INDICATOR_W = 320.0`) ·
  `shell/src-tauri/src/hotkeys.rs:23` (`DISMISS_ACCELERATOR = "Alt+Shift+D"`) ·
  `shell/ui/scripts/capture-design-screens.mjs:169` (`PILL_SIZE` width 320) · RFC-0032

## 1. Problem

The running-meeting pill is the always-on-top surface that tells a person what call is
being recorded and how to stop it, but it shows neither the meeting's name nor the
shortcut in a form a Mac user reads. QA issue #244 reproduced it on `origin/stage`
`1a08385c` with a real Google Meet title:

```text
Pill at 5 s: title "Meet - r3b-n...", clock 0:09, shortcut "Alt+Shift+D"
Expected:    "Meet - r3b-new - Google Chrome" (or at least its meeting code) and "⌥⇧D"
```

The shell reports the shortcut as the Tauri accelerator `Alt+Shift+D`
(`shell/src-tauri/src/hotkeys.rs:23`), and the pill prints that raw string in three
places, while the panel banner already formats the same value with
`formatMeetingStopKey`:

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

The pill's window is fixed at 320 px (`meeting_notice.rs:569`). The twelve-character
accelerator makes the Stop control about 150 px wide, leaving the title span roughly ten
visible characters before its `truncate` class cuts it off (`MeetingPill.tsx:120`).

Cost: during a call the user sees `Meet - r3b-n...` cannot identify which meeting is
recording without hovering or opening the tray, and the control they click reads
`Alt+Shift+D` instead of the `⌥⇧D` the panel and the PRD's own visual promise.

## 2. Solution

Format the pill's reported shortcut with the existing `formatMeetingStopKey` helper so
the `<kbd>`, the Stop control's `title` and its `aria-label` show macOS glyphs (`⌥⇧D`,
or a rebound `Alt+Shift+M` as `⌥⇧M`) with `⌥⇧D` as the empty fallback, and widen the
indicator window to 420 px so a typical 29-character Google Meet title fits beside the
clock and the now-smaller Stop control; the capture harness's pill viewport follows the
same width (RFC-0032).

| Rejected | Reason |
| --- | --- |
| Keep the raw accelerator and only change the `<kbd>` | The title and aria-label would still announce the developer spelling; one formatted value drives all three |
| Keep the 320 px window and abbreviate the meeting title | The meeting code in the title is what distinguishes two calls; hiding it behind a tooltip is the QA finding |
| Auto-size the Tauri window from the title | Needs a webview measurement round-trip or font estimation in Rust; a 420 px bound fits a real title without resize flicker |
| Change the shell to send display glyphs | The shell owns accelerators for Settings and registration; display formatting belongs to the UI that already has the helper |

## Northstar

- **Metric:** Count of the three shipped guarantees that hold: the pill renders the default and a rebound shortcut as Mac glyphs in its control, title and aria-label; a real 29-character Google Meet title fits without clipping at the shell's indicator window width; and the shipping pill evidence image exists
- **Command:** `bash scripts/northstar/read-the-meeting-pill.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — When the shell reports the stop shortcut as a Tauri accelerator (`Alt+Shift+D`
  or a rebound `Alt+Shift+M`), the pill shall display the macOS glyphs (`⌥⇧D` / `⌥⇧M`)
  in its Stop control's `<kbd>`, `title` and `aria-label`, and shall fall back to `⌥⇧D`
  when the reported shortcut is empty.
  - Serves: the pill prints the raw accelerator `Alt+Shift+D` while the panel and the PRD visual show `⌥⇧D`.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/meeting-pill.spec.ts --grep "the pill renders the registered shortcut as Mac glyphs"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R1.md
- [x] R2 — When the shell reports a real meeting title such as
  `Meet - r3b-new - Google Chrome`, the pill shall show that title without clipping it
  at the shell's indicator window width, with the elapsed clock and Stop control still
  fully visible.
  - Serves: the fixed 320 px pill cuts the meeting title to about ten characters, so two calls cannot be told apart without hovering.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/meeting-pill.spec.ts --grep "the pill shows a real meeting title at the shell window width"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R2.md
- [x] R3 — The PRD shall show the shipping meeting pill with the real
  `Meet - r3b-new - Google Chrome` title, elapsed clock and glyph Stop control in the
  dawn and night themes.
  - Serves: a review of a visible change nobody can see
  - Gate: `test -s docs/evidence/2026-12-24/read-the-meeting-pill/ui-meeting-pill.png` → exit 0
  · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R3.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). A requirement that touches a surface the baseline gate does not
cover (Rust, the UI, packaging) names its own build command above as well.

## 4. Visual

![The running meeting pill with the full Meet title, elapsed clock and ⌥⇧D Stop control in the dawn and night themes](docs/evidence/2026-12-24/read-the-meeting-pill/ui-meeting-pill.png)

## 5. Out of scope

- Changing the dismiss shortcut's default, its registration or the Settings rebind flow
  (`rebind-capture-hotkeys` and RFC-0011 own those).
- Dynamic pill width driven by measured text; 420 px is the fixed bound for a typical
  meeting title.
- Redesigning the meeting prompt, the panel banner, the tray line or the pill's clock.
- Speaker identification or any transcript/note content change.

## 6. History

- 2026-12-24 — PRD written from QA issue #244 and the current pill render path.
- 2026-12-24 — R1 implemented: the pill formats the registered stop shortcut as Mac glyphs (`⌥⇧D` / `⌥⇧M`) in its control, title and aria-label, with `⌥⇧D` fallback · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R1.md
- 2026-12-24 — R2 implemented: the indicator window widens to 420 px (and the capture harness matches) so a real 29-character Meet title fits unclipped beside the clock and glyph Stop control · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R2.md
- 2026-12-24 — R3 implemented: a `meeting-pill` capture group renders the shipping pill with the real Meet title, elapsed clock and glyph Stop control in the dawn and night themes · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/R3.md
- 2026-12-24 — Northstar measured at 3/3 (`bash scripts/northstar/read-the-meeting-pill.sh` → `3`, exit 0), adding the missing measurement script the section named · evidence: docs/evidence/2026-12-24/read-the-meeting-pill/northstar.md
- 2026-12-31 — Northstar re-measured at 3/3 (`bash scripts/northstar/read-the-meeting-pill.sh` → `3`, exit 0); audit found no dead control or friction in the pill path · evidence: docs/evidence/2026-12-31/read-the-meeting-pill/northstar.md
