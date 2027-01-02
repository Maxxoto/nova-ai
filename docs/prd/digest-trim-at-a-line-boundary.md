---
feature: digest-trim-at-a-line-boundary
branch: feat/digest-trim-at-a-line-boundary
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: sidecar
order: 25
depends: []
---

# Trim the memory digest at a fact boundary

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 3/3 requirements ticked, merged in [#16](https://github.com/Maxxoto/nova-ai/pull/16); evidence in [`docs/evidence/2026-12-08/digest-trim-at-a-line-boundary/`](../evidence/2026-12-08/digest-trim-at-a-line-boundary/)
- **Refs:** `src/app/interfaces/sidecar/server.py:266-272` (the cut), `:491-493` (the
  injection) · RFC-0007 §4.2 (context layers, "Procedural digest … ~400" soft cap,
  "overflow triggers layer-specific trimming")

## 1. Problem

The always-load layer of facts about the user is cut with a slice:

```python
digest = str(text)[:1600] if text else ""          # server.py:270
```

The number is calibrated (`1600` characters ≈ the ~400-token soft cap RFC-0007 §4.2 pins on
the procedural digest), but the cut is blind: it lands wherever character 1600 falls. Two
things follow, both silent.

Reproduced against the live tree — a digest whose 1600th character falls inside the sister
fact, and a later fact after it:

```
$ uv run python /tmp/repro_digest.py
digest from upstream   : 1667 chars
digest in the prompt   : 1600 chars
prompt ends with       : " notes; \n- 2026-12-01 — User's sister is name"
full fact visible?     : False
truncation marker?     : False
later fact dropped?    : True
```

1. **A bisected fact.** The model is handed `User's sister is name` — a broken sentence in
   the block it is told are known facts, so the only honest thing it can do with that line is
   misquote it or drop it.
2. **A silent drop.** Every fact after the boundary disappears with nothing in the prompt
   saying so. `- 2026-12-02 — User ships on Fridays.` is gone, and the model cannot tell a
   digest that holds two facts from one that lost twenty.

RFC-0007 §4.2 is explicit that overflow triggers **layer-specific trimming** — "summarize
episodic, drop lowest-scored memory hits" — not a byte cut, and that "caps are defaults,
tunable". Today there is one cut, applied to characters, with no record of what it removed.

**Cost:** the companion is asked a question it holds a fact about and answers from half a
sentence, with no signal to the user or the model that the rest existed. On a product whose
promise is "remembered, and cited", a fact that is present in memory but absent from every
answer is indistinguishable from a fact that was never saved.

## 2. Solution

Trim the digest in facts, not characters: keep whole lines up to the cap, cut at the last
newline that fits, and append one explicit marker line naming how many lines did not fit, so
the model reads a complete block and knows it is partial. A digest that fits is returned
byte-identical, so trimming can never edit a fact it did not have to drop.

| Rejected | Reason |
| --- | --- |
| Raise the cap | RFC-0007 §4.2 calibrated it; every extra token is spent on every ask, and the defect is the boundary, not the size |
| Keep the byte cut and append `…` | Still ships `User's sister is name`; the model quotes a partial fact with a decorative ellipsis after it |
| Tell the model "ignore incomplete lines" | An instruction the model may ignore, in exchange for the cap it cannot verify |
| Trim in the Rust digest generator instead | The generator does not know the ask path's budget, and `memory.digest` is also read by surfaces with a different cap |

## Northstar

- **Metric:** Count of the feature's four prompt guarantees that hold: a capped digest ends on a whole fact line, dropped facts are named in a truncation marker that counts only facts, a fitting digest is returned byte-identical, and a digest whose only overflow is trailing blank lines carries no marker
- **Command:** `out=$(uv run pytest -q tests/unit/test_sidecar.py::test_digest_ends_at_a_line_boundary tests/unit/test_sidecar.py::test_digest_marks_what_it_dropped tests/unit/test_sidecar.py::test_digest_under_cap_unchanged tests/unit/test_sidecar.py::test_digest_marker_counts_only_dropped_facts --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 4 && printf '%s\n' "$out" | grep -qE '^4 passed(, [0-9]+ warnings?)? in [0-9.]+s( \([0-9]+:[0-9]{2}:[0-9]{2}\))?$'` → one number on stdout, exit 0 only at the target
- **Target:** 4
- **Last measured:** 4 — 2026-12-30

## 3. Requirements

- [x] R1 — When the digest is longer than the cap, the injected block shall end on a complete
  fact line, never on a partial one.
  - Serves: a bisected fact reaching the model as a known fact.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k digest_ends_at_a_line_boundary` → `1 passed`
  · evidence: docs/evidence/2026-12-08/digest-trim-at-a-line-boundary/R1.md
- [x] R2 — When facts were dropped to fit the cap, the block shall say so in the prompt, so a
  missing fact is never read as an absent one.
  - Serves: the silent drop of every fact past the boundary.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k digest_marks_what_it_dropped` → `1 passed`
  · evidence: docs/evidence/2026-12-08/digest-trim-at-a-line-boundary/R2.md
- [x] R3 — When the digest fits the cap, the block shall be byte-identical to what
  `memory.digest` returned.
  - Serves: trimming must not edit facts it does not have to drop.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k digest_under_cap_unchanged` → `1 passed`
  · evidence: docs/evidence/2026-12-08/digest-trim-at-a-line-boundary/R3.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

## 4. Out of scope

- The 1600-character number itself; recalibrating the cap belongs to RFC-0007.
- The Rust digest generator in `shell/src-tauri/src/memory.rs`; this PRD changes the sidecar's
  injection, not the file it reads.
- The same class of cut on the episodic window (`server.py`, `turn["a"][:400]`) and on tool
  results (`_MAX_RESULT_CHARS`).
- Summarizing the dropped tail with the LLM; that is a consolidation job (RFC-0006 §4.6), not
  a prompt-assembly trim.

## 5. History

- 2026-12-08 — PRD written from the reproduction above.
- 2026-12-08 — R1 done: `_trim_digest` keeps whole fact lines up to the 1600-character cap
  (a single over-long line is kept whole, never bisected) and `_memory_digest` uses it
  instead of `str(text)[:1600]`; `test_digest_ends_at_a_line_boundary` fails on the pre-change
  tree and passes now. The dropped tail is still unmarked — R2 owns that.
- 2026-12-08 — R2 done: `_trim_digest` counts the lines that did not fit and appends
  `[digest truncated: N more fact line(s) did not fit]` after a blank line, so the marker is
  never read as a fact. `test_digest_marks_what_it_dropped` fails on the R1 tree (silent
  trim) and passes now; R1's test measures the facts part of the block, which is where its
  guarantee lives.
- 2026-12-08 — R3 done: `test_digest_under_cap_unchanged` pins a short digest and one at
  exactly 1600 characters as byte-identical, and fails against a trimmer that marks a digest
  it did not have to touch. No production code changed; the pin is the deliverable.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the three prompt guarantees (`digest_ends_at_a_line_boundary`, `digest_marks_what_it_dropped`, `digest_under_cap_unchanged`), ran the command on this Mac and measured `3` against the target `3`.
- 2026-12-15 — answered PR #144 review: the Northstar Command now gates on pytest's exit status as well as the exact `3 passed` count, so a failed run can never print 3 and exit 0.
- 2026-12-19 — measure job: ran the northstar command on this Mac and measured `3` against the target `3` (all three prompt guarantees hold); no user-visible gap found in the digest trimming path.
- 2026-12-19 — answered PR #179 review: re-ran the Command as written (real output `3 passed, 8 warnings in 0.57s`; `--disable-warnings` still prints the warning count in this pytest), anchored its check to the exact final summary line so `skipped`/`deselected`/`error` runs fail, and refreshed the evidence output.
- 2026-12-19 — answered PR #179 review again: dropped the `tail -n1` assumption and grep the whole output with the same anchored summary pattern, so a plugin footer after pytest's summary cannot fail a passing run; duration format left anchored to pytest's seconds summary.
- 2026-12-19 — answered PR #179 review (duration format): confirmed pytest's `format_session_duration` prints bare `N.NNs` below 60s but appends ` (H:MM:SS)` from 60s on, so the anchored summary check now accepts that optional suffix while still rejecting `skipped`, `deselected`, `failed` and `error` runs and requiring exit 0.
- 2026-12-19 — answered PR #179 review (pytest version/duration branch): recorded that `uv run` resolves pytest 8.4.2, demonstrated `format_session_duration` at 0.36s, 65.2s and 3665s, and exercised the anchored pattern on both duration forms plus skipped/failed fixtures in the evidence file.
- 2026-12-22 — measure job: ran the northstar command on this Mac and measured `3` against the target `3`; audited `_trim_digest` and fixed the truncation marker to count only dropped fact lines (ignoring blank lines and `##` headings) and to emit no marker when only trailing blank lines overflow; `test_digest_marker_counts_only_dropped_facts` failed before and passes now.
- 2026-12-22 — answered PR #212 review: added `test_digest_marker_counts_only_dropped_facts` to the Northstar Command and raised the target to `4`; pinned the blank-separator-before-marker path (scenario 3), corrected `_is_digest_fact`'s docstring to match the implementation, initialised `dropped_from` to `0`, and dropped a placeholder-free `f` prefix in the test assertion.
- 2026-12-22 — answered PR #212 review again: restored the past-the-end `dropped_from` sentinel, pinned a single over-cap line (scenario 4) as kept whole with no false marker, and replaced the tautological length assert in scenario 3 with a comment stating the 1599<1600 invariant.
- 2026-12-30 — northstar measured `4` at target `4`; the four
  prompt-guarantee tests still pass and no friction was found in the digest path.
