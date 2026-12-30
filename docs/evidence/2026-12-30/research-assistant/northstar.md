# Northstar — research-assistant

- **Requirement:** `measure` job — the northstar was due a measurement (7 days since
  2026-12-23).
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

Measured on 2026-12-30 before the refinement below:

```text
8
```

Exit status `0`, stderr empty.

Re-measured on the same branch after the refinement and PRD update:

```text
8
```

Exit status `0`, stderr empty.

## Usability audit and refinement

The northstar was already at target (`8`), so the feature's user-visible path was audited
as a user would. Settings → Models → **Web search** stored the Brave key, showed
`Ready`, and opened the replace field empty with placeholder `••••••••`. The `Save`
button was enabled even while the field was empty or whitespace-only, and clicking it
sent `key: ""` to `search_save_key`, which treats an empty value as a delete. Opening
the row and pressing Save therefore silently deleted the stored Keychain key and
flipped the row to `No key`.

`saveSearchKey` now ignores a blank value, and the `Save` button is disabled until the
field holds a non-whitespace replacement key. Clearing remains the explicit `Clear key`
button.

Red first — with the new Playwright assertion and the previous component:

```text
$ pnpm --dir shell/ui exec playwright test tests/search-key.spec.ts
  1) [chromium] › tests/search-key.spec.ts:105:1 › Save stays disabled until a replacement key is typed, so a blank Save cannot delete the stored key
    Error: expect(locator).toBeDisabled() failed
    Locator:  getByRole('button', { name: 'Save', exact: true }).last()
    Expected: disabled
    Received: enabled
  1 failed, 2 passed
```

After the change:

```text
$ pnpm --dir shell/ui exec playwright test tests/search-key.spec.ts
Running 3 tests using 3 workers
  ✓  1 [chromium] › tests/search-key.spec.ts:105:1 › Save stays disabled until a replacement key is typed, so a blank Save cannot delete the stored key
  ✓  2 [chromium] › tests/search-key.spec.ts:72:1 › the Web search key saves through search_save_key, restores and clears
  ✓  3 [chromium] › tests/search-key.spec.ts:125:1 › a refused search key write or clear shows the shell's reason and keeps the honest state
  3 passed (4.1s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
176 passed, 10 warnings in 38.78s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```

Verdict: PASS — measured `8` against target `8` on 2026-12-30; a blank Save can no
longer delete the stored search key, covered by `shell/ui/tests/search-key.spec.ts`.
