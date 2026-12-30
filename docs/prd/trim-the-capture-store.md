---
feature: trim-the-capture-store
branch: feat/trim-the-capture-store
base: stage
rfc: docs/rfc/RFC-0003-screen-capture.md
surface: shell
order: 60
depends: []
---

# Trim the capture store to a quota

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 5/5 requirements ticked, merged in [#32](https://github.com/Maxxoto/nova-ai/pull/32); evidence in [`docs/evidence/2026-12-09/trim-the-capture-store/`](../evidence/2026-12-09/trim-the-capture-store/)
- **Refs:** `shell/src-tauri/src/capture_store.rs:194` (`insert`), `:302-308`
  (the only deletes), `:310-335` (`delete_where`), `:444` (the `retention`
  column), `:539` (`stats_from`) · `shell/src-tauri/src/settings.rs:143-193`
  (the settings the store never reads) · `shell/ui/src/components/settings/SettingsWindow.tsx:304-308`
  (the size the user is shown) · RFC-0003 §4.7 lines 128-136 ·
  RFC-0009 §4.5 lines 96-99, §5 line 153

## 1. Problem

Both RFCs promise a cap, in the same words, and neither is implemented:

> - Quota: soft cap (default 5 GB, configurable) → oldest unpinned auto-first
>   LRU cleanup, tray notification when trimming.
> - User controls: delete-all, delete-day, pause captures (tray), pin/unpin.
> — RFC-0003:132-134

> - Defaults and controls per RFC-0003 §4.7 (manual-delete default, optional
>   auto-delete window, quota + LRU trim, pin, pause).
> - `PrivacySettings {offline, retention_days|null, quota_gb, allowlist[],
>   auto_capture_apps[]}`.
> — RFC-0009:98-99, 153

Nothing in the tree reads those keys, and nothing reads the `retention` column
the store already carries:

```
$ grep -rn "retention_days\|quota" --include=*.rs --include=*.py --include=*.ts --include=*.tsx \
    shell/src-tauri/src shell/ui/src src/app | wc -l
       0
$ grep -rn "retention" --include=*.rs shell/src-tauri/src | grep -v capture_store.rs
shell/src-tauri/src/ask.rs:433:            retention: "default".to_string(),
shell/src-tauri/src/timeline.rs:302:            retention: "default".to_string(),
```

`insert` (`capture_store.rs:194`) writes the image, its JSON sidecar and the
index row, then returns `(record, created)`. It never looks at how much the
store already holds; the one size calculation in the module, `stats_from`
(`:539`), is only ever called by the Settings window. The only deletions are
the two a person clicks — `delete_all` and `delete_day` (`:302-308`) — so the
store grows until the disk decides otherwise. A `retention` column exists
(`:444`) and is written as `"default"` on every insert (`:225`), but no code
path can ever set it to `pinned`: the string appears nowhere.

**What that costs today is visible in the live store**, measured on this
machine's app data dir (`~/Library/Application Support/com.ruoxi.shell`):

```
$ find captures -name '*.png' -exec stat -f '%z %N' {} + | awk '{s+=$1; n++} END {printf "%.1f MB over %d files, mean %.2f MB\n", s/1048576, n, s/n/1048576}'
39.1 MB over 11 files, mean 3.56 MB
$ sqlite3 capture_index.sqlite "select retention, count(*) from captures group by retention;"
default|11
$ sqlite3 capture_index.sqlite "select datetime(ts/1000,'unixepoch') from captures order by ts asc limit 1;"
2026-09-30 17:24:59
```

Eleven captures already hold 39.1 MB, the largest is a 6.7 MB full-screen
frame, and the oldest is from 2026-09-30 — it has outlived every reason it was
taken and there is no mechanism that will ever remove it. The Settings window
prints exactly this number with no control next to it:

```
return `${formatBytes(stats.bytes)} across ${captures} · encrypted at rest.`;   // SettingsWindow.tsx:307
```

**Projection, not observation:** at the measured mean of 3.56 MB the promised
5 GB soft cap is about 1,400 captures, and full-screen frames at 6.7 MB reach
it in roughly 800. Ten captures a day gets there in about five months. The
disk-full event itself has not been observed here; what is observed is that
every input to it is real and nothing bounds it.

**Cost:** a screen recorder that never forgets is the surveillance shape
RFC-0009 exists to rule out — the user is shown a growing total and told the
store is encrypted, when the honest statement is that it is unbounded. This
PRD was split out of `mark-deleted-capture-refs`, which fixes what a delete
does and deliberately left *when* one happens alone (`docs/prd/mark-deleted-capture-refs.md`,
§4 Out of scope).

## 2. Solution

One planner and one trim. `RetentionPolicy { window_days: Option<u32>,
quota_bytes: u64 }` is read from settings keys `retention_days` (absent =
`null` = keep everything) and `quota_gb` (absent = 5, read as
5 * 1024³ = 5 368 709 120 bytes, which is what RFC-0003's "default 5 GB"
means in a store whose sizes are reported in GiB by `formatBytes`). A pure
`plan_trim(records, sizes, policy, now_ms) -> Vec<String>` returns the capture
ids to delete: captures older than the window first (if a window is set), then
the oldest unpinned captures until the remaining bytes fit the quota, never a
capture whose `retention` is `pinned`, never the same id twice. The store then
grows one method, `trim`, which deletes the planned captures through the
existing delete path — image, sidecar, index row — and returns the ids it
removed, so a later shell change can raise the tray notice RFC-0003:133 asks
for and the sweep in `mark-deleted-capture-refs` can mark their memory refs.
`insert` calls `trim` with the store's policy before it returns, so the store
is never above its quota by more than the one capture that was just written.

| Rejected | Reason |
| --- | --- |
| Trim on a timer from the supervisor | Needs a clock of its own and can fire between asks, deleting the capture the panel is about to ask about; the store already knows its size at write time, and write time is the only moment a person is not mid-question |
| Delete a whole `delete_day` when over quota | A day is not a size: it would throw away this morning's screenshots to pay for last month's, and on a busy day deleting "the day" deletes everything |
| Hard-code 5 GB with no setting | RFC-0009 §5 names `retention_days` and `quota_gb`; a 256 GB Mac needs a smaller cap than a 2 TB one, and a user who wants everything kept must be able to say so |
| Make the quota opt-in, default off | RFC-0003:132 makes the soft cap the default and the *auto-delete window* the opt-in part. Shipping "off" repeats the bug with a setting next to it |
| Refuse the new capture when the store is full | Punishes the capture the user just took instead of the oldest one nobody has looked at since September; it also turns an insert into an error path the capture flow has to explain |
| Trim from the Settings window | The cap has to hold when nobody opens Settings, which is all but a few minutes a day |

## Northstar

- **Metric:** Count of the feature's eight working guarantees that hold: settings default to keep everything under a 5 GiB cap, a retention window selects only older unpinned captures, the planner trims the oldest until the store fits, trim deletes the planned files and reports their ids, an insert trims to the policy while keeping the new capture, the Settings `Local store` row re-reads the trimmed store when the shell reports its window focused, a saved cap or window trims the store immediately instead of waiting for the next capture, and the row shows the trimmed size once that save resolves
- **Command:** the fenced block below prints one number on stdout and exits 0 only when the count equals the target (anchors itself to the repo root; each Rust leg requires the exact test name in `cargo test --lib -- --list`, runs it with `--exact` so a longer name cannot inflate the leg, requires `1 passed; 0 failed` in its run output, and keeps cargo's stderr visible; the two UI legs run the shipping Playwright tests so each counts only when its e2e actually passes):

  ```bash
  n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list)" && for t in settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap capture_store::tests::a_retention_window_selects_only_older_unpinned_captures capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids capture_store::tests::an_insert_trims_what_the_policy_selects capture_store::tests::a_policy_change_trims_the_store_now; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g 're-reads the store size when the window regains focus' >/dev/null 2>&1; then n=$((n+1)); fi; if pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g 'trims and re-reads the store when the cap is saved' >/dev/null 2>&1; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 8
  ```
- **Target:** 8
- **Last measured:** 8 — 2026-12-22

## 3. Requirements

- [x] R1 — When `settings.json` carries no retention keys, the loaded settings
  shall present `retention_days: null` and a quota of 5 368 709 120 bytes, and
  a file written before these keys existed shall load with those defaults
  rather than fail. · evidence: docs/evidence/2026-12-09/trim-the-capture-store/R1.md
  - Serves: the cap that exists only in an RFC.
  - Gate: `cd shell/src-tauri && cargo test --lib settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap` → `1 passed`
- [x] R2 — When a retention window is configured, the planner shall select
  every capture older than that window and no capture inside it, and shall
  never select a capture whose `retention` is `pinned`. · evidence: docs/evidence/2026-12-09/trim-the-capture-store/R2.md
  - Serves: the capture from 2026-09-30 that no mechanism will ever remove.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::a_retention_window_selects_only_older_unpinned_captures` → `1 passed`
- [x] R3 — When the store's bytes exceed the quota, the planner shall select
  the oldest unpinned captures until the remaining bytes fit under the quota
  and no further, and shall select nothing when the store already fits. · evidence: docs/evidence/2026-12-09/trim-the-capture-store/R3.md
  - Serves: the unbounded store behind the Settings window's growing total.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits` → `1 passed`
- [x] R4 — When `trim` runs, it shall delete the image file, the JSON sidecar
  and the index row of every capture the plan names, leave every other capture
  and its file in place, and return the ids it removed. · evidence: docs/evidence/2026-12-09/trim-the-capture-store/R4.md
  - Serves: a trim that reports what it took, so a notice and the memory-ref sweep can follow it.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids` → `1 passed`
- [x] R5 — When a capture is inserted and the store is over its policy, the
  insert shall trim before it returns, keeping the capture just written, so the
  store never holds a whole capture more than the quota allows. · evidence: docs/evidence/2026-12-09/trim-the-capture-store/R5.md
  - Serves: a cap that only holds if something remembers to run.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::an_insert_trims_what_the_policy_selects` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`. These requirements are Rust, and that gate does run the
shell's library suite (`cargo test --lib`), so each requirement's own command
above is a narrower run of the same suite.

## 4. Out of scope

- Pin/unpin (RFC-0003:134). The planner honours `retention == "pinned"`, but no
  command or control sets it yet; adding one is its own feature, and until then
  every capture is unpinned, which is what the default already says.
- The tray notice when trimming (RFC-0003:133). `trim` returns the ids so the
  next shell change can raise it; nothing shows it in this PRD, and trimming
  silently is a smaller harm than a store that never stops growing. This is a
  promise the RFC makes that stays unbuilt, named here so it is not lost.
- A Settings-window control for the two keys. They are honoured from
  `settings.json` and `set_settings`, which round-trips whatever the UI sends;
  the window has no test runner in this repo, so a control there would arrive
  without a gate.
- Trimming at app start, on a schedule, or when the panel hides — R5 trims at
  the only moment the store changes size.
- The memory store's own size: this is the capture store only.
- Sweeping the memory refs of a trimmed capture: `mark-deleted-capture-refs`
  owns the marker, and the ids `trim` returns are its input, not its
  implementation.

## 5. History

- 2026-12-09 — R5 landed: `CaptureStore` carries the `RetentionPolicy` it trims to
  (`set_policy` / `policy`, defaulting to keep-everything under
  `settings::DEFAULT_QUOTA_BYTES`), `insert` runs the trim after the row lands and before
  it returns, and `trim_locked` takes the capture just written as `keep`, so a cap below
  one capture leaves the newest one in place instead of emptying the store. `Settings`
  grew `retention_policy()` and both capture flows — the hotkey worker and the region
  overlay — hand the store the policy they read, so a quota or window saved in Settings
  bounds the next capture rather than the next launch. The tray notice RFC-0003:133 asks
  for is still unbuilt; the ids `trim` returns are its input.
- 2026-12-09 — R4 landed: `CaptureStore::trim(policy, now_ms)` reads the timeline
  and each record's on-disk image size, asks `plan_trim` what the policy
  selects, then deletes those captures' image, JSON sidecar and index row
  through a statement keyed on the capture id, leaving every capture the plan
  does not name untouched, and returns the plan's ids oldest first. `insert`
  does not call it yet; the policy is still read by no caller, which is R5.
- 2026-12-09 — R3 landed: `plan_trim(records, sizes, policy, now_ms)` takes each
  record's image size and enforces `quota_bytes` after the window pass — the
  oldest unpinned captures go until what is left fits, and no further; a pinned
  capture is never selected but its bytes still count, so a store pinned past
  its quota reports every unpinned capture it can remove instead of claiming to
  fit. R2's test passes one size per record with the quota disabled.
- 2026-12-09 — R2 landed: `RetentionPolicy { window_days, quota_bytes }` and a pure
  `plan_trim(records, policy, now_ms)` that returns the captures older than
  `window_days`, oldest first, never one inside the window and never one whose
  `retention` is `pinned`; `window_days: None` selects nothing. The quota pass is
  R3, so the function documents that it does not enforce `quota_bytes` yet.
- 2026-12-09 — R1 landed: `Settings` carries `retention_days` (absent = `null`) and
  `quota_gb` (absent = 5), with `quota_bytes()` reading the cap as 5 368 709 120
  bytes and a zero/NaN quota normalizing to it; a `settings.json` without the keys
  keeps its other choices.
- 2026-12-09 — PRD written: the 5 GB soft cap in RFC-0003 §4.7 has no code,
  measured against a live store that already holds 39.1 MB across 11 captures
  and reaches back to 2026-09-30.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the five retention and quota guarantees (defaults keep everything under 5 GiB, a window selects only older unpinned captures, the planner trims oldest until the store fits, trim deletes the planned files and reports ids, and an insert trims to the policy while keeping the new capture), ran the command on this Mac and measured `5` against the target `5`.
- 2026-12-19 — measure job: re-ran the command (`5`, target `5`) and audited the visible path (Settings `Local store` row and tray `last_trim` line). All controls were wired, but the row fetched `capture_store_stats` only on mount and after `Delete all…`, so a background capture's trim left the size stale; it now refreshes on window focus, pinned by a red-then-green e2e test in `shell/ui/e2e/store-policy.spec.ts`. Evidence: `docs/evidence/2026-12-19/trim-the-capture-store/northstar.md`.
- 2026-12-19 — review of PR #184: made the focus refresh stable over renders (`useCallback`) and switched the listener from webview DOM `focus` to Tauri's OS-window `tauri://focus` event, with the e2e harness delivering that event; added the UI spec as a sixth northstar leg (target `6`, exact `cargo test -- --exact` legs), and answered the remaining comments in the pull request.
- 2026-12-20 — review of PR #186: the sixth northstar leg now runs the shipping Playwright focus test itself instead of grepping three strings out of the spec, so the number can only count a passing e2e.

- 2026-12-22 — measure job: re-ran the command (`6`, target `6`) and audited the visible path. Saving a tighter cap or a shorter window persisted the settings but left the store over its own cap until the next capture, and the row kept the old count beside the new cap; `set_settings` now trims the store on a policy change and the row re-reads `capture_store_stats` after the write resolves, both pinned by red-then-green tests. Added those two guarantees as northstar legs (target `8`) and re-measured `8`/`8`. Evidence: `docs/evidence/2026-12-22/trim-the-capture-store/northstar.md`.
- 2026-12-23 — review response on PR #220: fenced the northstar command and kept cargo stderr visible on its run legs so a compile error cannot look like a missing test, and restored the 2026-12-15 transcript beside its history bullet.
