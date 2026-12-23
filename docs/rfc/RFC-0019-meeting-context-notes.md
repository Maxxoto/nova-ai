# RFC-0019 — Preprocess meeting transcripts and summarize them with meeting context

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi desktop companion)
- **Relates to:** [RFC-0007](RFC-0007-agent-brain.md) (the brain sidecar and its model seam) · [RFC-0009](RFC-0009-privacy-offline.md) (offline mode and local data) · [RFC-0018](RFC-0018-voice-activity-detection.md) (voice activity detection on the mic path)
- **Covers (PRD):** [`docs/prd/contextual-meeting-notes.md`](../prd/contextual-meeting-notes.md)
- **Measured on:** macOS 26.0.1, Apple M4, debug shell build from `origin/stage` `1687bb8`
- **Milestone:** post-M3 — a refinement of the shipped `meeting-secretary` feature

---

## 1. Summary

A finished meeting writes a flat list of raw transcript lines into the vault. The live stop
calls `meeting_capture::file_note` (`shell/src-tauri/src/meeting_capture.rs:670`), which
calls `meeting_note::write` (`shell/src-tauri/src/meeting_note.rs:94`) and renders one
`## <title>` bullet per `transcript.jsonl` line (`meeting_note.rs:55-76`). The structured
renderer already exists in the Python brain (`src/app/infrastructure/meeting/note.py:1-14`),
but it is not on the shell's live path and the shell's transcript still contains overlapping
window duplicates and no speaker/source labels.

A 60-second scripted meeting on this build produced 8 transcript lines where every adjacent
pair repeated the 2 s overlap boundary (`transcript.jsonl` lines 1–8 from the original run,
now committed under `tests/fixtures/meeting-context/`), no speaker attribution, and a note
with no Summary, Decisions or Action items (open bug #247).

**The decision:** before summarization, reconstruct the transcript (dedupe the 2 s window
overlap, repair sentence boundaries, carry microphone vs call-audio source labels and keep
each sentence's original chunk/time citations); then ask the existing brain sidecar, with
meeting context (title, rule, date, duration, language, source labels, keyterms), for a
grounded structured digest (Summary / Decisions / Action items). In offline mode the digest
is produced by a deterministic extractive fallback with no model call. The raw
`transcript.jsonl` stays untouched as provenance.

## 2. Motivation

- A user reading a meeting note gets repeated fragments and a wall of transcript instead of
  decisions and action items; the 1-minute test reproduced every duplicate boundary and a
  note with no sections.
- A user asking "who owns the follow-up?" cannot tell Samantha, Fred and Karen apart because
  the mixed timeline (`shell/src-tauri/src/meeting_recorder.rs:1-25`) has no source/speaker
  label in the transcript lines.
- A reviewer cannot trust an action item that has no citation to a real transcript line;
  the note must keep provenance per line (bug #247).
- An offline user must still get a usable note; calling a cloud model unconditionally would
  violate RFC-0009.

## 3. Scope

### In

1. Transcript preprocessing for a finished meeting: collapse overlap duplicates, rebuild
   sentence boundaries across 10 s windows, preserve chunk-index and timestamp citations.
2. Source/speaker labels on transcript lines (at minimum `microphone` vs `call`; optional
   speaker cluster when available), carried into the note digest prompt.
3. Contextual summarization through the existing brain sidecar: meeting title, rule, date,
   duration, language and keyterms inform a structured Summary / Decisions / Action items
   digest; long meetings map-reduce with dedupe in the reduce.
4. Deterministic extractive fallback when offline mode is on or the model cannot answer; no
   network call in that path.
5. Citation guard: every Summary, Decision and Action item cites a real transcript chunk
   index/time; unknown citations are rejected and the fallback is used.
6. Live stop wiring: `meeting_capture::file_note` writes the structured note (same daily-note
   append and atomic replace rules) instead of the flat bullet list, behind a rollback
   setting; a northstar verification script and tests.

### Out

- Real-time live coaching or streaming summaries during the call (the call's audio path
  stays as it is).
- Cloud transcription or cloud speaker diarization (RFC-0009 keeps audio and transcripts on
  this Mac).
- Acoustic speaker diarization in this slice (mic vs call-audio source labels are enough to
  attribute owners first; acoustic clustering can be a later RFC).
- Editing the vault note UI or adding a new Obsidian plugin.

## 4. Detailed Design

### 4.1 What the system does today

`meeting_recorder` cuts the 16 kHz timeline into 10 s windows with 2 s overlap
(`shell/src-tauri/src/meeting_recorder.rs:52-56`), transcribes each window with the local
engine and appends `TranscriptLine {index, start, end, text}` (`meeting_recorder.rs` and
`meeting_session.rs`). On stop `meeting_capture::file_note` calls `meeting_note::write`
(`meeting_capture.rs:670-692`), whose `render` emits front matter plus one bullet per raw
line (`meeting_note.rs:55-76`). The Python `note.py` renderer and `MeetingNoteWriter`
(`src/app/infrastructure/meeting/note.py:170`) already produce Summary/Decisions/Action
items, but nothing calls them from the shell and no preprocessing removes the overlap.

### 4.2 The decision

Move transcript reconstruction and digest generation to the brain sidecar, invoked by the
shell on meeting stop. The shell sends the closed session's metadata and raw transcript
chunks to a new `meeting.summarize` RPC method; the sidecar preprocesses, asks the configured
LLM (or deterministic extractive fallback when offline/failed), validates citations against
the chunks, and returns a digest; the shell renders the existing structured markdown and
appends it atomically to the vault daily note.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Feed raw overlapping transcript straight to an LLM | No preprocessing code | The 1-minute test shows every boundary repeated and sentences cut mid-word; duplicated text wastes tokens and produces duplicated or hallucinated actions |
| Summarize in Rust inside `meeting_note` | Duplicate prompt/LLM config and HTTP client in the shell | The brain sidecar already owns the configured LLM, offline policy and API key (RFC-0007); two model stacks diverge and offline handling breaks |
| Cloud transcription + diarization | Network + per-minute cost | Violates RFC-0009's local-first promise and matters most for the sensitive meeting audio |
| Acoustic speaker diarization first | New ML dependency/model and 11–13% error rate | Source labels (mic vs call audio) already distinguish many owners and need no new model; diarization can follow its own RFC |
| Keep flat transcript and just add headings | Smallest code change | Leaves duplicate text, no dedupe, no decisions/owners, and still fails the purpose of a meeting note |

**Data policy for meeting content:** meeting text follows the existing RFC-0007/RFC-0009
egress gate, not a new one. With offline mode on (the default) no meeting text leaves the
Mac — the sidecar runs the deterministic extractive fallback with no model call. With offline
mode off, the cleaned transcript is sent only to the user's configured brain LLM through the
same sidecar reasoning path (which may be a local server or a cloud endpoint, surfaced by the
existing cloud indicator); nothing is sent to any other service. Cloud transcription or
diarization stays rejected as above.

### 4.3 Measurement protocol

Fixture: the 60 s three-voice Project Atlas meeting committed at
`tests/fixtures/meeting-context/` (`script.txt` + `meeting_1min.wav`, 16 kHz mono, ~1.8 MB,
reproduced from the `qa-evidence/2026-12-23/meeting-1min/` run) with known decisions and
action items. Command:
`bash scripts/verify-meeting-context-notes.sh` prints one number on stdout, exit 0 only at
target 6: (1) overlap duplicates removed with citations kept, (2) source/speaker labels on
lines, (3) Summary/Decisions/Action items populated with owners/deadlines, (4) every claim
cites a real chunk, (5) live stop writes the structured note under the vault, (6) offline
mode produces a structured note without a model call. Run 3 times on the same build; target
is 6/6 each run.

### 4.4 Packaging

No new runtime dependency or model is bundled: preprocessing and digest validation are pure
Python in `src/app/infrastructure/meeting/` behind the existing sidecar; the shell uses the
existing sidecar channel. The northstar command is self-contained in the checkout:
`scripts/verify-meeting-context-notes.sh` reads only the committed fixture at
`tests/fixtures/meeting-context/{script.txt,meeting_1min.wav}` (the 1.8 MB wav is committed),
so it runs on any checkout and never depends on `~/.orca/...`.

### 4.5 Rollback

A `meeting_context_summary` setting (default on once shipped) flips back to the current
`meeting_note::write` flat-transcript path when set to `off`; the raw `transcript.jsonl` and
`audio.wav` formats are unchanged, so the old path still reads every meeting. The sidecar's
new method is additive; reverting the shell call restores the old note without a data
migration.

## 5. Interfaces and data structures

- `meeting.summarize` — sidecar JSON-RPC method: params `{title, rule, started_ms,
  duration_seconds, language, sources, chunks:[{index,start,end,text,source}]}`; result
  `{summary:[{text,chunks,time}],decisions:[...],action_items:[{text,owner,deadline,chunks,time}],mode}`.
- `TranscriptLine` gains optional `source` (`microphone` | `call`) and speaker cluster field
  while keeping its existing `index`, `start`, `end`, `text` fields.
- `preprocess_transcript(chunks)` — pure Python function returning reconstructed
  `CitedSentence` objects with original chunk indexes/times.
- `MeetingDigest` / `MeetingNoteWriter` — existing Python types extended with validated
  citations and deterministic `extractive_digest(chunks)` fallback.
- `scripts/verify-meeting-context-notes.sh` — prints the northstar count.
- `meeting_context_summary` setting; log lines `meeting note summarized (<mode>)` and
  `meeting note fallback: <reason>`.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Overlap dedupe drops unique words | A sentence loses its ending or a name | Match only overlapping prefix/suffix token runs ≥ threshold; tests keep unique boundary words; raw transcript remains provenance |
| Hallucinated decision/action item | A note claims something not said | Validate every citation against real chunks; drop invalid items; deterministic fallback when none remain |
| Sidecar unavailable or slow on stop | Meeting stops without a note | Shell times out `meeting.summarize` and falls back to the existing flat-transcript `meeting_note::write` path (the §4.5 rollback path), so a note is always written; stop still closes the session and keeps audio/transcript. The sidecar-side extractive fallback covers offline/failed model, not a missing sidecar |
| Offline mode leaks a network call | User turns offline on and sees cloud delay | Offline check before `meeting.summarize`; extractive fallback test with no client call |
| Sensitive transcript sent to a cloud-configured LLM | Meeting text leaves the Mac while offline is off | Existing RFC-0007/0009 egress gate; offline on (default) makes no model call and the cloud indicator shows any cloud request |
| Speaker ownership misattributed | Wrong owner on an action item | Label mic vs call source; leave owner blank when unstated; full diarization deferred |
| ASR name/term errors | Google Workspace/Project Atlas wrong in summary | Pass title/keyterms/context to the model; keep citations; don't invent facts not supported by cleaned transcript |
| Long meeting exceeds model context | Truncated summary or failure | Topic-aware map-reduce in fixed windows with dedupe in reduce; measure long fixture |

## 7. Open questions

None blocking. The first slice uses mic vs call-audio source labels only; acoustic
multi-speaker diarization is deliberately deferred to a later RFC (see §3 Out).

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| Brain sidecar LLM client | existing RFC-0007 stack | current `src/app/interfaces/sidecar` | Configured model and offline policy; no new service |
| Python meeting modules | existing repo code | `src/app/infrastructure/meeting/` | Existing chunker/note/writer tests and structured renderer |
| Local STT transcript | existing shell path | `meeting_session::transcript.jsonl` | Raw input with chunk index/timestamps |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Preprocess overlap and sentence boundaries with citations | `R1` | `uv run pytest -q tests/unit/test_meeting_preprocess.py::test_overlap_dedupe_keeps_citations` → `1 passed` |
| §4.2 | Source/speaker labels on transcript lines | `R2` | `cargo test --lib meeting_transcript_lines_carry_source_label` → `1 passed` |
| §4.2 | Contextual structured digest with decisions/actions | `R3` | `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_summarizes_decisions_actions_with_context` → `1 passed` |
| §4.2 | Citation validation and rejection of invented lines | `R4` | `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_rejects_unknown_citations` → `1 passed` |
| §4.2 | Live stop writes structured note into daily vault note | `R5` | `cargo test --lib meeting_stop_writes_structured_note` → `1 passed` |
| §4.2 | Offline deterministic fallback with no network call | `R6` | `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_offline_fallback_needs_no_model_call` → `1 passed` |
| §4.5 | Rollback setting off writes the flat-transcript note | `R7` | `cargo test --lib meeting_context_summary_off_writes_flat_note` → `1 passed` |

## 10. Milestone alignment

post-M3 refinement of `meeting-secretary`; it unblocks the note quality gap in bug #247 and
makes the meeting notes useful before any new meeting surface is added. It should land after
the current QA bug fixes, before new feature proposals.

## 11. Changelog

- 2026-12-23 — RFC written from the 1-minute meeting test and web research on meeting
  preprocessing/summarization.
- 2026-12-23 — review fixes: shell falls back to the flat-transcript path when
  `meeting.summarize` times out; stated the meeting-content egress policy; pinned the
  committed fixture for the northstar command; added R7 rollback mapping; resolved the open
  question.
