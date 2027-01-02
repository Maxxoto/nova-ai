# Northstar — abort-cancels-the-turn

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-22).
- **Metric:** abort guarantees holding, out of 3 (no tool step after Esc, settle before the held LLM returns, no aborted turn in history)
- **Target:** 3

## Command

The command is defined once in the PRD (`docs/prd/abort-cancels-the-turn.md` § Northstar) and is not copied here, so the command text cannot drift. The target (`3`) and the recorded output still live in this file, so the link keeps one source for the command rather than eliminating all duplication. The measurement was taken at `ba96c18d`; run it from the repository root.

## Output

```text
3
```

Exit status `0` (raw pytest tail: `3 passed, 8 warnings in 1.76s`).

## Verdict

PASS — measured `3` against target `3` on 2026-12-30.

## Refinement check (user-visible path) at `ba96c18d`

At target, the run audited the Esc path end to end across `shell/src-tauri/src/panel.rs`,
`shell/src-tauri/src/supervisor.rs` and `shell/ui/src/App.tsx`; all line numbers below
are at `ba96c18d`: the panel's `esc_action` (`panel.rs:968`) maps an in-flight ask or
research job to `AbortTurn` (`panel.rs:1014`, pinned by
`esc_aborts_an_in_flight_ask_turn_not_just_read_aloud` at `panel.rs:1181`),
`abort_active_turn` (`supervisor.rs:243`) writes `session.abort` to the sidecar, the sidecar
cancels the in-flight turn and answers `ABORTED`, `panel:ask_cancelled` is emitted at
`supervisor.rs:256`, and the `panel:ask_cancelled` listener at `App.tsx:623` clears the
partial turn and returns to the ready-to-ask state. Research aborts keep their findings via
`panel:aborted` (`supervisor.rs:733`). No dead control or friction was found in the abort
path this run.

## Repository gate

The gate wrapper is harness configuration outside this checkout, not a repository file:
`~/.orca/automations/nova-ai-loop/gate.sh` (sha256
`dc886c25e0164b70952374ab7b559fd70628e440e5e1ae04f0f0cf5603ee7ec1`; this hash is a
point-in-time note, no script checks it). It runs these four in-repo commands from the
checkout root; a clean checkout can reproduce the result by running them directly:

```bash
uv run pytest -q
uv run python -c "import app.interfaces.sidecar"
python3 scripts/verify_design_md.py
cd shell/src-tauri && cargo test --lib
```

The fourth step is the Rust suite; `gate.sh` invokes it through its `rust-gate.sh` helper,
which runs `cd shell/src-tauri && cargo test --lib` and parses the summary into
`rust: <n> passed`.

Run against code tree `ba96c18d` on 2026-12-30 (later commits are evidence edits only).
The timing is 46.18s here vs 124.81s in the earlier measurement — likely warm caches or a
different machine, not a meaningful comparison:

```text
174 passed, 10 warnings in 46.18s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
