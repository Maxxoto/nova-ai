# Northstar — research-assistant

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since
  2026-12-15).
- **Metric:** Count of the feature's eight shipped guarantees that hold: the search key
  round-trips through its own Keychain entry and reaches the sidecar as
  `BRAVE_API_KEY`, a research job reports its own 12-step budget while an ask keeps 3,
  the plan is written before the first search and the sub-questions reach the brief in
  order, the fetcher refuses non-http(s) and private hosts and caps bytes per source,
  every surviving finding cites a fetched URL and an unsourced brief says so, the panel
  shows each step and Esc keeps the findings, a finished brief lands in memory with its
  sources and in the vault without overwriting a note, and the PRD carries the
  running-job and finished-brief image.
- **Target:** 8

## Command

Run from the repository root:

```bash
bash scripts/northstar/research-assistant.sh
```

## Output

Measured on 2026-12-20 before the refinement below:

```text
8
```

Exit status `0`.

Re-measured on the same branch after the refinement and PRD update:

```text
8
```

Exit status `0`, stderr empty.

## Usability audit and refinement

The northstar was already at target (`8`), so the feature's user-visible path was audited
as a user would. Settings → Models → **Web search** is the only place the `BRAVE_API_KEY`
Keychain entry is set or cleared (`SearchRow` in
`shell/ui/src/components/models/ModelRows.tsx`). Its two actions were wired to the real
shell commands (`search_save_key`, `search_clear_key`, `search_key_set`), but a refused
Keychain write or delete was swallowed: Save flickered back to "Save" with no key stored
and no reason, and Clear left the row saying "Ready" when the entry was still in the
Keychain. Nothing was surfaced to the person, and no test covered the row.

The row now extracts the shell's refusal sentence (or a plain fallback) and renders it as
an alert beneath the row, while leaving the field text and the honest "No key"/"Ready"
tag unchanged, and clears the old error on the next action.

Red first — with the previous `ModelRows.tsx`, the refusal test fails because no alert is
rendered:

```text
$ cd shell/ui && pnpm exec playwright test tests/search-key.spec.ts --reporter=list
  ✓ 1 [chromium] › tests/search-key.spec.ts:72:1 › the Web search key saves through search_save_key, restores and clears
  ✘ 2 [chromium] › tests/search-key.spec.ts:104:1 › a refused search key write or clear shows the shell's reason and keeps the honest state
    Error: expect(locator).toContainText(expected) failed
    Locator: getByRole('alert')
    Expected substring: "keychain write failed"
    Error: element(s) not found
  1 failed, 1 passed (9.3s)
```

After the change, the new spec and the existing Settings specs are green:

```text
$ cd shell/ui && pnpm exec playwright test tests/search-key.spec.ts tests/settings-controls.spec.ts tests/model-download-error.spec.ts --reporter=list
  10 passed (4.6s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
132 passed, 10 warnings in 22.07s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

Verdict: PASS — measured `8` against target `8` on 2026-12-20; the Web search settings
row now reports a refused Keychain save or clear with the shell's reason and keeps the
honest state, covered by `shell/ui/tests/search-key.spec.ts`.
