# Northstar — show-the-panel-refusal

- **Requirement:** measure job — the northstar was due a measurement (7 days since 2026-12-24).
- **Metric:** Count of the four guarantees that hold: a non-empty `panel:error` message is painted verbatim in the error banner, an absent or blank payload falls back to the generic sentence, a new ask or terminal event clears a stale message while abort and link refusals stay out of the error banner, and the shipped panel evidence image exists
- **Target:** 4

## Command

Run from the repository root:

```bash
bash scripts/northstar/show-the-panel-refusal.sh
```

## Output

Re-ran the command above on this branch on 2026-12-31:

```text
4
```

Exit status `0`.

## Audit

Audited the panel error-banner path (`App.tsx` listener and `setLiveState`,
`AnswerStream.tsx`, `PanelBanner.tsx`) and its Playwright spec. The shell
sentence is carried and painted verbatim, blank payloads fall back to the
generic sentence, and abort/link refusals keep their existing paths. One dead
control was found: the error banner's Retry button had no disabled guard when
`onAction` is absent (`?view=panel&state=error` in the browser harness, where
`onRetry` is `undefined`), so it looked live and did nothing — unlike the
sibling Restart control, which already guards an absent handler.

The fix was landed test-first: a new Playwright test
`disables Retry when the panel has no shell handler` failed before the change
(button reported `enabled`) and passed after (`disabled`, handler only wired
when present). The full `tests/panel-error-message.spec.ts` spec then printed
`4 passed`. No target or gate was weakened.

## Verdict

PASS — measured `4` against target `4` on 2026-12-31.
