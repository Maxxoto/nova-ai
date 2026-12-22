---
feature: notice-the-trim-in-the-tray
branch: feat/notice-the-trim-in-the-tray
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: shell
order: 70
depends: [trim-the-capture-store]
---

# Say what the trim took

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-09) — 4/4 requirements ticked, merged in [#36](https://github.com/Maxxoto/nova-ai/pull/36); evidence in [`docs/evidence/2026-12-09/notice-the-trim-in-the-tray/`](../evidence/2026-12-09/notice-the-trim-in-the-tray/)
- **Refs:** `shell/src-tauri/src/capture_store.rs:208` (`insert` returns two
  things), `:279` (the trim's report is dropped), `:382` (`trim`'s contract),
  `:409-418` (the sizes the plan already reads), `:141` / `:787` (the manual
  delete's receipt) · `shell/src-tauri/src/lib.rs:406` and
  `shell/src-tauri/src/overlay.rs:402` (both capture routes) ·
  `shell/src-tauri/src/tray.rs:105` (the menu, nine `MenuItem`s plus two
  check items) ·
  RFC-0003 §4.7 lines 132-133 · DESIGN.md
  `components.tray-menu` (272-282), `tray-view` (505-509), banners (518-519)

## 1. Problem

RFC-0003 §4.7 makes the trim a reported event, not a silent one:

> - Quota: soft cap (default 5 GB, configurable) → oldest unpinned auto-first
>   LRU cleanup, tray notification when trimming.
> — RFC-0003:132-133

Every other clause of that paragraph now has a builder: the quota, the optional
window, delete-all, delete-day, pause and pin each got a PRD. The notice did
not, and the two PRDs that ran closest to it both said so and handed it
forward:

> - The tray notice when trimming (RFC-0003:133). `trim` returns the ids so the
>   next shell change can raise it; nothing shows it in this PRD, and trimming
>   silently is a smaller harm than a store that never stops growing. This is a
>   promise the RFC makes that stays unbuilt, named here so it is not lost.
> — `docs/prd/trim-the-capture-store.md`:159-163

> - The tray notice when a trim runs (RFC-0003:133). `trim` already returns the
>   removed ids; showing them is its own feature, named in
>   `docs/prd/trim-the-capture-store.md` §4.
> — `docs/prd/pin-a-capture-against-the-trim.md`:165-167

The trim runs on every capture, inside the insert, and throws its report away.
`insert` hands back the record and a `created` flag and nothing else
(`capture_store.rs:208`), so the ids `trim_locked` returns at `:279` — oldest
first, already ordered to be reported — are consumed by `?`:

```
$ sed -n '274,281p' shell/src-tauri/src/capture_store.rs
        // The store changes size here and nowhere else, so this is the one
        // moment a trim cannot race a question about a capture: everything the
        // policy selects goes now, and the capture just written never does.
        let policy = self.policy();
        self.trim_locked(&conn, policy, record.ts, Some(&record.capture_id))?;
        Ok((record, true))
```

`trim` documents the deletion as reportable — "the removed ids come back oldest
first so a caller can report what a trim took" (`:382`) — and no production
caller reports it. `trim` itself is called only from a test; the one live path
is the insert above:

```
$ grep -rn "trim_locked(\|\.trim(" --include=*.rs shell/src-tauri/src | grep -v "\.trim()"
shell/src-tauri/src/capture_store.rs:279:        self.trim_locked(&conn, policy, record.ts, Some(&record.capture_id))?;
shell/src-tauri/src/capture_store.rs:384:        self.trim_locked(&conn, policy, now_ms, None)
shell/src-tauri/src/capture_store.rs:389:    fn trim_locked(
shell/src-tauri/src/capture_store.rs:946:        let removed = store.trim(quota, 4_000).expect("trim");
```

Both capture routes discard it the same way: the worker matches on
`store.insert(...)` at `lib.rs:406` and builds its message from `record` and
`created` alone, and the region overlay takes `let (record, _created)` at
`overlay.rs:402-403`. The deletion is real — an existing test inserts over a
cap and watches three captures go — while the insert reports only that it
saved:

```
$ cd shell/src-tauri && cargo test --lib capture_store::tests::an_insert_trims_what_the_policy_selects
running 1 test
test capture_store::tests::an_insert_trims_what_the_policy_selects ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 139 filtered out; finished in 0.01s
```

Nothing else in the shell or the UI says a word about it:

```
$ grep -rni "last trim" --include=*.rs --include=*.ts --include=*.tsx shell/src-tauri/src shell/ui/src | wc -l
       0
$ grep -rn "trimmed" --include=*.rs shell/src-tauri/src
shell/src-tauri/src/timeline.rs:35:/// One timeline row: the store record trimmed to the fields the UI renders,
shell/src-tauri/src/capture_store.rs:954:        assert!(!image(&oldest).exists(), "the trimmed image is gone");
shell/src-tauri/src/capture_store.rs:1294:            "the capture just written is never the one trimmed"
```

The tray builds nine `MenuItem`s and two check items (`grep -c
"MenuItem::with_id" shell/src-tauri/src/tray.rs` → `9`) and never changes a
single one's words (`grep -rn "set_text" --include=*.rs shell/src-tauri/src |
wc -l` → `0`), and the tooltip cannot carry the notice: it is the transient
state channel. The capture worker
sets "Ruoxi — saved <id> (new)" from `lib.rs:432`, and `emit_capture` then
opens the hands-free ask, whose push-to-talk path writes "Ruoxi — listening"
over it (`lib.rs:182`); the supervisor writes "brain connected" and "resting"
the same way (`supervisor.rs:38`). A line written there is erased by the app
itself in the middle of the same capture.

The manual delete is not silent — `delete_all`/`delete_day` answer with
`DeletedCaptures { capture_ids, removed }` (`:141`), `clear_local_store` adds
`marked_memory` (`:787`), and the timeline confirms with "Local store cleared"
(`shell/ui/src/components/timeline/TimelineView.tsx:339`). The trim is the one
delete with no receipt, so RFC-0003's "tray notification when trimming" is the
last unbuilt clause of §4.7.

**What it costs, honestly.** On this machine the trim has not fired yet: the
store holds eleven captures at 39.1 MB, all `default`, and `settings.json`
carries no `quota_gb` key, so the policy is the 5 GiB default
(`settings.rs:111`).

```
$ find "$HOME/Library/Application Support/com.ruoxi.shell/captures" -name "*.png" | wc -l
      11
$ find "$HOME/Library/Application Support/com.ruoxi.shell/captures" -name "*.png" \
    -exec stat -f "%z" {} + | awk '{s+=$1} END {printf "%d bytes (%.1f MB)\n", s, s/1048576}'
41023416 bytes (39.1 MB)
$ sqlite3 "$HOME/Library/Application Support/com.ruoxi.shell/capture_index.sqlite" \
    "select retention, count(*) from captures group by retention;"
default|11
```

So the cost is prospective, but it is not speculative: the test above proves
the insert deletes, and the greps prove nothing anywhere names it. The first
capture that takes the store past its cap deletes the oldest images — while the
only message the app shows says "saved", and the tooltip is already gone by the
time the panel opens. A cap that deletes is a cap a person can live with only
if something tells them it did.

## 2. Solution

Give the trim the receipt the manual delete already has, and put it on the one
tray surface whose words are not overwritten. `insert` returns
`InsertOutcome { record, created, trimmed }` with
`Trimmed { capture_ids, bytes }` — the ids the plan deleted, oldest first, and
the bytes those images held, summed from the sizes `trim_locked` already reads
for the plan (`capture_store.rs:409-418`). `trim` keeps its `Vec<String>`
contract by mapping the report, so `capture_delete_all`, `delete_day` and the
memory sweep read exactly what they read today. `tray.rs` gains one disabled
menu item, id `last_trim`, built beside the capture items (`tray.rs:105-171`)
with the empty report's label, and `tray::note_trim(app, &trimmed)` rewrites
that label on the main thread to "Last trim — 3 captures · 11.8 MB"; both
capture routes call it, the worker inside the `run_on_main_thread` block it
already needs for the tooltip (`lib.rs:433-437`) and the region overlay right
after its insert. The item's own text is the record, so there is no new state
and no new dependency, and the tooltip stays the state channel it is. The
`components.tray-menu` block in `docs/DESIGN.md` gains the line in the same
commit, so the design lists the item the menu builds.

| Rejected | Reason |
| --- | --- |
| Write the notice into the tray tooltip | The tooltip is the state channel — "listening" (`lib.rs:182`), "brain connected" (`:192`), "resting" (`supervisor.rs:38`) — and the capture flow overwrites the saved line in the same breath; a trim notice there is a message the app erases itself |
| `tauri-plugin-notification` for a real OS banner | No notification plugin in `Cargo.toml` or `capabilities/default.json`, so it adds a dependency and an OS permission for one line of text; DESIGN.md:518-519 keeps status inline and rules out toast modals |
| A panel banner | That is the `ui` surface: it needs `panel:capture` to grow a field and a React change, and the panel is gone the moment the person clicks away while the tray keeps the record |
| A row per trimmed capture in the timeline | The captures are gone; the timeline lists what the store holds, and a tombstone list is a different feature |
| Persist the last trim in `settings.json` | Derived state next to preferences, and it would outlive a store the person cleared; `pause_captures` and `offline` are inputs, this is an outcome |
| Log it with `eprintln!` | Nobody reads a tray app's stderr — that is how the ids disappeared in the first place |
| Report the spared captures too | That reads the plan rather than the delete, and `pin-a-capture-against-the-trim` is under review; the same line can grow "2 pinned kept" later without changing this contract |

## Northstar

- **Metric:** Count of the feature's four trim-notice guarantees that hold: an insert returns the captures and bytes its trim removed, `trim` still reports the removed ids, the tray renders a trim in words, and every trim entry point — both capture routes and the Settings policy-change route — rewrites the one `last_trim` menu item
- **Command:** the fenced block below prints one number on stdout and exits 0 only when the count equals the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list`, runs it with `--exact` so a longer name cannot inflate the leg, requires `1 passed; 0 failed` in its run output, and keeps cargo's stderr visible; the wiring leg requires one `tray::note_trim` call in each capture route and in `settings.rs` beside `trim_on_policy_change`, and the `TRIM_ITEM_ID` item in `tray.rs`):

  ```bash
  n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list)" && for t in capture_store::tests::an_insert_reports_what_its_trim_removed capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids tray::tests::the_last_trim_reads_in_words; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; lib=$(grep -c 'tray::note_trim' shell/src-tauri/src/lib.rs); ovl=$(grep -c 'tray::note_trim' shell/src-tauri/src/overlay.rs); st=$(grep -c 'trim_on_policy_change' shell/src-tauri/src/settings.rs); snt=$(grep -c 'tray::note_trim' shell/src-tauri/src/settings.rs); tray=$(grep -c 'TRIM_ITEM_ID' shell/src-tauri/src/tray.rs); if [ "$lib" -eq 1 ] && [ "$ovl" -eq 1 ] && [ "$st" -ge 1 ] && [ "$snt" -ge 1 ] && [ "$tray" -ge 1 ]; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 4
  ```
- **Target:** 4
- **Last measured:** 4 — 2026-12-23

## 3. Requirements

- [x] R1 — When an insert's trim removes captures, `CaptureStore::insert` shall
  return them beside the record and `created` — the ids oldest first and the
  bytes their images held; when the policy selects nothing, or the insert is an
  exact duplicate, the report shall be empty. · evidence: docs/evidence/2026-12-09/notice-the-trim-in-the-tray/R1.md
  - Serves: the report the insert computes and drops.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::an_insert_reports_what_its_trim_removed` → `1 passed`
- [x] R2 — `CaptureStore::trim` shall keep returning the ids it removed, oldest
  first, so the manual delete and the memory sweep keep reading the contract
  they read today. · evidence: docs/evidence/2026-12-09/notice-the-trim-in-the-tray/R2.md
  - Serves: a report added to the insert path must not change the delete path.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids` → `1 passed`
- [x] R3 — The shell shall render a trim report as one menu line: `No captures
  trimmed this session` for an empty report, and `Last trim — 1 capture ·
  8.0 MB` / `Last trim — 3 captures · 11.8 MB` otherwise, with binary units and
  one decimal above the byte. · evidence: docs/evidence/2026-12-09/notice-the-trim-in-the-tray/R3.md
  - Serves: nothing in the shell or the UI puts a trim in words.
  - Gate: `cd shell/src-tauri && cargo test --lib tray::tests::the_last_trim_reads_in_words` → `1 passed`
- [x] R4 — The tray menu shall carry that line as a disabled item installed with
  the empty report, and both capture routes — the worker and the region
  overlay — shall replace it after their insert, so the newest trim is the one
  on screen and both routes read the same. · evidence: docs/evidence/2026-12-09/notice-the-trim-in-the-tray/R4.md
  - Serves: RFC-0003:133's tray notification, which no surface raises.
  - Gate: `cd shell/src-tauri && grep -c 'tray::note_trim' src/lib.rs src/overlay.rs && grep -c 'TRIM_ITEM_ID' src/tray.rs` → `src/lib.rs:1`, `src/overlay.rs:1`, `src/tray.rs:3`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). Every
requirement here touches the Rust shell, so it names its own `cargo test --lib` command above as well.

## 4. Out of scope

- The trim itself: when it runs, what it selects, the quota and the window are
  `trim-the-capture-store`'s; this PRD only reports a trim that already
  happened.
- Saying how many captures a pin spared, or that everything left is pinned:
  that reads the plan, not the delete, and the pin's PRD is still under review.
- A history of past trims in the timeline or Settings, and any click on the
  line — the item is a record, not a control.
- A real OS notification banner (`tauri-plugin-notification`): a separate
  decision about a dependency and a permission, not a line of words.
- Remembering the last trim across a relaunch: the line is per session, so it
  never claims a store was untouched when the trim ran before the app started.
- Sweeping the memory refs of a capture a trim takes: `trim`'s ids are that
  sweep's input, and `pin-a-capture-against-the-trim` §4 already names it.
- Any panel or timeline notice of a trim: the `ui` surface.

## 5. History

- 2026-12-09 — R4 ticked: the menu installs a disabled `last_trim` item with the
  empty report's words and `tray::note_trim` rewrites it from the `MenuItem`
  handle kept in a `OnceLock`, on the main thread like the icon swap; the
  capture worker raises it inside the `run_on_main_thread` block it already
  needed for the tooltip and the region overlay stops discarding
  `InsertOutcome::trimmed`. `components.tray-menu` in DESIGN.md lists the line,
  so the design names the item the menu builds. Every clause of RFC-0003 §4.7
  now has a builder: the trim is no longer the one silent delete.

- 2026-12-09 — R3 ticked: `tray::trim_label` turns a `Trimmed` into the menu line
  (`No captures trimmed this session` / `Last trim — 3 captures · 11.8 MB`) and
  `tray::format_bytes` is the binary ladder the timeline already uses, so a size
  reads the same in both; the test pins the byte edges (1000 B, 1.0 KB) that a
  decimal ladder would get wrong. Nothing installs the line yet — R4 does.
- 2026-12-09 — R2 ticked: `trim` keeps its `Vec<String>`, oldest first, and
  `trim_reports_the_removed_ids_oldest_first` pins the order and the type, which
  the single-id gate test could not; a reversed plan fails it. Nothing on the
  delete path changed.
- 2026-12-09 — R1 ticked: `insert` returns `InsertOutcome { record, created, trimmed }`
  and `trim_locked` returns `Trimmed { capture_ids, bytes }`, summed from the sizes
  the plan already read; `trim` maps the report back to `Vec<String>` so the delete
  path is unchanged. Both capture routes read the outcome's fields only — nothing
  raises the report until R4.
- 2026-12-09 — PRD written: RFC-0003:133's "tray notification when trimming"
  is the last unbuilt clause of §4.7, deferred by `trim-the-capture-store` and
  again by `pin-a-capture-against-the-trim`; `insert` computes the report and
  drops it at `capture_store.rs:279`, both capture routes discard it, and
  nothing in Rust or the UI names a trim.
- 2026-12-09 — status set to `Implemented`: the record now says what merged, not what was ready to merge.

- 2026-12-15 — northstar job: defined the metric as the four trim-notice guarantees (insert reports removed captures and bytes, `trim` keeps its id report, the tray renders the line in words, and both capture routes rewrite the one `last_trim` item), ran the command on this Mac and measured `4` against the target `4`.
- 2026-12-20 — measure job: re-ran the command (`4`, target `4`) and audited the tray path. Both capture routes called `note_trim` on every insert, so the next capture whose insert trimmed nothing replaced the session's last report with "No captures trimmed this session"; `note_trim` now ignores an empty report and keeps the last trim standing, pinned by a red-then-green test. Evidence: `docs/evidence/2026-12-20/notice-the-trim-in-the-tray/northstar.md`.
- 2026-12-23 — measure job: re-ran the command (`4`, target `4`) and audited the trim-notice path including the Settings policy-change route (`settings.rs:675`): all three trim entry points still call `note_trim`, the tray's `trim_update` keeps the last real trim over empty reports, and the tray + policy-change tests pass with no dead control or friction found. Evidence: `docs/evidence/2026-12-23/notice-the-trim-in-the-tray/northstar.md`.
- 2026-12-23 — review response on PR #220: added the Settings policy-change route (`trim_on_policy_change` and `tray::note_trim` in `settings.rs`) to the northstar's wiring leg, fenced the command with cargo stderr visible and `--exact` run legs, and restored the 2026-12-15 `trim-the-capture-store` northstar transcript; re-ran the command (`4`, target `4`). Evidence: `docs/evidence/2026-12-23/notice-the-trim-in-the-tray/northstar.md`.
