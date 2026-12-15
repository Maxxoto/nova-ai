---
feature: research-assistant
branch: feat/research-assistant
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: sidecar
visual: true
order: 140
depends: []
---

# Research assistant

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** `src/app/interfaces/sidecar/server.py:230` (`_MAX_TOOL_STEPS = 3` — the
  desktop ask gets three tool calls, full stop) · `:394-397` (`WebSearchTool` and
  `WebFetchTool` are registered only when not offline) · `:776-785`
  (`run_tool_loop(..., max_iterations=self._MAX_TOOL_STEPS)`) ·
  `src/app/infrastructure/tools/web.py:46-52`, `:79` (the search key is read from
  `BRAVE_API_KEY` in the process environment and the tool answers "Error: Brave
  Search API key not configured") · `src/app/application/services/tool_loop.py:47`
  (default `max_iterations = 10`) · RFC-0007:51 (the three-step ceiling) ·
  `shell/src-tauri/src/llm.rs` (the pattern for a Keychain-held credential)

## 1. Problem

The desktop app cannot research. Two separate ceilings, and both are hard:

**Three steps.** The sidecar's ask path runs the tool loop with
`max_iterations=self._MAX_TOOL_STEPS` and that constant is `3`
(`server.py:230`, `:776-785`; RFC-0007:51 makes it a budget, not a default). Three
calls is one search plus two fetches — enough to answer "what is X", not enough to
answer "compare X and Y and tell me what changed this year", which needs a plan
and several sources.

**No key.** Web search is registered only when the answer is not offline, and it
authenticates from the process environment:

```
$ grep -rn "BRAVE_API_KEY" --include=*.rs --include=*.py shell/src-tauri/src src | head
src/app/main.py:106:        brave_api_key = os.getenv("BRAVE_API_KEY")
src/app/interfaces/cli/app.py:107:    brave_api_key = os.getenv("BRAVE_API_KEY")
src/app/infrastructure/tools/web.py:79:            return "Error: Brave Search API key not configured…"
```

Nothing in the shell reads it, no Settings row sets it, and no Keychain entry
holds it — the app has a Keychain path for the model key (`llm.rs`) and none for
search. Launched from the menu bar, `web_search` can only answer that it is not
configured.

Cost: the user with a real question leaves to a browser and a search engine, and
the answer that comes back has no provenance — the one thing this product
otherwise refuses to ship.

## 2. Solution

A research job, distinct from an ask: the user states a question, the sidecar
plans sub-questions, searches, fetches the pages that matter, and returns one
cited brief — Summary, Findings (each with its source), Sources — with progress
streamed into the panel and Esc aborting it. The job has its own step budget,
declared and shown, and it is the only path that may exceed the ask's three steps.
The search key becomes a Settings value held in the Keychain, the way the model
key already is.

The brief is saved where answers already go — memory, with the sources as
provenance — and, when a vault is configured, written as a markdown file
(`meeting-secretary` owns the vault path; this PRD reads it).

| Rejected | Reason |
| --- | --- |
| Raise `_MAX_TOOL_STEPS` for every ask | Three steps is a latency budget for a panel answer that appears beside your work. A research job is a different product surface: it runs for a minute and shows progress. Two budgets, not one raised ceiling. |
| Let the model decide when to stop | Unbounded cost per keystroke, and an aborted job would have spent the budget. A declared cap with a visible step counter is reviewable; "the model stopped" is not. |
| Do the research in the shell (Rust) | The tools, the loop and the citation guard are all in the sidecar; a second implementation in Rust would duplicate the guard and drift from it. |
| Ship a search provider abstraction on day one | One provider is enough to prove the job; `WebSearchTool` is already a `Tool` subclass, so a second provider is a new class, not a refactor. |
| Scrape with the fetch tool only | `web_fetch` needs a URL to fetch; without search there is nothing to fetch. |

## Northstar

- **Metric:** Count of the feature's eight shipped guarantees that hold: the search key round-trips through its own Keychain entry and reaches the sidecar as BRAVE_API_KEY, a research job reports its own 12-step budget while an ask keeps 3, the plan is written before the first search and the sub-questions reach the brief in order, the fetcher refuses non-http(s) and private hosts and caps bytes per source, every surviving finding cites a fetched URL and an unsourced brief says so, the panel shows each step and Esc keeps the findings, a finished brief lands in memory with its sources and in the vault without overwriting a note, and the PRD carries the running-job and finished-brief image
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'research-assistant northstar: cargo test --list failed, so none of the rust legs ran\n' >&2; for t in search::tests::search_key_round_trips_through_the_keychain supervisor::tests::research_steps_reach_the_panel_and_abort_keeps_findings; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'research-assistant northstar leg failed: %s\n' "$t" >&2; fi; done; leg() { local want="$1"; shift; if out=$(uv run pytest -q "$@" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q "^${want} passed"; then n=$((n+1)); else printf 'research-assistant northstar leg failed: %s\n' "$*" >&2; fi; }; leg 1 tests/unit/test_research.py::test_research_budget_is_separate_from_the_ask_budget; leg 1 tests/unit/test_research.py::test_plans_sub_questions_before_searching; leg 2 tests/unit/test_research.py::test_fetch_refuses_non_http_and_private_hosts tests/unit/test_research.py::test_fetch_caps_the_bytes_it_reads_per_source; leg 2 tests/unit/test_research.py::test_every_finding_cites_a_fetched_url tests/unit/test_research.py::test_a_brief_with_nothing_sourced_says_so; leg 3 tests/unit/test_research.py::test_brief_is_saved_with_its_sources tests/unit/test_research.py::test_brief_is_saved_without_a_vault tests/unit/test_research.py::test_a_finished_job_files_its_brief_through_the_sidecar; if [ -s docs/evidence/2026-12-10/research-assistant/ui-research-brief.png ]; then n=$((n+1)); else printf 'research-assistant northstar leg failed: docs/evidence/2026-12-10/research-assistant/ui-research-brief.png\n' >&2; fi; echo "$n"; test "$n" -eq 8` → one number on stdout, exit 0 only when the count equals the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output, each pytest leg requires its exact node id(s) to run and report the expected `N passed`, a failed leg is named on stderr, and a `--list` failure is named once)
- **Target:** 8
- **Last measured:** 8 — 2026-12-15

## 3. Requirements

- [x] R1 — When the user saves a search key in Settings, it shall be held in the
  Keychain beside the model key and passed to the sidecar for the process
  lifetime, and `web_search` shall work without any environment variable being
  set when the app is launched from the menu bar.
  - Serves: "web_search can only answer that it is not configured".
  - Gate: `cd shell/src-tauri && cargo test --lib search_key_round_trips_through_the_keychain` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R1.md
- [x] R2 — When a research job runs, it shall use its own declared step budget
  (default 12) and report every step, while a normal ask keeps `_MAX_TOOL_STEPS = 3`.
  - Serves: three calls is not a research budget.
  - Gate: `uv run pytest -q tests/unit/test_research.py -k research_budget_is_separate_from_the_ask_budget` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R2.md
- [x] R3 — When a research job starts, it shall write the sub-questions it intends
  to answer before its first search, and the brief shall answer them in order.
  - Serves: three steps means no plan, and no plan means one narrow source.
  - Gate: `uv run pytest -q tests/unit/test_research.py -k plans_sub_questions_before_searching` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R3.md
- [x] R4 — When a page is fetched, the fetcher shall refuse any scheme other than
  `http(s)`, refuse a private address, and cap the bytes it reads per source.
  - Serves: a research job that follows whatever it is told to.
  - Gate: `uv run pytest -q tests/unit/test_research.py -k fetch_refuses_non_http_and_private_hosts` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R4.md
- [x] R5 — When the brief is emitted, every finding shall cite a URL that the job
  actually fetched, and a fact with no fetched source shall be dropped rather than
  emitted uncited.
  - Serves: the answer with no provenance.
  - Gate: `uv run pytest -q tests/unit/test_research.py -k every_finding_cites_a_fetched_url` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R5.md
- [x] R6 — While the job runs, the panel shall show the current step and its tool;
  Esc shall abort it, and an aborted job shall keep the findings it already had.
  - Serves: a minute of nothing happening, then a wall of text.
  - Gate: `cd shell/src-tauri && cargo test --lib research_steps_reach_the_panel_and_abort_keeps_findings` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R6.md
- [x] R7 — When a brief is saved, it shall land in memory with its sources as
  provenance, and — when a vault is configured — as one markdown file, never
  overwriting an existing note.
  - Serves: research that has to be re-done because it was never written down.
  - Gate: `uv run pytest -q tests/unit/test_research.py -k brief_is_saved_with_its_sources` → `1 passed`
  - evidence: docs/evidence/2026-12-10/research-assistant/R7.md
- [x] R8 — The PRD shall show a running research job and the finished brief.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/research-assistant/ui-research-brief.png` → exit 0
  - evidence: docs/evidence/2026-12-10/research-assistant/R8.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R6
touch Rust and name their own `cargo test --lib` command above.

## 4. Visual

![A research job's progress in the panel and the cited brief it produced](docs/evidence/2026-12-10/research-assistant/ui-research-brief.png)

The panel mid-job ("Step 5 of 12 — web_fetch", under the plan it wrote before its
first search) and the finished brief with its Sources list, each in the dawn and
the night theme. Captured from the shipping components with
`node shell/ui/scripts/capture-design-screens.mjs --only research`; the commands
and their output are in `docs/evidence/2026-12-10/research-assistant/R8.md`.

## 5. Out of scope

- Screen-aware research: this job reads the web, not the screen. What the user is
  looking at arrives with `live-companion`, and joining the two is a later PRD.
- Paywalled, authenticated or bot-protected sources; the job refuses and says so.
- A search-provider abstraction, a result cache, or provider choice in Settings.
- Continuous background monitoring of a topic (no alerts, no digests).
- Multi-user sharing or sync of briefs.

## 6. History

- 2026-12-10 — PRD written. The first PRD in this line whose work is in the brain
  rather than the shell.
- 2026-12-10 — R1 landed: the Brave Search key is a second Keychain entry
  (`search-api-key`) written from Settings → Models, injected into the brain as
  `BRAVE_API_KEY` at spawn by `llm::env_for_sidecar`. Nothing was exported, and
  the sidecar needed no change — it already read that variable.
- 2026-12-10 — R2 landed: the job has its own budget (12) in
  `src/app/interfaces/sidecar/research.py`, `research.start` runs it, every step reaches the
  panel as `agent.tool_step` with that budget, and the ask still stops at 3.
- 2026-12-10 — R3 landed: the job asks for its sub-questions in one tools-disabled call
  (`research.plan`) before the loop starts, briefs the loop with them numbered in order, and
  falls back to the question when the reply is not a plan.
- 2026-12-10 — R4 landed: `web_fetch` is a boundary instead of a pass-through. Every hop —
  the request and each redirect — must be `http(s)` and resolve only to public addresses, and
  the body is read up to `WEB_FETCH_MAX_BYTES` (2 MB). A loopback page that the old fetcher
  read is now refused; the test names the private hop and asserts it is never requested.
- 2026-12-10 — R5 landed: a research brief now has provenance or it is not printed. The job
  records the pages it actually read (the `web_fetch` header the fetcher itself writes, after
  every redirect hop) and drops every finding that cites anything else — a search result, a
  page's prose, or the model's memory. Sources are rebuilt from the survivors, and a brief
  with no sourced finding says so instead of printing a summary of the facts just dropped.
- 2026-12-10 — R6 landed: the panel can watch a research job. The shell streams
  `research.start` — its plan, every step with the job's own budget and the tool that
  ran, the brief as it streams — and Esc stops the job without discarding what it had
  already found. A job that ends `-32000` now ends `aborted`, not `error`; the ask path
  keeps the error it always showed, because an ask has no findings to keep.
- 2026-12-10 — R7 landed: a finished brief is kept. It is written to the shell's memory
  store through `memory.save` (RFC-0008:65) with the pages it cited as `source_refs`, and
  filed in the vault the meetings already use as one note per brief under `research/`,
  created exclusively so an existing note is never replaced. The shell hands the brain the
  vault path it validated, as `RUOXI_VAULT_PATH` at spawn.
- 2026-12-10 — R8 landed: the job and its brief are in the PRD as one image. The capture
  script gained a `research` group and `App.tsx` the dev-QA state that feeds it (`?research=`),
  so the shot is `ResultPanel` rendering a plan, a step and a cited brief rather than a mock.
  The shot found a lie the feature had introduced: a running job counted `Step 5 of 12` above
  a footer reading *Three steps maximum*, the ask's budget hardcoded into `ResultPanel`. The
  footer now names the job's own `of` while one runs, and still says three steps for an ask.
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
- 2026-12-15 — northstar added: eight shipped guarantees, measured 8/8 on this Mac.
- 2026-12-15 — northstar review: the command moved to
  `scripts/northstar/research-assistant.sh` so the PRD and the dated evidence cite one script;
  the metric prose names what the tests assert, and the image leg now also requires the PRD to
  embed the screenshot.
