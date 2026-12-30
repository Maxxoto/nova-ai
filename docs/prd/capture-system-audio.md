---
feature: capture-system-audio
branch: feat/capture-system-audio
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: shell
visual: true
order: 145
depends: [meeting-secretary]
---

# Capture the other side of the call

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 5/5 requirements ticked, merged in [#70](https://github.com/Maxxoto/nova-ai/pull/70); evidence in [`docs/evidence/2026-12-10/capture-system-audio/`](../evidence/2026-12-10/capture-system-audio/)
- **Refs:** `shell/src-tauri/src/meeting_capture.rs:32-36` (the tap, deliberately absent) ·
  `:186-190` (`forward` pushes the microphone straight into `meeting_recorder::push_audio`) ·
  `shell/src-tauri/src/mixer.rs:1-14` (`TimelineMixer` — built for two sources, called by
  nobody) · `docs/prd/meeting-secretary.md:88` (R2, ticked, claims both sides) ·
  `docs/evidence/2026-12-10/meeting-secretary/R2.md` (its gate proves the mixer only) ·
  `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md` (*which tap records the other side of a
  call*, answered: ScreenCaptureKit)

## 1. Problem

A meeting records one person: you. The microphone is opened, downmixed, resampled and pushed
into the recorder; nothing ever opens the other side of the call.

```
$ sed -n '32,36p' shell/src-tauri/src/meeting_capture.rs
//! Only the microphone is here. The other side of a call (system audio through
//! ScreenCaptureKit) is out of scope by decision, not by accident: R2's tap is
//! still with the owner in `NEEDS-INPUT.md`.
```

The mixer that was built for two sources has no caller at all — it exists, is tested, and
receives nothing:

```
$ grep -rn "TimelineMixer" --include=*.rs shell/src-tauri/src | grep -v "src/mixer.rs"
shell/src-tauri/src/meeting_session.rs:5://! mixed timeline (`mixer::TimelineMixer`) and the chunks the transcriber heard
```

No dependency, no stream, no code path: `grep -rnE "screencapturekit|captures_audio"
--include=*.toml shell/src-tauri` finds nothing, and the two remaining matches in the tree are
the comment above.

The cost is the product's own claim. `meeting-secretary` R2 is ticked as "the shell shall
record the system audio and the microphone at the same time into one 16 kHz mono timeline",
and its evidence proves the mixing arithmetic only — the stream half of that sentence never
existed. A note written from this build transcribes the interviewer's questions and never the
answers, so "what was decided in the call" is answered from one side of the conversation.

## 2. Solution

Open ScreenCaptureKit's audio stream alongside the microphone, ask it for the same shape the
rest of the meeting line already speaks — mono, 16 kHz, our own output excluded so the app
never records itself — and let the existing `TimelineMixer` do what it was written for: one
contiguous timeline the recorder reads, whichever side a sentence came from. The tap is a
value the tests can read and a seam they can substitute, so everything except the Apple call
is proven by `cargo test --lib`.

Chosen over the Core Audio process tap because it is the framework Apple maintains, it needs
no aggregate device, and its permission is the Screen Recording grant the app already asks
for. Which crate binds it is an implementation detail R1 decides with evidence, and this PRD
names no crate: `objc2-screen-capture-kit` is what builds here — pure Rust, no Swift bridge,
part of the `objc2` family the tree already uses. The doom-fish `screencapturekit` crate does
not: every release of it compiles a Swift bridge that needs the macOS 26 SDK, which this
machine does not have, and its Swift bridge is built for a **12.3** deployment target, so it
would also raise the app's floor from 10.15 for a meeting feature that needs 13.0 anyway.

| Rejected | Reason |
| --- | --- |
| `AudioHardwareCreateProcessTap` + an aggregate device | Private-API-adjacent plumbing with a device description to maintain, a nesting hazard with the microphone's own device, and no unit-testable surface either. The owner chose the framework. |
| Capture system audio and never mix — two streams into the recorder | The recorder appends one timeline; two appenders interleave and every timestamp in the note becomes a guess. The mixer already exists for exactly this. |
| Record the display's frames as well, for context | A meeting is audio and a note. Screen frames are `live-companion`'s and `meeting-secretary` R8's business; capturing them here would spend the budget this PRD needs on video nobody asked for. |
| Let the tap start the meeting when it hears sound | The meeting start is a rule match or the tray (R1/R8 of `meeting-secretary`). A tap that starts calls would announce meetings to people who are watching a video. |

## Northstar

- **Metric:** Count of the feature's five shipped guarantees that hold: the tap is asked for a mono 16 kHz shape that excludes our own output, the microphone and call audio mix into one 16 kHz timeline, a refused tap still records the microphone and the state says only the microphone is heard, stopping a meeting releases the tap, and the shipped screenshot file exists and is non-empty
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'capture-system-audio northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in system_audio::tests::tap_shape_is_mono_sixteen_kilohertz_and_excludes_us meeting_audio::tests::meeting_timeline_carries_both_sides meeting_capture::tests::meeting_without_the_tap_records_the_microphone_and_says_so meeting_capture::tests::stopping_a_meeting_releases_the_tap; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: ui-system-audio.png\n' >&2; fi; echo "$n"; test "$n" -eq 5` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output, a failed leg is named on stderr, and a `--list` failure is named once)
- **Target:** 5
- **Last measured:** 5 — 2026-12-23

## 3. Requirements

- [x] R1 — When a meeting starts, the tap shall be asked for one declared stream shape:
  16 kHz, mono, our own process's audio excluded, so the tap's request is a value a test can
  read instead of a side effect of an Apple call.
  - Serves: "nothing ever opens the other side of the call".
  - Gate: `cd shell/src-tauri && cargo test --lib tap_shape_is_mono_sixteen_kilohertz_and_excludes_us` → `1 passed`
  - evidence: docs/evidence/2026-12-10/capture-system-audio/R1.md
- [x] R2 — While a meeting records, the microphone and the system audio shall be mixed into
  the one 16 kHz timeline the recorder reads, so a sentence from either side lands in the
  transcript in order.
  - Serves: "the interviewer's questions are transcribed and the answers are not".
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_timeline_carries_both_sides` → `1 passed`
  - evidence: docs/evidence/2026-12-10/capture-system-audio/R2.md
- [x] R3 — When the tap cannot start — Screen Recording not granted, no display available,
  the stream refused — the meeting shall still record the microphone, and its state shall say
  which sides are being heard instead of claiming both.
  - Serves: "a meeting that silently records one side reads as a complete note".
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_without_the_tap_records_the_microphone_and_says_so` → `1 passed`
  - evidence: docs/evidence/2026-12-10/capture-system-audio/R3.md
- [x] R4 — When the meeting stops, the tap shall be stopped and released, so a second meeting
  in the same run is not refused by a stream the first one still holds.
  - Serves: "the second meeting of the day records nothing".
  - Gate: `cd shell/src-tauri && cargo test --lib stopping_a_meeting_releases_the_tap` → `1 passed`
  - evidence: docs/evidence/2026-12-10/capture-system-audio/R4.md
- [x] R5 — The PRD shall show the panel while both sides are heard, and again when the tap is
  refused and only the microphone is.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png` → exit 0
  - evidence: docs/evidence/2026-12-10/capture-system-audio/R5.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4). Every requirement here touches
Rust and names its own `cargo test --lib` command above.

## 4. Visual

![The panel's recording band while both sides are heard, and while only the microphone is](docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png)

The recording band already carries one line (`MeetingBanner.tsx`, `MeetingIndicator::label`):
"Recording — Meet with Andi". It gains the sources it is hearing — "Microphone + call audio"
when the tap runs, "Microphone only — allow Screen Recording" when it does not — so a person
who granted nothing sees why the note will be half a conversation. Captured from the shipping
UI once R3 lands.

## 5. Out of scope

- Screen frames in a meeting (`live-companion`, `meeting-secretary` R8).
- Per-application audio selection: the whole system output minus this process is the stream.
- Echo cancellation. The tap excludes our own output; the microphone still hears the room,
  and the limiter absorbs the overlap rather than cancelling it.
- A search for a second audio API, or a runtime fallback to the Core Audio tap.
- Anything the Telegram daemon or the CLI records.

## 6. History

- 2026-12-10 — PRD written, after the owner answered the tap question in `NEEDS-INPUT.md`:
  ScreenCaptureKit, over the Core Audio process tap.
- 2026-12-10 — The crate is not the PRD's business and was corrected here: the first draft
  named `screencapturekit`, which cannot build on this machine's macOS 15.2 SDK (its
  `apple-metal` bridge calls macOS 26 Metal APIs) and would raise the app's floor to 12.3.
  `objc2-screen-capture-kit` builds, and the owner chose to keep it — evidence in
  `docs/evidence/2026-12-10/capture-system-audio/R1.md`.
- 2026-12-10 — R1 landed: `TapShape` is the stream shape as a value and a self-recording shape
  is refused before Apple is asked; the binding is `objc2-screen-capture-kit`, because every
  release of `screencapturekit` fails to build against this machine's macOS 15.2 SDK.
- 2026-12-10 — R2 landed: `MeetingAudio` mixes the microphone and the call into the one 16 kHz
  timeline the recorder reads; the tap is opened with the meeting and a refused one falls back to
  the microphone alone.
- 2026-12-10 — R3 landed: `MeetingSources` (`Microphone + call audio` / `Microphone only — allow
  Screen Recording`) is the capture's answer carried in the state, so a one-sided note never
  reads as a complete one.
- 2026-12-10 — R4 landed: `TapOwner` releases the stream on stop and on drop, so a second meeting
  is not refused by the first one's stream.
- 2026-12-10 — R5 landed: the panel's band shows the sources, and
  `docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png` shows both states.
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar added: five guarantees hold (R1–R4 gates and the shipped screenshot), measured 5 against target 5.
- 2026-12-20 — northstar re-measured 5/5 (target 5); the user-visible path audit found the Settings permission rows kept their old status after returning from System Settings, fixed test-first so `tauri://focus` re-reads `permissions_status` too — evidence in `docs/evidence/2026-12-20/capture-system-audio/northstar.md`.
- 2026-12-23 — northstar re-measured 5/5 (target 5); the user-visible path audit found a mid-meeting source change updated the recorder but did not emit `meeting:state`, leaving the panel up to five seconds stale, fixed test-first so the forwarder notifies the panel immediately — evidence in `docs/evidence/2026-12-23/capture-system-audio/northstar.md`.
