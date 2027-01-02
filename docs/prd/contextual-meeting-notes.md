---
feature: contextual-meeting-notes
branch: feat/contextual-meeting-notes
base: stage
rfc: docs/rfc/RFC-0019-meeting-context-notes.md
surface: shell
visual: false
order: 200
depends: []
---

# Contextual meeting notes

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/meeting_capture.rs:670` (`file_note`), `shell/src-tauri/src/meeting_note.rs:55-76` (flat bullet render), `src/app/infrastructure/meeting/note.py:1-14` (structured renderer not live), bug #247, and the 1-minute meeting fixture committed at `tests/fixtures/meeting-context/` (`script.txt` + `meeting_1min.wav`)

## 1. Problem

A finished meeting is written to Obsidian as a wall of raw transcript bullets. On
`origin/stage` `1687bb8`, a 60.28 s scripted three-voice meeting produced 8 transcript lines
where every adjacent pair repeated the 2 s window-overlap boundary (`...beta feedback from
the pilot customers.` followed by `And the beta feedback from the pilot customers.`), with
no speaker or source labels and truncated mid-sentence fragments (`I think we should ship
the beta without.` / `I will also` / `the nightly job next.`). The vault note was:

```markdown
## Meeting

- Good morning, everyone. ... [00:08]
- And the beta feedback from the pilot customers. ... [00:16]
...
```

There are no `Summary`, `Decisions` or `Action items` sections, and the meeting context
(title, rule, language, source speakers, keyterms) never reaches any summarization step.
The existing Python structured renderer (`src/app/infrastructure/meeting/note.py`) is not
called by the live stop path (`meeting_capture.rs:670` → `meeting_note.rs:94`). The result is
a note nobody can re-read to find who owns what, and a gap already reported as bug #247.

Cost: a meeting's decisions and follow-ups must be reconstructed by hand from a duplicated
raw transcript, and an action item has no source or owner to check against.

## 2. Solution

Preprocess the live transcript before the note is written — collapse the 2 s overlap
duplicates, repair sentence boundaries across windows, keep microphone vs call-audio source
labels and preserve each sentence's original chunk/time citation — then ask the existing
brain sidecar for a grounded structured digest using the meeting's context (title, rule,
date, duration, language, source speakers, keyterms). Render Summary, Decisions and Action
items with verified citations, and use a deterministic extractive fallback when offline
mode is on or the model cannot answer. The raw transcript remains untouched as provenance.

| Rejected | Reason |
| --- | --- |
| Send the raw overlapping transcript to an LLM | Every 2 s boundary is duplicated and sentences are cut mid-word; tokens are wasted and summaries duplicate or invent actions |
| Summarize inside Rust | Duplicates the brain's configured LLM, offline policy and key handling that the sidecar already owns (RFC-0007) |
| Cloud transcription or diarization | Violates the local-first promise for the most sensitive audio the app holds (RFC-0009) |
| Acoustic multi-speaker diarization in this slice | Heavy local model and known error rates; mic vs call-audio source labels already attribute many owners and need no new model |
| Keep the flat transcript | Leaves duplication, missing sections and no owner/provenance in the note |

## Northstar

- **Metric:** Count of the six guarantees that hold on the 60 s Project Atlas meeting fixture: overlap duplicates removed with citations kept, source/speaker labels on transcript lines, Summary/Decisions/Action items populated with owners/deadlines, every claim cites a real chunk, live stop writes the structured note into the vault, offline mode produces a structured note with no model call
- **Command:** `bash scripts/verify-meeting-context-notes.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 6
- **Last measured:** 6 — 2026-12-30

## 3. Requirements

- [x] R1 — When a meeting closes, the transcript preprocessor shall collapse the 2 s
  window-overlap duplicates and repair sentence boundaries across adjacent windows while
  preserving each surviving line's original chunk index and timestamp citation.
  - Serves: duplicate boundary text and truncated fragments in the meeting note
  - Gate: `uv run pytest -q tests/unit/test_meeting_preprocess.py::test_overlap_dedupe_keeps_citations` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R1.md
- [x] R2 — When a transcript line is captured, the shell shall record whether it came from
  the microphone or the call audio (and an optional speaker cluster when available), and
  the note pipeline shall carry that source label into the summary input.
  - Serves: an action item has no owner because the mixed timeline lost who said what
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_transcript_lines_carry_source_label` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R2.md
- [x] R3 — When a meeting is summarized, the brain shall use the meeting's context (title,
  rule, date, duration, language, source labels, keyterms) to produce Summary, Decisions
  and Action items, naming an owner and deadline whenever the transcript states them.
  - Serves: the note is a raw wall of text with no decisions or follow-ups
  - Gate: `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_summarizes_decisions_actions_with_context` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R3.md
- [x] R4 — When the summarizer returns a decision or action item, the note pipeline shall
  accept it only if every cited chunk exists in the meeting's transcript; an unknown
  citation shall be rejected and the deterministic fallback used when no grounded line
  remains.
  - Serves: an action item cannot be checked against what was actually said
  - Gate: `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_rejects_unknown_citations` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R4.md
- [x] R5 — When a meeting stops in the live desktop app, the shell shall write the
  structured note (front matter plus Summary, Decisions and Action items with citations)
  into the configured daily vault note, keeping the existing append-only and atomic-replace
  rules.
  - Serves: the live stop path writes flat bullets while the structured renderer is unused
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_stop_writes_structured_note` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R5.md
- [x] R6 — While offline mode is on, the meeting note shall still be structured using a
  deterministic extractive fallback, with no network or model call.
  - Serves: an offline user gets no usable note or leaks a request
  - Gate: `uv run pytest -q tests/unit/test_meeting_context_summary.py::test_offline_fallback_needs_no_model_call` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R6.md
- [x] R7 — When the `meeting_context_summary` setting is `off`, closing a meeting shall
  write the existing flat-transcript note unchanged; when `on` (the default), closing a
  meeting shall write the structured note from R5.
  - Serves: the rollback toggle is advertised without a gate, so the safety net can regress silently
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_context_summary_off_writes_flat_note` → `1 passed` · evidence: docs/evidence/2026-12-23/contextual-meeting-notes/R7.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`.

## 4. Out of scope

- Real-time in-call summaries or coaching while the meeting is still running.
- Cloud transcription or cloud speaker diarization.
- Acoustic multi-speaker diarization in this first slice (mic vs call-audio source labels
  land here; acoustic clustering is a later RFC).
- Obsidian plugin or vault UI changes beyond the note document.

## 5. History

- 2026-12-23 — PRD written from the 1-minute meeting test and internet research on meeting
  transcript preprocessing and grounded summarization.
- 2026-12-23 — review fixes: added R7 for the `meeting_context_summary` off rollback path,
  pinned the committed `tests/fixtures/meeting-context/` fixture, renumbered History.
- 2026-12-23 — R1 done: transcript preprocessor collapses overlap duplicates and repairs
  sentence boundaries while keeping original chunk/timestamp citations
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R1.md`).
- 2026-12-23 — R2 done: shell transcript lines carry `source` (`microphone` | `call`) and
  optional `speaker`, and the note summary input includes the source label
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R2.md`).
- 2026-12-23 — R3 done: the summary prompt carries meeting context (title, rule, date,
  duration, language, sources, keyterms), parses Summary/Decisions/Action items with
  citations, and renders action-item owners and deadlines
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R3.md`).
- 2026-12-23 — R4 done: citations to chunks that do not exist are rejected, and the
  deterministic extractive fallback is used when no grounded line remains
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R4.md`).
- 2026-12-23 — R5 done: live meeting stop asks the brain's `meeting.summarize` RPC for a
  grounded digest and writes front matter plus Summary, Decisions and Action items with
  citations into the daily vault note, falling back to the flat note when the brain is
  unavailable (`docs/evidence/2026-12-23/contextual-meeting-notes/R5.md`).
- 2026-12-23 — R6 done: offline mode returns the deterministic extractive digest from
  `summarize_meeting` without invoking the model seam, and the sidecar `meeting.summarize`
  RPC answers offline with no model client call
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R6.md`).
- 2026-12-23 — R7 done: `meeting_context_summary` defaults on, and when off the live stop
  path writes the flat-transcript note unchanged without asking the brain
  (`docs/evidence/2026-12-23/contextual-meeting-notes/R7.md`).
- 2026-12-30 — northstar measured at 6/6: the command the PRD named
  (`scripts/verify-meeting-context-notes.sh`) was not checked in, so it was added to run
  the six fixture gates and the metric was recorded
  (`docs/evidence/2026-12-30/contextual-meeting-notes/northstar.md`).
