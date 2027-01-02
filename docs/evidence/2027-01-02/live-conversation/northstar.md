# Northstar — live-conversation

- **Requirement:** measure job — the PRD named a northstar command but had no measurement script, and `Last measured` was still `not yet measured`.
- **Metric:** Count of the feature's six shipped guarantees that hold: configuration requires LiveKit and Resemble WebSocket credentials and refuses offline mode, the Tauri client joins a LiveKit room and exchanges audio, local STT serves final transcripts without cloud STT, the agent calls the existing brain tools/memory/citations across turns, barge-in silences playback and aborts the turn, and the UI shows an explicit live session with a captured screenshot.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/live-conversation.sh
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2027-01-02.

The script replaces the command the PRD named but the branch never carried. Before it,
`scripts/northstar/live-conversation.sh` did not exist; each of the six legs now runs the
feature's own pinned gate:

1. `tests/unit/test_live_voice_config.py` (6 passed) and the shell's
   `config_requires_credentials_and_a_websocket_url` /
   `config_refuses_offline_before_reading_any_secret` tests.
2. `tests/unit/test_live_client.py` (2 passed), the shell's
   `session_starts_the_client_and_reports_live_until_stopped` and
   `panel_hide_and_collapse_never_stop_the_live_session` tests, and the Playwright spec.
3. `tests/unit/test_live_stt_bridge.py` (1 passed).
4. `tests/unit/test_live_brain_bridge.py` (1 passed).
5. `tests/unit/test_live_barge_in.py` (1 passed).
6. The Playwright live-conversation spec and the non-empty PRD-linked screenshot
   `docs/evidence/2026-12-31/live-conversation/ui-live-conversation.png`.

The PRD also carried a ticked R4 box with its evidence file present but no `Evidence:`
line; that link is now recorded in the requirement block.

The repository gate on the same tree:

```text
186 passed, 10 warnings in 28.67s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 452 passed
GATE: PASS
```
