---
feature: notice-a-meeting
branch: feat/notice-a-meeting
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: shell
visual: true
order: 95
depends: [meeting-secretary]
---

# Notice a meeting, and ask first

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 7/7 requirements ticked, merged in [#71](https://github.com/Maxxoto/nova-ai/pull/71); evidence in [`docs/evidence/2026-12-10/notice-a-meeting/`](../evidence/2026-12-10/notice-a-meeting/)
- **Refs:** `shell/src-tauri/src/tray.rs:305-315` (`refresh_meeting_line` — the
  menu item flips between "Start Meeting" and "Stop Meeting", and that is the
  whole indicator) · `:448` (the tray route that starts and stops) ·
  `shell/src-tauri/src/meeting_recorder.rs:282` (`is_recording`, the only
  state anything reads) · `shell/src-tauri/src/meeting_capture.rs:214`
  (`meeting_start`) · `:254` (the only trace of a start is an `eprintln`) ·
  `shell/src-tauri/src/meeting.rs` (the window rules that can detect a meeting,
  R1 of `meeting-secretary`) · `README.md` known gaps: "no on-screen indicator,
  no confirmation"

## 1. Problem

A recording can start and nothing on screen says so. The only sign is a menu
item that changes its label:

```rust
// tray.rs:305-315
let label = if crate::meeting_recorder::is_recording() {
    "Stop Meeting"
} else {
    "Start Meeting"
};
```

A menu that you have to open to see is not an indicator. The app also never
asks: `meeting_start` opens the stream and writes to disk
(`meeting_capture.rs:214-254`), and the only trace is
`eprintln!("ruoxi: meeting started ({title}) …")` — a debug line the user never
sees.

Two things follow, and both are trust problems rather than feature gaps:

- **Silence while recording.** A microphone and the system audio are open, and
  the screen shows a normal desktop. For a product whose promise is "no capture
  you did not ask for", an hour of unmarked recording is the strongest possible
  contradiction of that promise.
- **No consent at the moment it matters.** `meeting.rs` can already recognise a
  meeting from a window's app and title (R1 of `meeting-secretary`), so the app
  knows when a meeting starts. It does nothing with that knowledge. Detection
  exists and produces no decision.

## 2. Solution

Make detection produce a decision and recording produce a visible state:

1. **A prompt, not a start.** When the window rules match and no meeting is
   running, the app shows a small always-on-top prompt: *Record this meeting?*
   with **Record** and **Not now**. Nothing records until the answer is Record.
2. **An indicator while it runs.** A compact pill above every window, with the
   meeting title, the elapsed time, and a **Stop** control. It keeps the
   panel's rules: it floats above full-screen apps and never takes keyboard
   focus.
3. **Ask once per window, not once per second.** The answer is remembered for
   the session against the rule that matched, so a dismissed prompt does not
   return until the meeting ends and starts again.

| Rejected | Reason |
| --- | --- |
| Start recording automatically and show the indicator afterwards | The prompt is the whole point: a product that records as soon as it recognises a meeting has chosen for the user at the moment the user is least able to notice. |
| Put the indicator in the menu bar glyph only | A menu-bar glyph is 18×18 px and reads as "the app is running". Recording needs words on the screen, and the pill is the smallest surface that can carry them. |
| Reuse the result panel as the indicator | The panel is the answer surface and it minimises to a 44 px mark by design. Hanging recording state on it makes the answer surface's lifecycle a side effect of recording. |
| Prompt on every window focus change | A meeting has many windows (Meet tab, notes, chat). A prompt per focus change becomes a modal nag and trains the user to dismiss without reading. |
| Record silently, notify in the tray after the fact | The tray notice is already there and it was not enough, which is the observation this PRD starts from. |

## Northstar

- **Metric:** Count of the feature's eleven guarantees that hold: a match offers a prompt and starts nothing, the indicator names the meeting, counts and stops, **Not now** is remembered per rule for the session, no offer is raised while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, a stopped meeting is not asked about again (whether started from the prompt or manually), stopping a prompt-started meeting does not re-offer it, a manual start carries the matching window's rule, **⌥⇧D** stops a running meeting, and both windows reach the shipping app — the four notice commands registered in the invoke handler, the watcher started at setup, and the image that shows them in the tree
- **Command:** `bash scripts/verify-northstar-notice-a-meeting.sh` → one number on stdout, exit 0 only when the count equals the target (the script anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output before it counts, the wiring leg reads the four commands inside the `generate_handler!` block and the live `meeting_notice::watch` call in setup, and the image leg requires R7's 1398 x 654 PNG)
- **Target:** 11
- **Last measured:** 11 — 2026-12-23

## 3. Requirements

- [x] R1 — When the window rules match a meeting and no meeting is recording,
  the app shall show a prompt above all windows with the matched title and the
  actions **Record** and **Not now**, and shall start nothing until Record is
  chosen. A meeting the user just stopped shall not be asked about again until
  its window goes away, the same expiry **Not now** has.
  - Serves: "the app never asks".
  - Gate: `cd shell/src-tauri && cargo test --lib a_match_offers_a_prompt_and_starts_nothing` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R1.md
- [x] R2 — While a meeting records, the app shall show an indicator that names
  the meeting, counts the elapsed time and offers **Stop**, above full-screen
  apps and without taking keyboard focus.
  - Serves: "a recording can start and nothing on screen says so".
  - Gate: `cd shell/src-tauri && cargo test --lib the_indicator_names_counts_and_stops` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R2.md
- [x] R3 — When the user answers **Not now**, the app shall remember that answer
  for the matched rule for the rest of the session, and shall not prompt again
  until that meeting ends and a new one matches.
  - Serves: a prompt that nags until it is dismissed reflexively.
  - Gate: `cd shell/src-tauri && cargo test --lib not_now_is_remembered_per_rule_for_the_session` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R3.md
- [x] R4 — The prompt and the indicator shall not appear while captures are
  paused or while the app is offline, and shall state which of the two stopped
  them if a match arrives in that state.
  - Serves: an offer to record in a state the user already switched off.
  - Gate: `cd shell/src-tauri && cargo test --lib no_offer_while_paused_or_offline` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R4.md
- [x] R5 — The indicator shall stop the meeting from its own control, and that
  stop shall keep the partial transcript and file the note exactly as the tray
  route does.
  - Serves: a stop control that loses what was already heard.
  - Gate: `cd shell/src-tauri && cargo test --lib indicator_stop_keeps_the_partial_transcript` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R5.md
- [x] R6 — The prompt and the indicator shall be drawn by one window each, shall
  never take focus, and shall be dismissed without a second click when the
  meeting ends.
  - Serves: `README.md` — "never takes keyboard focus".
  - Gate: `cd shell/src-tauri && cargo test --lib the_notice_windows_never_take_focus` → `1 passed`
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R6.md
- [x] R7 — The PRD shall show the prompt and the running indicator.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/notice-a-meeting/ui-meeting-notice.png` → exit 0
  - evidence: docs/evidence/2026-12-10/notice-a-meeting/R7.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. All six
code requirements touch Rust and name their own `cargo test --lib` command.

## 4. Visual

![The meeting prompt and the running indicator over an app window](docs/evidence/2026-12-10/notice-a-meeting/ui-meeting-notice.png)

The prompt in its two actions, and the pill in its running state with title,
elapsed time and Stop. Captured from the shipping app once R1 and R2 land.

## 5. Out of scope

- Recording without a prompt, in any mode, for any app. The prompt is not
  configurable to "always start" in this PRD; if that setting is wanted, it is
  a separate decision with its own evidence.
- A recording history window, or the ability to resume a finished meeting.
- Which windows a meeting rule matches — that is `meeting-secretary` R1, already
  merged.
- Speaker identification, or any change to what the transcript contains.
- Notifying after the meeting ends. The tray already does that.

## 6. History

- 2026-12-10 — PRD written from the gap the README states: a tray menu item is
  the only sign that a meeting is being recorded, and nothing asks first.
- 2026-12-10 — R1: a match now raises a prompt above every window with the
  matched title, Record and Not now; the offer opens no microphone, and Record
  is the only path to a start (`meeting_notice`).
- 2026-12-10 — R2: a recording now raises a pill above every window — the
  meeting's title, the clock and Stop — from the recorder's own indicator, on the
  panel's full-screen raise path and without taking the keyboard.
- 2026-12-10 — R3: **Not now** is remembered per rule for the session, and the
  answer expires when that rule stops matching a window, so a new meeting asks
  again (`SessionDeclines`).
- 2026-12-10 — R4: a match in a paused or offline shell now raises no prompt and
  no pill, and says which of the two refused it on the tray line — paused named
  first, because that is the switch that resumes recording (`NoticeHold`,
  `MeetingNotice`).
- 2026-12-10 — R5: the pill's **Stop** ends the meeting through one stop the tray
  also uses — `meeting_capture::stop_meeting`, which takes the note as an argument
  — so the partial transcript is kept and the note is filed from the same closed
  record either way, and the stop is runnable without a live app
  (`stop_from_pill`).
- 2026-12-10 — R6: both windows are one `NoticeWindow` each with its own label, so
  a repeat raises the window it has; neither takes focus through a builder literal,
  they read their constants; and `on_screen`/`settle` dismiss alike from the poll's
  `Idle` and `Held` and from every stop — the tray's and the panel's stop now take
  the pill with them, which the pill's own control was the only one doing.
- 2026-12-10 — R7: the two windows are shown — `capture-design-screens.mjs` grows a
  `notice` group that renders `?view=meeting-prompt` and `?view=meeting-indicator` in the
  shipping components at the windows' own sizes, in the dawn and the night theme, and
  composes them into `ui-meeting-notice.png` beside R7's evidence.
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar: the feature's seven guarantees are its one number — six
  `cargo test --lib` legs and one wiring leg (the four notice commands in the invoke
  handler, the watcher at setup, R7's image) — measured 7 of 7 against a target of 7,
  so the record now says how anyone can tell this feature is still worth having.
- 2026-12-15 — northstar review: the command moved to
  `scripts/verify-northstar-notice-a-meeting.sh` so the PRD and the dated evidence cite
  one script; cargo diagnostics stay on stderr, the wiring leg ignores commented lines
  and the image leg checks the PNG signature and 1398 x 654 size; the section moved
  below the numbered sections.
- 2026-12-20 — measured 7 of 7 again; the user-visible path was audited at target and a
  stop now answers the meeting still on screen like a **Not now** does, so the next poll
  no longer immediately asks to record the meeting just stopped
  (`stopping_a_meeting_does_not_ask_about_it_again`).
- 2026-12-20 — review answer: a stop now answers only the rule that was
  recording, not every meeting window on screen, so a second meeting opened
  during the recording is still offered; the transition lives in
  `RecordingStop::observe` and the test drives it. R1 records the stop
  exception, the wiring leg's handler grep anchors to the whole line, and the
  Northstar section moved above §3 to match the template and the other PRDs.
- 2026-12-23 — measured 7 of 7 again; the user-visible path was audited at target
  and **Record** now carries the prompt's matched rule into the recording, so
  stopping the meeting that prompt started no longer re-offers it
  (`a_prompt_started_meeting_stops_without_asking_again`).
- 2026-12-23 — review answer: the northstar now counts the stop guarantees too —
  `stopping_a_meeting_does_not_ask_about_it_again`,
  `a_prompt_started_meeting_stops_without_asking_again`,
  `a_manual_start_carries_the_matching_rule`, and
  `the_dismiss_shortcut_stops_a_running_meeting` — and the metric names the stop
  clause; a manual start records the matching window's rule so stopping it is not
  followed by another offer, back-to-back recordings keep both rules, the prompt
  answer hand-off is tested through one seam, and the setup leg stops reading at
  the end of `.setup(`.
