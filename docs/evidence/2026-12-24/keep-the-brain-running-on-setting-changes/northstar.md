# Northstar — keep-the-brain-running-on-setting-changes

- **Date:** 2026-12-24
- **Metric:** Count of sidecar recycles triggered by flipping a per-use preference (Answer length Short → Normal → Short with the panel open), measured as `brain settings changed — recycling sidecar` / new `brain sidecar spawned` lines in the app log
- **Target:** 0
- **Measured:** 0

## Command

```bash
bash scripts/northstar/keep-the-brain-running-on-setting-changes.sh
```

## Output

```text
0
```

Exit code: 0.

The PRD named `scripts/northstar/keep-the-brain-running-on-setting-changes.sh`
before it was checked in, so this run added the command. Before the file
existed the command could not run:

```text
$ git show origin/stage:scripts/northstar/keep-the-brain-running-on-setting-changes.sh
fatal: path 'scripts/northstar/keep-the-brain-running-on-setting-changes.sh' does not exist in 'origin/stage'
```

The command drives the shipping save path and the serialized
`settings:changed` listener path (`update_path` → `handle_settings_changed`)
for Answer length Short → Normal → Short in the deterministic cargo fixture
`settings::tests::northstar_answer_length_toggle_does_not_recycle`
(`shell/src-tauri/src/settings.rs`), counts the brain-epoch bumps that cause
the recycle log line, and prints that count. It printed `0`, exit 0.

## User-visible path audit

Settings → Voice and answers draws the **Answer length** segmented control
from the saved `answer_length` and sends the chosen value through
`set_settings`; the shell's listener then compares the emitted profile against
the baseline without recycling for a per-use preference. The existing
Playwright test passes:

```text
$ cd shell/ui && pnpm exec playwright test tests/settings-controls.spec.ts -g "the saved Answer length control"
Running 1 test using 1 worker

  ✓  1 [chromium] › tests/settings-controls.spec.ts:716:1 › the saved Answer length control is drawn in Settings and persists through set_settings (428ms)

  1 passed (4.3s)
```

No dead control or friction was found in the Answer length path.

## Verdict

PASS — measured `0` recycles against target `0` on 2026-12-24.
