---
feature: pin-a-capture-against-the-trim
branch: feat/pin-a-capture-against-the-trim
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: shell
order: 65
depends: [trim-the-capture-store]
---

# Pin a capture against the trim

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-09) — 5/5 requirements ticked, merged in [#34](https://github.com/Maxxoto/nova-ai/pull/34); evidence in [`docs/evidence/2026-12-09/pin-a-capture-against-the-trim/`](../evidence/2026-12-09/pin-a-capture-against-the-trim/)
- **Refs:** `shell/src-tauri/src/capture_store.rs:239` (every capture is born
  `default`), `:277-280` (`insert` trims before it returns), `:462` (`const
  PINNED`), `:498`/`:515` (the only two readers), `:169-205` (`rebuild_index`
  re-reads the sidecars) · `shell/src-tauri/src/timeline.rs:36-46` (`TimelineRow`)
  · `shell/src-tauri/src/lib.rs:66-120` (the invoke handler) · RFC-0003 §4.7
  lines 132-134 · RFC-0009 §4.5 line 99, §5 line 153

## 1. Problem

RFC-0003 §4.7 promises four user controls and this PRD's dependency built the
quota half of the same paragraph:

> - Quota: soft cap (default 5 GB, configurable) → oldest unpinned auto-first
>   LRU cleanup, tray notification when trimming.
> - User controls: delete-all, delete-day, pause captures (tray), pin/unpin.
> — RFC-0003:132-134

> - Defaults and controls per RFC-0003 §4.7 (manual-delete default, optional
>   auto-delete window, quota + LRU trim, pin, pause).
> — RFC-0009:99

Three of those four controls exist: delete-all and delete-day are store methods
a tray item and the timeline call, and pause is the tray's capture switch. The
fourth has no writer. `PINNED` is a constant read by two filters inside
`plan_trim` and by nothing else:

```
$ grep -rn "PINNED\|\"pinned\"" --include=*.rs shell/src-tauri/src | grep -v tests
shell/src-tauri/src/capture_store.rs:462:const PINNED: &str = "pinned";
shell/src-tauri/src/capture_store.rs:498:            .filter(|&index| records[index].retention != PINNED && records[index].ts < cutoff)
shell/src-tauri/src/capture_store.rs:515:            .filter(|&index| !selected[index] && records[index].retention != PINNED)
$ grep -rn "UPDATE captures" --include=*.rs shell/src-tauri/src | wc -l
       0
$ grep -rn "set_pinned\|capture_pin\|capture_set_pinned" --include=*.rs --include=*.ts --include=*.tsx \
    shell/src-tauri/src shell/ui/src src/app | wc -l
       0
```

`insert` writes `retention: "default"` (`capture_store.rs:239`) and the column
is never written again — `rebuild_index` only copies whatever the sidecar
already held (`:178-193`). So every capture that has ever been taken is
unpinned, and the trim that now runs on every insert (`:277-280`) is free to
take any of them.

The live store on this machine says the same thing:

```
$ sqlite3 "$HOME/Library/Application Support/com.ruoxi.shell/capture_index.sqlite" \
    "select retention, count(*) from captures group by retention;"
default|11
$ sqlite3 .../capture_index.sqlite "select datetime(min(ts)/1000,'unixepoch') from captures;"
2026-09-30 17:24:59
```

Eleven captures, all `default`, the oldest from 2026-09-30 across 39.1 MB. The
timeline cannot even show which ones are protected, because the row the UI
renders carries no such field:

```
$ grep -c pinned shell/src-tauri/src/timeline.rs
0
```

and `TimelineRow` (`timeline.rs:36-46`) is `capture_id, ts_ms, scope, app,
window_title, w_px, h_px, scale, bytes` — nothing a pin could travel in.

**What it costs, honestly.** No capture has been deleted by a trim for being
unpinnable, because on this machine neither `retention_days` nor `quota_gb` is
set (`grep -o '"retention_days"\|"quota_gb"' settings.json` → no match), so the
policy is "keep everything under 5 GiB". The cost is the shape of the only
protection a person has: two global keys, one of which keeps **everything**
forever and the other of which forgets **everything** older than *N* days. The
person who wants the receipt screenshot kept and the wallpaper frame from
breakfast discarded has no way to say it — and the moment they set a window,
the trim takes the receipt on the next capture. A soft cap whose per-capture
exception cannot be set is a cap that deletes the wrong half.

The dependency left this out deliberately, and named it: "Pin/unpin
(RFC-0003:134). The planner honours `retention == "pinned"`, but no command or
control sets it yet; adding one is its own feature"
(`docs/prd/trim-the-capture-store.md` §4).

## 2. Solution

One writer for the column the planner already reads. `CaptureStore::set_pinned(capture_id, pinned)`
sets `retention` to `pinned` or back to `default` for a capture the store holds,
**rewrites that capture's JSON sidecar** so the file agrees with the index (the
sidecars are the source of truth and `rebuild_index` re-reads them), and returns
the updated record; an id the store does not hold returns `None` and writes
nothing. `TimelineRow` grows `pinned: bool` so the state the planner honours is
visible to whatever lists the capture. `capture_set_pinned` is the shell command
over a testable inner `set_pinned_at(root, capture_id, pinned)`, the same split
`clear_local_store(root)` / `capture_delete_all(app)` uses
(`capture_store.rs:775-800`), and it is registered in the invoke handler beside
`capture_delete_all` (`lib.rs:114`). No planning logic changes: `plan_trim`
already never selects a pinned capture and already counts its bytes.

| Rejected | Reason |
| --- | --- |
| Record the pin in the index only | The index is derived data: `rebuild_index` deletes every row and re-inserts from the sidecars (`capture_store.rs:169-205`), so a pin that never reached the file disappears at the next rebuild — the same class of bug `mark-deleted-capture-refs` R2 fixed for the deletion marker |
| A separate `pins` table or a `pinned` boolean column | The `retention` column already exists (`capture_store.rs:642`), already round-trips through the sidecar, and is already what `plan_trim` reads at `:498` and `:515`; a second column would make "is this protected" a question with two answers that can disagree |
| A global "pause trimming" switch | That is the tray's pause-captures control (RFC-0003:134) reused for something else, and it restores exactly the all-or-nothing choice this PRD removes |
| Keep everything by default and never trim | RFC-0003:132 makes the soft cap the default; a store that never trims is the unbounded store `trim-the-capture-store` measured at 39.1 MB in eleven captures |
| Refuse an insert when everything is pinned | The planner already documents the honest behaviour — pinned bytes still count, so a store pinned past its quota reports every unpinned capture it can remove (`capture_store.rs:472-476`) — and a capture that cannot be saved is a worse answer than a cap that cannot be met |
| Add the timeline toggle here | That is the `ui` surface; a PRD names one surface, and a window change would put a UI gate on a store feature. `TimelineRow.pinned` is the whole contract the UI PRD needs |

## Northstar

- **Metric:** Count of the feature's six end-to-end pin guarantees that hold: pin and unpin rewrite the retention and sidecar, a pin survives an index rebuild, the timeline row reports `pinned`, the shell command answers an unknown id with an error, the command is registered in the invoke handler, and an insert-time trim spares a pinned capture then takes it after unpin
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::a_pin_flips_the_retention_and_an_unknown_capture_is_left_alone capture_store::tests::a_pin_survives_a_rebuild_from_the_sidecars timeline::tests::a_row_reports_whether_its_capture_is_pinned capture_store::tests::the_pin_command_answers_an_unknown_capture capture_store::tests::an_insert_time_trim_keeps_the_pinned_capture; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; awk '/generate_handler!\[/{f=1} f{print} f&&/^[[:space:]]*\]/{exit}' shell/src-tauri/src/lib.rs | grep -q 'capture_store::capture_set_pinned' && n=$((n+1)); echo "$n"; test "$n" -eq 6` → one number on stdout, exit 0 only when the count equals the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list`, runs it with `--exact` so a longer name cannot inflate the leg, and requires `1 passed; 0 failed` in its run output; registration is checked inside the `generate_handler!` block in `lib.rs`, and the awk exits at the first line whose first non-blank character is `]` so a bare `]` terminator cannot run it to end of file)
- **Target:** 6
- **Last measured:** 6 — 2026-12-30

## 3. Requirements

- [x] R1 — When the shell asks to pin a capture the store holds, it shall set
  that capture's `retention` to `pinned`, write the same value into the
  capture's JSON sidecar, and return the updated record; unpinning shall return
  it to `default`, and an id the store does not hold shall return `None`, leave
  every row and file untouched, and report no error. · evidence: docs/evidence/2026-12-09/pin-a-capture-against-the-trim/R1.md
  - Serves: every capture born `default` with no writer that can change it.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::a_pin_flips_the_retention_and_an_unknown_capture_is_left_alone` → `1 passed`
- [x] R2 — When the index is rebuilt from the sidecars after a pin, the rebuilt
  store shall still report that capture as `pinned`; an unpin shall survive the
  same rebuild as `default`. · evidence: docs/evidence/2026-12-09/pin-a-capture-against-the-trim/R2.md
  - Serves: a pin that lives only in derived data and vanishes on rebuild.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::a_pin_survives_a_rebuild_from_the_sidecars` → `1 passed`
- [x] R3 — When the timeline lists a capture whose retention is `pinned`, the
  row shall carry `pinned: true`, and `false` for one whose retention is
  `default`. · evidence: docs/evidence/2026-12-09/pin-a-capture-against-the-trim/R3.md
  - Serves: the timeline that cannot show which captures the trim will spare.
  - Gate: `cd shell/src-tauri && cargo test --lib timeline::tests::a_row_reports_whether_its_capture_is_pinned` → `1 passed`
- [x] R4 — When the UI invokes `capture_set_pinned` with a capture id and a
  boolean, the shell shall pin or unpin through the store root the other capture
  commands use, and shall answer an unknown capture id with an error string
  rather than a silent success; the command shall be registered in the invoke
  handler. · evidence: docs/evidence/2026-12-09/pin-a-capture-against-the-trim/R4.md
  - Serves: RFC-0003:134's pin/unpin control, which has no entry point today.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::the_pin_command_answers_an_unknown_capture && grep -c 'capture_store::capture_set_pinned' src/lib.rs` → `1 passed` and `1`
- [x] R5 — While the store is over its quota, an insert shall take the unpinned
  captures the plan selects and leave a pinned capture in place even when it is
  the oldest and the largest, and after that capture is unpinned the next trim
  shall be free to take it. · evidence: docs/evidence/2026-12-09/pin-a-capture-against-the-trim/R5.md
  - Serves: the trim that spares a "pinned" capture nothing can ever be.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::an_insert_time_trim_keeps_the_pinned_capture` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). Every
requirement here touches the Rust shell, so it names its own `cargo test --lib` command above as well.

## 4. Out of scope

- The pin control in the timeline window. That is the `ui` surface, and
  `TimelineRow.pinned` is the flag it needs; a UI PRD adds the toggle and can
  exercise it through the existing `?view=timeline&demo=1` harness
  (`shell/ui/src/App.tsx:255`).
- The tray notice when a trim runs (RFC-0003:133). `trim` already returns the
  removed ids; showing them is its own feature, named in
  `docs/prd/trim-the-capture-store.md` §4.
- Auto-captures carrying a shorter default retention (RFC-0003:126) — a
  retention-tagging feature, not a pin.
- Whether manual deletes respect a pin. `delete_all` and `delete_day` still take
  pinned captures: RFC-0003:136 makes every delete hard-delete image, index row
  and citation, and a person who clicks "delete all" means all. Said here so it
  is a decision, not a bug found later.
- A cap on how many captures may be pinned, or a pin count in `capture_store_stats`.
- Sweeping memory refs of a capture a trim takes: `mark-deleted-capture-refs`
  wired the marker to the manual delete, and wiring `trim`'s ids to the same
  sweep is that feature's follow-up, not this one.

## 5. History

- 2026-12-09 — PRD written: RFC-0003:134's pin/unpin is the one control of four
  with no writer, `retention` is written as `default` on every insert and never
  again, and the live store holds eleven captures all unpinned under a trim that
  now runs on every insert.
- 2026-12-09 — R1 done: `CaptureStore::set_pinned` is the writer, and it rewrites
  the JSON sidecar as well as the index row so a rebuild keeps the pin. R2–R5
  (rebuild survival, the timeline row, the command, the insert-time trim) are
  still open.
- 2026-12-09 — R2 done: `a_pin_survives_a_rebuild_from_the_sidecars` deletes the
  index and rebuilds it from the sidecars, and the rebuilt store still reports
  `pinned`, then `default` after an unpin. R3–R5 (the timeline row, the command,
  the insert-time trim) are still open.
- 2026-12-09 — R3 done: `TimelineRow` carries `pinned`, filled through
  `CaptureRecord::is_pinned()`, so the timeline can show which captures the trim
  spares. R4–R5 (the shell command, the insert-time trim) are still open.
- 2026-12-09 — R4 done: `capture_set_pinned` is registered in the invoke handler
  over `set_pinned_at(root, capture_id, pinned)`, so the UI has the entry point
  RFC-0003:134 asks for and an unknown id answers an error naming the capture
  instead of a silent success. R5 (the insert-time trim) is still open.
- 2026-12-09 — R5 done: `an_insert_time_trim_keeps_the_pinned_capture` pins the
  oldest and largest capture under a 30-byte cap, inserts over it, and asserts
  the pin survives with image, sidecar and row while the unpinned capture the
  plan selects goes, then unpins it and takes it on the next insert. No
  production line changed — `plan_trim` already skips `pinned` — so the test was
  proved non-vacuous by removing those two filters and watching it fail. Every
  box is ticked; the feature is finished and goes to review.
- 2026-12-09 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar added: 6 of 6 pin guarantees hold, measured 6 against target 6.
- 2026-12-20 — northstar measured: 6 of 6 pin guarantees hold (6 against target 6); evidence in `docs/evidence/2026-12-20/pin-a-capture-against-the-trim/northstar.md`. Review of PR #186: the cargo legs now run `-- --exact` so a longer test name cannot inflate the count.
- 2026-12-23 — measure job: re-ran the northstar command (`6`, target `6`) and audited the visible path. No pin control exists in `shell/ui/src` (the timeline toggle is deferred to a separate `ui` PRD in §4), so there is no dead control or friction to fix; no production change was made. Evidence: `docs/evidence/2026-12-23/pin-a-capture-against-the-trim/northstar.md`.
- 2026-12-27 — measure job: re-ran the northstar command (`6`, target `6`) and audited the visible path again after the stage sync. Still no pin control in `shell/ui/src` (the timeline toggle is deferred to a separate `ui` PRD in §4), and `capture_set_pinned` resolves the same `app_data_dir` root the timeline and capture commands use, so there is no dead control or friction to fix; no production change was made. Evidence: `docs/evidence/2026-12-27/pin-a-capture-against-the-trim/northstar.md`.
- 2026-12-27 — review response (PR #341 finding 5): the northstar's registration leg now exits on any closing-bracket line (`^[[:space:]]*\]`) instead of only `])`, so a bare `]` terminator cannot make the grep scan the rest of `lib.rs`.
- 2026-12-30 — measure job: re-ran the northstar command (`6`, target `6`) and audited the visible path. Still no pin control in `shell/ui/src` (the timeline toggle is deferred to a separate `ui` PRD in §4), and `capture_set_pinned` resolves the same `app_data_dir` root the timeline and capture commands use, so there is no dead control or friction to fix; no production change was made. Evidence: `docs/evidence/2026-12-30/pin-a-capture-against-the-trim/northstar.md`.
