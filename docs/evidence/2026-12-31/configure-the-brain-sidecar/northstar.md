# Northstar — configure-the-brain-sidecar

- **Requirement:** measure job — the northstar had never been measured, and its `Command` script was missing from the tree.
- **Metric:** Count of the four shipped guarantees that hold: the Settings Brain rows render saved command/arguments and save or refuse honestly, invalid commands are refused with the saved profile unchanged, a changed valid config requests one brain recycle while an unchanged one requests none, and the shipping Settings evidence image exists
- **Target:** 4

## Command

Run from the repository root:

```bash
bash scripts/northstar/configure-the-brain-sidecar.sh
```

The script measures the four guarantees directly: the Playwright spec
`shell/ui/tests/sidecar-settings.spec.ts` (the Brain save/refuse row), the Rust tests
`settings::tests::sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile`
and `settings::tests::sidecar_config_save_recycles_brain_only_on_change`, and the
committed image `docs/evidence/2026-12-24/configure-the-brain-sidecar/ui-brain-settings.png`.
It prints the count on stdout and exits 0 only at 4. Diagnostics stay on stderr.

## Output

Re-run on 2026-12-31 on this tree:

```text
4
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. In Settings → Models, a valid Save brain call cleared the note and showed no
confirmation at all: the fields kept the values the user had just typed and the button
returned from “Saving…” to “Save brain”, so a successful save looked identical to a click
that did nothing.

Closed test-first: `shell/ui/tests/sidecar-settings.spec.ts` now asserts the Brain group's
status sentence after a valid save. Before the change it failed:

```text
Error: expect(locator).toHaveText(expected) failed

Locator: getByRole('group', { name: 'Brain' }).getByRole('status')
Expected: "Saved the brain sidecar command and arguments."
Timeout: 5000ms
Error: element(s) not found

  1 failed
    [chromium] › tests/sidecar-settings.spec.ts:12:1 › the Brain section saves or refuses the sidecar command
```

`BrainSidecarRows` now sets the muted status note after a successful save, clears it when
either field is edited, and exposes the muted note as `role="status"`. After the change:

```text
Running 2 tests using 2 workers

  ✓  1 [chromium] › tests/sidecar-settings.spec.ts:151:1 › the Brain section warns when a saved argument contains whitespace (299ms)
  ✓  2 [chromium] › tests/sidecar-settings.spec.ts:12:1 › the Brain section saves or refuses the sidecar command (460ms)

  2 passed (4.3s)
```

## Verdict

PASS — measured `4` against target `4` on 2026-12-31.

## Gate

```text
175 passed, 10 warnings in 35.67s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```
