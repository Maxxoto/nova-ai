---
feature: daily-brief
branch: feat/daily-brief
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: shell
visual: true
order: 165
depends: []
---

# Say the day's brief on the first tray click

- **Owner:** Maxxoto
- **Status:** Retired — the tray line and card were removed on 2026-12-11 (see `### History`)
- **Refs:** `docs/ruoxi_prd.md:99` (F-12, "Daily brief on tray click — Ambient
  value, zero prompting") · `docs/ruoxi_prd.md:153-158` (J6: "a one-line summary
  when I click the tray … so that I re-orient instantly") · `docs/DESIGN.md:275`
  (tray-menu line 1 is "daily brief (F-12 — opens brief card)") ·
  `docs/DESIGN.md:248-255` (`daily-brief` tokens) · `docs/DESIGN.md:410`
  (floating hierarchy) · `docs/DESIGN.md:513` ("one Nunito greeting line +
  one-line brief + ≤3 memory highlights") ·
  `docs/rfc/RFC-0006-memory-system.md:143-145` · `docs/rfc/RFC-0007-agent-brain.md:135-140` ·
  `shell/src-tauri/src/tray.rs:359-430` (the menu as built) ·
  `shell/src-tauri/src/memory.rs:354,390,1124` (the digest) ·
  `src/app/interfaces/sidecar/server.py:424,689` (the digest read) ·
  `shell/src-tauri/src/reflect.rs:1-11` (the nightly day notes)

## 1. Problem

The product says the first thing a returning user sees is a one-line summary of
yesterday. The app says "Show Result Panel". Both are the front door, and only
one of them exists.

F-12 is in the product PRD as a SHOULD feature
(`docs/ruoxi_prd.md:99`), and J6 gives the user's reason in their own words —
"As a returning user, I want a one-line summary when I click the tray, so that I
re-orient instantly" (`:153-158`). DESIGN.md goes further and fixes the brief's
place: it is the **first** line of the tray menu (`:275`), it owns a z-order slot
between the ptt-pill and the panel (`:410`), it has its own token block
(`:248-255`), and it holds one of the only two licensed kaomoji in the product
(`:533`). Two RFCs give its behaviour: `RFC-0006:143-145` and
`RFC-0007:135-140` (one line + three bullets max, cached for the day,
cloud-gated, failure = silent skip).

None of it is in the code:

```console
$ git grep -ni "brief" -- shell/src-tauri/src shell/ui/src | wc -l
       0
```

The menu is built from twelve lines at `tray.rs:359-430` and the brief is not
one of them; the first item is `show_panel`, "Show Result Panel"
(`tray.rs:359-360`, assembled at `:410-430`).

What the app does hold is the material the brief needs. The memory digest is
rewritten after every memory write (`memory.rs:354-390`) and shipped to the
brain on the ask path (`server.py:424` `_memory_digest`, called at `:689`), and
the nightly reflection distils yesterday's diary into day notes
(`reflect.rs:1-11`). All of that text goes one way — into a model prompt — and
never onto a surface a person looks at:

```console
$ git grep -n "MEMORY.md" -- shell/ui/src
(no output)

$ git grep -n "digest" -- shell/src-tauri/src/tray.rs shell/src-tauri/src/panel.rs
(no output)
```

**The cost.** A returning user's first click lands on a list of controls, so the
only way to learn what the product already knows about yesterday is to know what
to ask, and to ask it by voice. Every answer the app gives begins with a question
the user already had — and the memory system's whole distinction is the material
it holds *without* being asked. The tray is where that material should be handed
over, and today the tray says nothing.

**A thin day is the normal case, not the edge.** On this machine the digest file
is six lines and holds one entry, beside 17 memory files:

```console
$ wc -l "$HOME/Library/Application Support/com.ruoxi.shell/memory/digest/MEMORY.md"
       6
$ grep -c "^- " "…/memory/digest/MEMORY.md"
1
```

A brief that only works on a full day would never run for a new user, so the card
has to be honest and readable on one entry as well (R1).

## 2. Solution

A `brief` module in the shell owns one day's card. It reads the memory digest
the shell already writes, decides from the local day whether today's card is
cached, asks the brain for the one line only when it must, caches the result for
the day and renders it in its own non-activating window — opened by a new first
tray item. It follows `reflect.rs`'s discipline rather than inventing one: a
per-day marker, a silent skip while offline, and the day not spent when the pass
could not run. The model call is the sidecar's text model (`RFC-0007:97`), so the
key and the egress decision stay where every other call keeps them.

| Rejected | Reason |
| --- | --- |
| Render the brief inside the result panel | The panel is per-capture and answers one ask; the brief is per-day and arrives once. DESIGN.md gives it its own slot below the panel (`DESIGN.md:410`), and the panel collapses to 44 px on the desktop, where a card cannot be read. |
| Build the brief from captures instead of memory | The Timeline already is the capture list. The brief's value is the consolidated day note (`RFC-0006:143`), and only memory holds it. |
| Ask the model on every tray click | `RFC-0006:143-145` caches it for the day. A click is a gesture, not a billing event; R2 is the cache. |
| Compose the line locally with no model, so it works offline | A template of counts is a status line, not a brief, and `RFC-0007:140` gates the brief on the model. Offline the honest answer is no card and a tray item that says why (R3), not a weaker thing wearing the same name. |
| A brief history window | Out of scope (§5). The page is today's card; yesterday is in memory, where it can be read and deleted. |

## Northstar

- **Metric:** Count of the retired brief's three surfaces confirmed absent from the shipping app: the Rust brief module and its tray line and card window, the React brief card and capture view, and the sidecar `session.brief` method
- **Command:** `bash scripts/verify-northstar-daily-brief.sh` → one number on stdout, exit 0 only at the target (the script anchors to the repo root and fails closed on missing tracked paths or git errors; the tray/panel and React legs match daily-brief names and a UI `brief/` directory so the separate research-assistant brief does not trip them)
- **Target:** 3 (the retirement stays complete — none of the three removed brief surfaces is back)
- **Last measured:** 3 — 2027-01-02

## 3. Requirements

- [x] R1 — When a brief is built, it shall hold exactly one greeting line, one
      brief line and at most three highlights; a day whose digest holds nothing
      shall still produce a card, and a fourth highlight shall be dropped.
  - Serves: J6's "re-orient instantly" — a card read in one glance has a fixed
    shape, and a new user's first day is the thin case.
  - Gate: `cd shell/src-tauri && cargo test --lib card_keeps_the_designed_shape` → `1 passed`

- [x] R2 — When the brief is opened a second time on the same local day, the
      card shall come from that day's cache with no `session.brief` request; on
      the first open of a new local day it shall be generated again.
  - Serves: `RFC-0006:143-145`'s "cached; generated at most once per day", so a
    gesture never costs a second model call.
  - Gate: `cd shell/src-tauri && cargo test --lib cache_is_per_local_day` → `1 passed`
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R2.md`

- [x] R3 — While offline mode is on, or the brain is not online, opening the
      brief shall neither request a card nor cache the day: the tray item shall
      read its reason, and the first open once online shall still generate.
  - Serves: `RFC-0007:140`'s "failure = silent skip (tray stays useful)" and
    RFC-0009's offline promise — a day is not spent by an attempt that could not
    have run.
  - Gate: `cd shell/src-tauri && cargo test --lib offline_open_does_not_spend_the_day` → `1 passed`
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R3.md`

- [x] R4 — When the shell sends `session.brief`, the sidecar shall answer
      `{greeting, line, highlights}` built from the digest and the hits it was
      given, and shall answer `{"skipped": "offline"}` without calling the model
      when offline is set.
  - Serves: `RFC-0007:135-140`'s one line and three bullets, generated by the
    text model and gated on the cloud.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k brief` → `2 passed`
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R4.md`

- [x] R5 — When a highlight carries an id that neither the digest nor the search
      returned, it shall be dropped before the card is built.
  - Serves: the false-grounding guard (`RFC-0006:130-135`) — a brief that shows
    memory the store does not hold is the same lie an answer's citation is
    stripped for.
  - Gate: `cd shell/src-tauri && cargo test --lib unknown_memory_ids_are_dropped` → `1 passed`
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R5.md`

- [x] R6 — The tray menu shall carry the brief as its first item, above "Show
      Result Panel", and a click shall open the card in a window whose size,
      radius and level match `DESIGN.md:248-255` and `:410`.
  - Serves: the design's front door (`DESIGN.md:275`) and its z-order
    (`ptt-pill < daily-brief < panel`), so the card cannot land above the panel
    it belongs under.
  - Gate: `cd shell/src-tauri && cargo test --lib tray_item_and_window_match_the_design` → `1 passed`
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R6.md`

- [x] R7 — The PRD shall show the brief card as the shipping UI draws it, with a
      greeting, one line and three highlights.
  - Serves: a review of a visual change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/daily-brief/ui-brief.png` → exit 0
  - Evidence: `docs/evidence/2026-12-11/daily-brief/R7.md`

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R3, R5 and
R6 touch the Rust shell and name their own `cargo test --lib` command above; R4
touches the Python brain and names `uv run pytest`. R6 also changes the tray menu
and adds a window, so its PR runs the shell build (`make shell-test`) before it
takes the gate.

## 4. Visual

![The brief card: a greeting, one line about yesterday and three memory highlights](docs/evidence/2026-12-10/daily-brief/ui-brief.png)

The card as the shipping UI draws it after R1–R6 land: the Nunito greeting, the
one-line brief, and three highlights with their memory ids. Captured from the
dev harness (`?view=brief`) by a new `brief` group in
`shell/ui/scripts/capture-design-screens.mjs`, the same way
`notice-a-meeting`'s card was captured.

One token conflict is fixed with the card: `DESIGN.md:130`'s comment calls the
`rounded.lg` step "panel shell, modals, daily-brief card" while the component's
own token block says `{rounded.xl}` (`:250`). R6 follows the component token and
corrects the comment in the same change.

## 5. Out of scope

- Reading the text inside captures (OCR or a text index). The Timeline filters on
  metadata today, and a text index is its own feature with its own privacy
  decision.
- Delivering the brief as a macOS notification, or anything that arrives without
  a click. `RFC-0007:137` triggers on the tray click; a notification is a
  different consent.
- A history of past briefs, or paging back through days. Today's card is cached
  for the day; yesterday lives in memory, where it can be searched and deleted.
- Writing the brief into another app. `write-the-answer-in-place` owns the write
  path.
- Any change to the reflection pass or the digest's content. The brief reads
  what memory already writes.
- A locale or a second greeting per language. One greeting, one voice, one
  kaomoji at most.

## 6. History

- 2026-12-10 — PRD written. The loop found no open requirement, checked the
  product PRD (F-12, J6), DESIGN.md and RFC-0006/0007, and found the feature
  specified in four documents and absent from the code and the backlog.
- 2026-12-10 — R1 implemented: `brief::BriefCard::from_answer` enforces the
  one-greeting/one-line/three-highlight shape and still builds a card on an
  empty day. Evidence: `docs/evidence/2026-12-10/daily-brief/R1.md`.
- 2026-12-10 — R1 hardened after review: every field crosses the boundary
  through `one_line`, an unreadable highlight is dropped before the cap, the
  `DEFAULT_GREETING`/`QUIET_DAY` fallbacks are pinned by the test, and the
  quiet line reports on yesterday. Evidence: same file, review follow-up.
- 2026-12-10 — status set to `In progress`: R1 merged in [#86](https://github.com/Maxxoto/nova-ai/pull/86), the rest open.
- 2026-12-11 — R2 implemented: `brief::BriefCache` keys one card per local day
  under `<memory root>/brief/`, `card_for_day` reads that day's card instead of
  sending a second `session.brief`, and a failed generate caches nothing so the
  day is not spent. The cache is not wired to a tray click yet — R6 adds the
  item and R4 the sidecar method. Evidence:
  `docs/evidence/2026-12-11/daily-brief/R2.md`.
- 2026-12-11 — R3 implemented: `brief::open_brief` serves a cached card at any
  network state and refuses to generate while offline mode is on or the brain
  is not online, writing nothing; `BriefSkip`/`BriefOpen::tray_label` give the
  tray item its reason. Evidence: `docs/evidence/2026-12-11/daily-brief/R3.md`.
- 2026-12-11 — R4 implemented: the sidecar answers `session.brief` with the
  card (`_brief`, `_parse_brief_json`) from the digest and the hits it was
  given, and answers `{"skipped": "offline"}` while offline mode is on without
  reaching the model; an unconfigured or failing provider is the same silent
  skip shape, and an unreadable reply is the empty card R1 fills. Evidence:
  `docs/evidence/2026-12-11/daily-brief/R4.md`.
- 2026-12-11 — R5 implemented: `brief::BriefMaterial` is the digest and the
  hits the brief was built from, and `BriefCard::from_material` drops a
  highlight whose id that material never returned before the card is built —
  the false-grounding guard, applied before the cap so an invented row cannot
  cost the card one it could have shown. Evidence:
  `docs/evidence/2026-12-11/daily-brief/R5.md`.
- 2026-12-11 — R6 implemented: the tray's first line is the brief
  (`tray::menu_head` builds it first, above "Show Result Panel"), its click
  opens the card in the `brief` window at the component's own tokens — the
  panel's width, `{rounded.xl}` and one level under the panel — and the card is
  the shipping `DailyBrief` view. A day that is cached is drawn at once, one
  that still has to be generated opens the window on the click and hands the
  card over, and an open that could not run leaves its reason on the tray line.
  `DESIGN.md`'s `rounded.lg` comment was corrected to the component token it
  contradicted. Evidence: `docs/evidence/2026-12-11/daily-brief/R6.md`.
- 2026-12-11 — R7 implemented: the `brief` capture group in
  `shell/ui/scripts/capture-design-screens.mjs` shoots the card at
  `BRIEF_WINDOW`'s 400×248 from `?view=brief`, in the dawn and the night theme
  on one sheet, and writes the image `## Visual` embeds. Evidence:
  `docs/evidence/2026-12-11/daily-brief/R7.md`.
- 2026-12-11 — R2–R7 are on one branch and every gate is green (`GATE: PASS`,
  121 pytest and 311 rust tests, each requirement's own test named in its
  evidence file); the branch was synced onto `stage` and is ready for review. No
  requirement changed here — the status line still read "R5–R7 open" while they
  were implemented, and a reviewer reading it first would have looked for work
  that is already done.
- 2026-12-11 — Retired on report: the day's brief was judged not useful, so its
  only surface was removed — the tray's first line, the card window and the
  `session.brief` method behind them. `brief.rs`, `DailyBrief.tsx`, the `brief`
  capture group and the sidecar method are gone; the PRD and its evidence stay
  as the record of what was built. R1–R7 are not withdrawn: they describe a
  feature the app no longer ships.
- 2026-12-15 — northstar job: the feature is retired, so the metric counts its three removed surfaces staying absent; ran the command on this Mac and measured `3` against the target `3`.
- 2026-12-15 — review follow-up: the northstar guard now verifies each required path is tracked and treats a `git grep` error as a failure instead of an absent surface; the React and sidecar patterns also cover `BriefCard`, `daily_brief` and `session.daily_brief` without matching research's "brief".
- 2026-12-15 — review follow-up: the React filename glob now checks `git ls-files`'s exit status so a git error fails closed, and the Rust content patterns match case-insensitively; re-ran the northstar command at the new head (`3`, exit `0`).
- 2026-12-20 — measure job: re-ran the northstar command on this Mac and measured `3` against the target `3`; the retirement remains complete. At target, the user-visible path audit found no brief control or surface left to fix (the only remaining "brief" references are the separate research-assistant result brief). Evidence: `docs/evidence/2026-12-20/daily-brief/northstar.md`.
- 2026-12-20 — review follow-up: the northstar guard now also matches the spaced "Daily Brief" label (`daily[ _-]brief`) on all three surfaces, and the evidence Gate block records the full gate result (`132 passed`, `rust: 356 passed`). Re-ran the command at the new head (`3`, exit `0`).
- 2026-12-23 — measure job: re-ran the northstar command on this Mac and measured `3` against the target `3`; the retirement remains complete. At target, the user-visible path audit found no dead brief control or surface to fix (remaining `brief` matches belong to the separate research-assistant result brief). Evidence: `docs/evidence/2026-12-23/daily-brief/northstar.md`.
- 2026-12-23 — review follow-up: extracted the inline guard into `scripts/verify-northstar-daily-brief.sh`, scoped the tray/panel leg to daily-brief names, and wired the guard into the repository gate via `tests/unit/test_northstar_daily_brief.py`; re-ran the command at the new head (`3`, exit `0`).
- 2026-12-23 — review follow-up 2: the tray/panel leg also catches a bare quoted `"Brief"` menu label (closing the scoped-pattern residual hole), and the guard tests now exercise the panel leg, the bare label, and the React and sidecar catch directions; re-ran the command (`3`, exit `0`).
- 2026-12-30 — measure job: re-ran the northstar command on this Mac and measured `3` against the target `3`; the retirement remains complete. At target, the user-visible path audit found no dead brief control or surface to fix (remaining `brief` matches belong to the separate research-assistant result brief). Evidence: `docs/evidence/2026-12-30/daily-brief/northstar.md`.
- 2027-01-02 — review follow-up: narrowed the tray/panel and React legs to daily-brief names so a quoted research-assistant brief label or component cannot trip them, the React filename check now catches any tracked file under a `brief/` directory, the sidecar tests leg excludes this guard's own test file, and the tests cover both directions; a `git ls-files` failure on the React leg now fails closed instead of being swallowed, and the `brief/` directory match is case-insensitive; re-ran the command (`3`, exit `0`). Evidence: `docs/evidence/2027-01-02/daily-brief/northstar.md`.
