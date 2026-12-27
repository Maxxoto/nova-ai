# Northstar — research-assistant

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since
  2026-12-20).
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

Measured on 2026-12-23 before the refinement below:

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
as a user would. Settings → Models → **Web search** saved the `BRAVE_API_KEY` Keychain
entry and the row said "Saved keys apply on the next start." Saving or clearing the key
called `settings::update` directly, which does not emit `settings:changed` — the event
the shell's `lib.rs` listener recycles the brain on. The user therefore had to quit and
relaunch the app before a saved search key reached the running sidecar at all, even
though every other settings change already recycles it.

`search_save_key` and `search_clear_key` now go through `commit_key` / `commit_clear`
(`shell/src-tauri/src/search.rs`): a successful Keychain write/delete and settings record
is followed by `supervisor::request_brain_restart()`, so the supervisor recycles the
sidecar at its next quiet point and the key reaches it as `BRAVE_API_KEY` without an app
restart. A failed Keychain write or settings record leaves the recycle epoch untouched.
The row's help text now says the key applies immediately ("saving or clearing it now
recycles the brain"), so it no longer claims a restart is needed.

Red first — with the previous implementation and the new test in place, the test fails to
compile because the new seam does not exist:

```text
$ cd shell/src-tauri && cargo test --lib saving_or_clearing_a_search_key_recycles_the_brain
error[E0425]: cannot find function `commit_key` in this scope
   --> src/search.rs:260:12
error[E0425]: cannot find function `commit_clear` in this scope
   --> src/search.rs:270:9
error: could not compile `nova-shell` (lib test) due to 9 previous errors; 3 warnings emitted
```

and the Settings spec fails against the old "next start" copy:

```text
$ cd shell/ui && pnpm exec playwright test tests/search-key.spec.ts --reporter=list
  1) [chromium] › tests/search-key.spec.ts:72:1 › the Web search key saves through search_save_key, restores and clears
    Error: expect(locator).toBeVisible() failed
    Locator: getByText(/now recycles the brain/)
  1 failed, 1 passed
```

After the change, both are green:

```text
$ cd shell/src-tauri && cargo test --lib saving_or_clearing_a_search_key_recycles_the_brain
running 1 test
test search::tests::saving_or_clearing_a_search_key_recycles_the_brain ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 378 filtered out
```

```text
$ cd shell/src-tauri && cargo test --lib search_key_round_trips_through_the_keychain
running 1 test
test search::tests::search_key_round_trips_through_the_keychain ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 378 filtered out
```

```text
$ cd shell/ui && pnpm exec playwright test tests/search-key.spec.ts --reporter=list
  2 passed (4.7s)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
142 passed, 10 warnings in 34.50s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 377 passed
GATE: PASS
```

Verdict: PASS — measured `8` against target `8` on 2026-12-23; saving or clearing the
search key now recycles the brain so the key applies without an app restart, covered by
`search::tests::saving_or_clearing_a_search_key_recycles_the_brain` and the Settings
Playwright spec.
