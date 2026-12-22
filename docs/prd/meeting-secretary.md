---
feature: meeting-secretary
branch: feat/meeting-secretary
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: shell
visual: true
order: 100
depends: []
---

# Meeting secretary

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 9/9 requirements ticked, merged in [#53](https://github.com/Maxxoto/nova-ai/pull/53); evidence in [`docs/evidence/2026-12-10/meeting-secretary/`](../evidence/2026-12-10/meeting-secretary/)
- **Refs:** `shell/src-tauri/src/voice.rs:1-4` (this module owns **the
  microphone** stream and the model) · `:65` (cpal callback down-samples the
  device rate to 16 kHz) · `shell/src-tauri/src/permissions.rs:9-13`
  (screen recording, microphone, accessibility) · `shell/src-tauri/src/capture.rs:230-237`
  (`Window::all()` with `app_name` + `title`) · `src/app/interfaces/sidecar/server.py:868-877`
  (the four methods the sidecar answers, none outliving one ask) ·
  `capture_image.py:39` (`MAX_EDGE_PX = 1568`, the vision budget) ·
  `capture_store.rs` (retention policy, quota, hashed dedupe) · RFC-0004
  (voice input), RFC-0003 §4.7 (store controls)

## 1. Problem

A meeting is the one hour of the day where the product records nothing. Ruoxi
holds the microphone only while ⌥⇧V is held (`voice.rs:1-4`): press, speak,
release, one question, one answer. Nothing listens to the other side of the call,
nothing outlives the ask, and nothing is written down.

The two halves of a meeting are both missing, and both for the same reason — the
app only ever captures what the user points at:

```
$ grep -rnE "SCStream|capturesAudio|AudioHardwareCreateProcessTap|ScreenCaptureKit" \
    --include=*.rs --include=*.py shell/src-tauri/src src | wc -l
       0
```

No system-audio path exists at all, so the interviewer's voice — the half that
matters — is unreachable; `voice.rs` is a microphone and only a microphone. The
sidecar has nothing that lives longer than a single `session.ask`
(`server.py:868-877`: `session.ask`, `session.reflect`, `config.test`,
`session.abort`), so there is nowhere for a transcript to accumulate.

And there is nowhere to put the notes: the vault does not exist as a concept —

```
$ grep -rniE "obsidian|vault" --include=*.rs --include=*.py --include=*.tsx \
    shell/src-tauri/src src shell/ui/src | wc -l
       0
```

Cost: a call ends and the decisions in it are reconstructed from memory, in the
same evening, badly. A meeting that was not written down did not happen.

## 2. Solution

Detect the meeting from the window that is on screen, listen to both sides at
once — system audio through ScreenCaptureKit, the microphone through the cpal
path that already exists — chunk and transcribe on this Mac, and write a
structured note into the user's Obsidian vault, whose location is a settings
value. The transcript stays as the note's provenance; the note is what a person
reads.

The window list already answers "is a meeting on?" (`capture.rs:230-237`), so
detection is a pure function over windows that the shell can enumerate today.
The vault is a directory path in `Settings`, resolved and validated once, and a
note is written atomically (temp-then-rename, the pattern the thumbnail cache
already uses).

| Rejected | Reason |
| --- | --- |
| Transcribe in the cloud and stream audio out | The product's whole promise is that the microphone and the screen stay on this Mac (`README.md`). Meetings are the most sensitive audio the app will ever hold; whisper.cpp is already vendored (`voice.rs:2`) and runs a PTT clip today. |
| Keep the transcript only, no note | A transcript is a wall of text nobody re-reads. The value is decisions and action items with the meeting as provenance. |
| Detect meetings by URL (browser automation) | Ruoxi has no browser integration and no per-site permissions; a window title and app name are already in hand and cost nothing. |
| A new sidecar process per meeting | The sidecar is a single stdio process the shell supervises; a second one doubles the model load and the failure surface. One `session.meeting.*` method family on the existing process is smaller. |

## Northstar

- **Metric:** Count of the feature's ten end-to-end guarantees that hold: a window matches a meeting rule, both audio sources mix without clipping, a running stream yields contiguous overlapping chunks, a closed session writes audio and transcript to disk, an unclosed session survives a restart, a vault path must be an existing directory, a note renders front matter and citations, a meeting appends to the day's note, stopping keeps the partial transcript, and the tray and panel name the running meeting
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list)" || printf 'meeting-secretary northstar: cargo test --list failed, so none of the seven rust legs ran\n' >&2; for t in meeting::tests::meeting_candidates_match_the_default_rules mixer::tests::mixer_keeps_both_sources_without_clipping meeting_session::tests::meeting_session_writes_audio_and_transcript meeting_session::tests::a_meeting_that_never_closed_is_still_there_after_a_restart settings::tests::vault_path_must_be_an_existing_directory meeting_recorder::tests::stopping_a_meeting_keeps_the_partial_transcript meeting_recorder::tests::a_running_meeting_names_itself_in_the_tray_and_the_panel; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$t" >&2; fi; done; for p in tests/unit/test_meeting_chunker.py::test_emits_contiguous_chunks tests/unit/test_meeting_note.py::test_renders_front_matter_and_citations tests/unit/test_meeting_note.py::test_appends_to_existing_daily_note; do if out=$(uv run pytest -q "$p" --disable-warnings) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'meeting-secretary northstar leg failed: %s\n' "$p" >&2; fi; done; echo "$n"; test "$n" -eq 10` → one number on stdout, exit 0 only when the count equals the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; each pytest leg requires its exact node id to run and report `1 passed`; a leg that fails is named on stderr, and a `--list` step that fails is named once, so a short count says which guarantee broke or that no rust leg could run at all)
- **Target:** 10
- **Last measured:** 10 — 2026-12-23

## 3. Requirements

- [x] R1 — While a window matches a meeting rule, the shell shall treat a meeting
  as active; matching shall be a pure function over `(app, title)` with built-in
  rules for Google Meet, Zoom and Teams and user rules taking precedence.
  - Serves: "nothing notices that a meeting started".
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_candidates_match_the_default_rules` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R1.md
- [x] R2 — When a meeting is active, the shell shall record the system audio and
  the microphone at the same time into one 16 kHz mono timeline, without
  clipping when both speak.
  - Serves: the other side of the call is unreachable.
  - Gate: `cd shell/src-tauri && cargo test --lib mixer_keeps_both_sources_without_clipping` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R2.md
- [x] R3 — While audio is arriving, the transcriber shall emit contiguous,
  monotonically timestamped text chunks with a 2 s overlap, skipping silence, so
  the transcript can be appended while the meeting is still running.
  - Serves: nothing accumulates across an ask.
  - Gate: `uv run pytest -q tests/unit/test_meeting_chunker.py -k emits_contiguous_chunks` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R3.md
- [x] R4 — When a meeting ends (the rule stops matching, or the user stops it),
  the session shall be closed with its audio and `transcript.jsonl` on disk under
  the capture store's root, and shall survive a restart so a half-noted meeting
  can still be written.
  - Serves: a meeting that was not written down did not happen.
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_session_writes_audio_and_transcript` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R4.md
- [x] R5 — When the user picks an Obsidian vault in Settings, the path shall
  round-trip through `Settings` as an absolute path, be rejected if it does not
  exist or is not a directory, and be shown in the row that set it.
  - Serves: "there is nowhere to put the notes".
  - Gate: `cd shell/src-tauri && cargo test --lib vault_path_must_be_an_existing_directory` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R5.md
- [x] R6 — When a meeting ends and a vault is configured, the notes shall be
  rendered as one markdown document with front-matter (date, duration, rule that
  matched) and the sections Summary, Decisions, Action items, each citing the
  transcript line it came from.
  - Serves: notes a person reads instead of a wall of text.
  - Gate: `uv run pytest -q tests/unit/test_meeting_note.py -k renders_front_matter_and_citations` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R6.md
- [x] R7 — When the note lands in a vault that already has a note for that day,
  the writer shall append under a `## <meeting title>` heading and never
  overwrite an existing file: temp-then-rename, refusing a write outside the
  vault root.
  - Serves: a daily log the user already keeps, not a directory of strangers.
  - Gate: `uv run pytest -q tests/unit/test_meeting_note.py -k appends_to_existing_daily_note` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R7.md
- [x] R8 — While a meeting is recording, the tray and the panel shall show it,
  ⌥⇧D shall stop it, and stopping shall keep the partial transcript rather than
  discarding it.
  - Serves: a background recorder that cannot be seen or stopped is a spy.
  - Gate: `cd shell/src-tauri && cargo test --lib stopping_a_meeting_keeps_the_partial_transcript` → `1 passed`
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R8.md
- [x] R9 — The PRD shall show the meeting state and the vault row.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/meeting-secretary/ui-meeting-indicator.png` → exit 0
  - evidence: docs/evidence/2026-12-10/meeting-secretary/R9.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R2, R4, R5
and R8 touch Rust and name their own `cargo test --lib` command above.

## 4. Visual

![Meeting indicator in the panel and the Obsidian vault row in Settings](docs/evidence/2026-12-10/meeting-secretary/ui-meeting-indicator.png)

The panel with a meeting active ("Recording — Meet with Andi"), the stop control,
and the Settings row that picks the vault. Captured from the shipping UI once R8
and R5 land.

## 5. Out of scope

- Speaker diarisation ("who said what"). One timeline, one transcript; names are
  what the note's summary infers from context, marked as inferred.
- Joining or driving the meeting app — no bot account, no invite, no calendar
  integration.
- Video, screen share contents or any part of the meeting that is not audio.
- Cloud transcription, and any upload of meeting audio while offline mode is on.
- Real-time assistance during the call (prompted answers are M2's live loop, not
  this PRD).

## 6. History

- 2026-12-10 — PRD written. Milestone 1 of the companion line: meetings become
  the second thing the app listens to, and the first that it writes down.
- 2026-12-10 — R1 done: `meeting::window_is_a_meeting` answers from `(app, title)` with
  Google Meet, Zoom and Teams defaults, user rules consulted first
  (`docs/evidence/2026-12-10/meeting-secretary/R1.md`).
- 2026-12-10 — R2 done: `mixer::TimelineMixer` joins the microphone and the system audio into
  one 16 kHz mono stream — downmix, carried-cursor resampling, soft-limited sum that peaks
  under full scale with both sides at full scale
  (`docs/evidence/2026-12-10/meeting-secretary/R2.md`). The system-audio tap itself has no
  dependency-free path in the crate; the choice of tap is with the owner in `NEEDS-INPUT.md`.
- 2026-12-10 — R3 done: `meeting::chunker::MeetingChunker` cuts the running stream into 10 s
  windows that overlap by 2 s, keeps absolute timestamps across windows it drops for silence,
  and hands each loud window to a `transcribe` seam; `MeetingTranscriber` drops a window the
  model hears nothing in, and `flush()` keeps the tail of a call that stops mid-window
  (`docs/evidence/2026-12-10/meeting-secretary/R3.md`).
- 2026-12-10 — R4 done: `meeting_session::MeetingSession` appends the mixed timeline to
  `meetings/<ulid>/audio.wav` (16 kHz mono int16-le PCM, header finished on close) and the
  heard chunks to `transcript.jsonl` under the capture store's root; `close` records
  `rule_ended` or `user_stopped` in an atomically written manifest, and `MeetingSessionStore`
  reads meetings back from the disk — a session that never closed reads as `recording` and can
  be resumed (`docs/evidence/2026-12-10/meeting-secretary/R4.md`).
- 2026-12-10 — R5 done: `settings::validate_vault_path` refuses a relative path, a folder that
  is not there and a file, and returns the canonical absolute folder; `Settings.vault_path`
  stores it (`None` keeps no vault) and `set_vault_path` validates before it saves, so the
  Settings → Meetings row shows the path it actually stored and the reason under it when it
  refuses (`docs/evidence/2026-12-10/meeting-secretary/R5.md`). The row takes a typed or
  pasted path — a native folder picker needs a dependency the owner has to approve
  (`NEEDS-INPUT.md`).
- 2026-12-10 — R6 done: `meeting::note` renders a finished meeting as one markdown document —
  front matter with `date`, `duration`, `rule` and `meeting`, then Summary, Decisions and
  Action items, every line carrying `[chunk <index> · <mm:ss>]` back to `transcript.jsonl`; a
  citation to a line the meeting does not have is refused rather than written, and
  `MeetingNoteWriter` is the model seam that reads the transcript once
  (`docs/evidence/2026-12-10/meeting-secretary/R6.md`).
- 2026-12-10 — R7 done: `meeting.writer.VaultNoteWriter` appends a rendered note into
  `<vault>/<YYYY-MM-DD>.md` under `## <meeting title>`, leaving what the user wrote that day
  as a verbatim prefix and contributing the meeting's front matter only to the note that
  creates the day; the new note is assembled in full, `fsync`ed to a temp file in the vault
  and `os.replace`d over the target, and a day path that resolves outside the vault or a
  vault that is not a directory is refused instead of written
  (`docs/evidence/2026-12-10/meeting-secretary/R7.md`).
- 2026-12-10 — R8 done: `meeting_recorder::MeetingRecorder` holds the call between the session
  and the note — it buffers the mixed timeline into the transcriber's own 10 s windows with a
  2 s overlap, appends each line as it is heard, and on stop transcribes the seconds since the
  last window before closing the session as `user_stopped`, so the partial transcript is kept
  instead of replaced. `MeetingIndicator` is the one value the tray and the panel render — the
  words, the elapsed time and `Alt+Shift+D` as the stop key — and `stop_active` answers `None`
  when nothing was recording, so the shortcut keeps its RFC-0011 meaning. Drawing those words
  in the tray and the panel is R9; the capture loop that starts a recording waits on R2's
  audio-tap decision in `NEEDS-INPUT.md` (`docs/evidence/2026-12-10/meeting-secretary/R8.md`).
- 2026-12-10 — R9 done: the panel carries the meeting it is recording — `MeetingState` is the
  indicator flattened plus the shell's own `label`, `meeting_indicator` reads it on show and
  every 5 s, and `meeting_stop` is the stop control, answering the state after the stop. The
  band shows `Recording — Meet with Andi`, the call's clock and `Stop · ⌥⇧D`, and hides when
  nothing is recording. `shell/ui/scripts/capture-design-screens.mjs` renders the shipping
  build and composes the PRD's image from it — the panel in the dawn and the night theme
  beside the Settings vault row (`docs/evidence/2026-12-10/meeting-secretary/R9.md`).
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-14 — R2 and R3 corrected after the meeting stopped transcribing anything: every
  session since 2026-12-11 held a 44-byte `audio.wav` and an empty `transcript.jsonl` while the
  tray said it was recording. Two defects, one behind the other — `system_audio`'s copy of
  ScreenCaptureKit's samples asked CoreMedia for an oversized `AudioBufferList` and was refused
  with `-12737` for all 249 buffers five seconds of tap delivered, and `TimelineMixer::drain`
  then waited forever on the side that delivered nothing, discarding the microphone too. The
  copy now sizes the list from the size CoreMedia reports, a side that stays silent past two
  seconds is written off with silence where it should have been (and the state says
  `MicrophoneOnly`), and the held tail is released on stop. Reproduced and verified with
  `cargo run --example meeting_probe`: 44 bytes and 0 lines before, 802080 bytes and a whisper
  transcript of the captured call audio after (`fix/shell-meeting-hears-nothing`).
- 2026-12-15 — northstar job: defined the metric as the ten end-to-end guarantees (meeting detected from a window, both audio sources mixed without clipping, contiguous overlapping chunks, session audio and transcript on disk, session survives a restart, existing vault directory required, note renders front matter and citations, daily note appended not overwritten, stop keeps the partial transcript, tray and panel name the running meeting), ran the command on this Mac and measured `10` against the target `10`.
- 2026-12-15 — review answer: each northstar leg names itself on stderr when it fails, keeping the single count on stdout so a short number says which guarantee broke.
- 2026-12-20 — review answer: the northstar command keeps cargo and pytest stderr on every leg, so a red build names its cause instead of only the failing leg.
- 2026-12-20 — measured 10 of 10 again; the user-visible path was audited at target and ⌥⇧D now stops a recording meeting as the pill and the panel already promise, with the tray line refreshed after every stop (`the_dismiss_shortcut_stops_a_running_meeting`).
- 2026-12-23 — measured 10 of 10 again; audited the user-visible stop path and fixed the advertised shortcut drift: a rebound dismiss hotkey (RFC-0011) now updates the recording pill, tray tooltip and panel banner instead of leaving ⌥⇧D painted on controls while the shell registered another key (`the_pill_names_the_registered_dismiss_shortcut`, `the_panel_reads_the_meeting_as_one_flat_object`, `the_panel_banner_names_the_configured_dismiss_shortcut`).
