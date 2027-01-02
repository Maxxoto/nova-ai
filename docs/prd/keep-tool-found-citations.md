---
feature: keep-tool-found-citations
branch: feat/keep-tool-found-citations
base: stage
rfc: docs/rfc/RFC-0008-base-tools.md
surface: sidecar
order: 15
depends: []
---

# Keep the citations the memory tool found

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 3/3 requirements ticked, merged in [#14](https://github.com/Maxxoto/nova-ai/pull/14); evidence in [`docs/evidence/2026-12-08/keep-tool-found-citations/`](../evidence/2026-12-08/keep-tool-found-citations/)
- **Refs:** `src/app/interfaces/sidecar/server.py:541`, `:562-563`, `:430-451` ·
  `src/app/infrastructure/tools/desktop.py:63-68` · RFC-0006 (citation guard),
  RFC-0011 F-10 (`memory_search`)

## 1. Problem

The sidecar hands the model a `memory_search` tool whose own description tells it to cite
what it finds (`tools/desktop.py:66-68`):

```
"Search the user's local memory (saved notes, facts, past Q/A). "
"Cite results as [mem_id] in the answer."
```

When the answer comes back, the citation guard marks every id that was not in the **one**
pre-retrieval (`server.py:541`, `k=5`) as fabricated and deletes it (`server.py:563`,
`:439-451`). Ids the tool returned during the loop — the ids the prompt told it to use — are
exactly the ids the guard does not know:

```python
memory_hits = await self._memory_hits(params.transcript)   # :541  only source of valid ids
...
await self._stream_text(answer_id, text)                   # :562  already sent to the panel
text, bogus = self._strip_bogus_citations(text, memory_hits, params.capture_ids)  # :563
```

Reproduced against the live tree with the sidecar's scripted client — the pre-retrieval
returns `mem_WARM`, the tool returns `mem_COLD`, the model cites `[mem_COLD]`:

```
$ PYTHONPATH=. uv run python /tmp/repro_citations.py
searches: 2
citation in the LLM answer: [mem_COLD]
streamed to the panel  : 'Krebs happens in the mitochondria [mem_COLD]. '
final answer returned  : 'Krebs happens in the mitochondria .'
citation survived      : False
stream == final answer : False
```

Two defects in one breath, both on the desktop ask path:

1. a citation the assistant earned is deleted, so the panel's grounding looks weaker than
   it is — and the stripped answer is what the transcript keeps (`server.py:568`), so the
   model's own history no longer matches what it wrote;
2. the tokens the user watched arrive are not the answer the shell receives — the panel
   shows `[mem_COLD]` and the final result string has no marker at all.

**Cost:** the user is shown a source and then not given it. On a privacy-first companion
whose promise is "cited to the capture", a citation that vanishes after it renders reads as
the app inventing sources, and the memory the user saved stops being reachable from an
answer.

## 2. Solution

Make the guard see every id the answer was allowed to use: collect the hits from each
`memory_search` (and `capture.lookup`) result the loop executes, add them to the
pre-retrieval hits, and run the guard **before** streaming — the panel gets the cleaned
answer, the returned answer is identical, and a genuinely invented id is still deleted.

| Rejected | Reason |
| --- | --- |
| Accept any id that looks like `mem_*` | That is the guard removed: the point is to catch an id the model made up |
| Strip only when the id is in no hit at all, checked after streaming | The stream is what the user sees; cleaning after it leaves the two answers disagreeing, which is defect 2 |
| Tell the model not to cite tool results | Removes the best grounding signal the product has, to satisfy a bug |
| Widen the pre-retrieval `k` instead | The tool exists because the top-5 is not enough; a bigger `k` changes latency and prompt size for every ask |

## Northstar

- **Metric:** Count of the feature's three end-to-end citation guarantees that hold: a tool-found citation survives, the streamed answer equals the final answer, and an invented citation is removed
- **Command:** `if out=$(uv run pytest -q tests/unit/test_sidecar.py::test_tool_found_citation_survives tests/unit/test_sidecar.py::test_stream_matches_answer tests/unit/test_sidecar.py::test_invented_citation_is_stripped --disable-warnings); then rc=0; else rc=$?; fi; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -1 || true); n="${n:-0}"; echo "$n"; test "$rc" -eq 0 && test "$n" -eq 3` → one number on stdout (even under `set -e`), exit 0 only when pytest succeeded and the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-30

## 3. Requirements

- [x] R1 — When a `memory_search` during the ask returns a hit, an answer citing that hit's
  id shall keep the marker.
  - Serves: the tool's own instruction is undone by the guard (defect 1).
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k tool_found_citation_survives` → `1 passed`
  · evidence: docs/evidence/2026-12-08/keep-tool-found-citations/R1.md
- [x] R2 — When an answer is streamed, the tokens the shell received shall equal the
  `answer` in the final result.
  - Serves: the panel and the transcript disagreeing (defect 2).
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k stream_matches_answer` → `1 passed`
  · evidence: docs/evidence/2026-12-08/keep-tool-found-citations/R2.md
- [x] R3 — When the answer cites an id that no lookup returned, the guard shall still
  remove it.
  - Serves: the guard must stay a guard; a fix that whitens everything is not a fix.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k invented_citation_is_stripped` → `1 passed`
  · evidence: docs/evidence/2026-12-08/keep-tool-found-citations/R3.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

## 4. Out of scope

- The 3-step tool budget (`server.py:169`) and its `agent.tool_step` progress counter.
- `session.abort` not cancelling an in-flight LLM turn.
- The 1600-character cut on the memory digest (`server.py:263`).
- The shell's rendering of citation chips (`shell/ui`); this PRD changes what the sidecar
  sends, not how the panel draws it.

## 5. History

- 2026-12-08 — PRD written from the reproduction above; the desktop-scoped replacement for
  the withdrawn Telegram consolidation proposal (PR #10).
- 2026-12-08 — R1 done: `run_tool_loop` gained an optional `on_tool_result(name, result)`
  seam and the sidecar collects `mem_*` ids from every `memory_search`/`memory_lookup` and
  `cap_*` ids from `capture_lookup`, so the guard validates against what the model was
  actually shown; `tests/unit/test_sidecar.py::test_tool_found_citation_survives` fails on
  the pre-change tree and passes now. The guard itself is unchanged — an invented id is
  still deleted, and R2 still owns the stream/final ordering.
- 2026-12-08 — R2 done: `_agent_answer` runs `_strip_bogus_citations` before `_stream_text`,
  so the tokens the panel receives, the `answer` in the result and the transcript entry are
  one string; `tests/unit/test_sidecar.py::test_stream_matches_answer` fails on the pre-R2
  tree (stream carries `[mem_FAKE]`, result does not) and passes now.
- 2026-12-08 — R3 done: `test_invented_citation_is_stripped` pins the guard end to end
  (`[mem_FAKE]` removed, `[mem_COLD]` kept) and fails on the pre-fix tree, so the run added
  no production code — the pin is the deliverable, and the guard stayed a guard.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the three end-to-end citation guarantees (`tool_found_citation_survives`, `stream_matches_answer`, `invented_citation_is_stripped`), ran the command on this Mac and measured `3` against the target `3`.
- 2026-12-15 — answered #143's review: the northstar command now selects those three tests by exact node id and exits 1 unless the count equals the target. `## Northstar` stays unnumbered because `docs/templates/prd.md` defines it that way.
- 2026-12-15 — answered #143's second review: added `|| true` inside the command substitution so a missing pytest summary still prints `0` and exits 1 under `set -e` instead of aborting before `echo`; ran the command end to end on this Mac (`3`, exit 0).
- 2026-12-19 — northstar measured again: 3/3 citation guarantees hold (tool-found citation survives, stream matches final answer, invented citation stripped), no gap found on the user-visible answer path.
- 2026-12-19 — answered #178's review: the northstar command now checks pytest's own exit status and takes the first summary count, so an error beside `3 passed` cannot read as a pass; `## Northstar` stays unnumbered because `docs/templates/prd.md` defines it that way.
- 2026-12-19 — answered #178's second review: restored `|| true` on the count pipeline so a missing pytest summary still prints `0` under `set -euo pipefail` instead of aborting before `echo`, and re-ran the updated command (`3`, exit 0) to refresh the evidence output.
- 2026-12-22 — measured the northstar again: `3` against target `3`. At target, audited the user-visible citation path and fixed one friction test-first: removing a fabricated marker no longer leaves a stray space before punctuation (`"Krebs makes ATP ."` → `"Krebs makes ATP."`); evidence in `docs/evidence/2026-12-22/keep-tool-found-citations/northstar.md`.
- 2026-12-22 — answered #210's review: marker removal now consumes only its own gap instead of rewriting the whole answer (preserving code indentation, hard breaks and prose spacing), handles `(ATP [mem_FAKE])` and line-start markers, pins the streamed delta against the dropped marker, and records the repository gate output in the evidence.
- 2026-12-23 — answered #210's second review: a marker alone on its line no longer leaves a whitespace-only line, and the indented line-start case is pinned in the citation-cleanup test.
- 2026-12-30 — measured the northstar again: `3` against target `3`. At target, audited the user-visible citation path and fixed one friction test-first: a capture id returned by `timeline_query` was stripped as fabricated even though the model was shown it (`_record_tool_result` only recorded `capture_lookup` ids); `test_timeline_found_citation_survives` failed before and passes after, and evidence is in `docs/evidence/2026-12-30/keep-tool-found-citations/northstar.md`.
