---
feature: forget-a-day-of-captures
branch: feat/forget-a-day-of-captures
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: shell
order: 85
depends: []
---

# Forget the day the timeline shows

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-09) — 5/5 requirements ticked, merged in [#51](https://github.com/Maxxoto/nova-ai/pull/51); evidence in [`docs/evidence/2026-12-10/forget-a-day-of-captures/`](../evidence/2026-12-10/forget-a-day-of-captures/)
- **Refs:** RFC-0003 §4.7 (`docs/rfc/RFC-0003-screen-capture.md:32`, `:134`) ·
  `shell/src-tauri/src/capture_store.rs:360` · `shell/src-tauri/src/capture_store.rs:650` ·
  `shell/ui/src/components/timeline/format.ts:84` · `shell/src-tauri/src/tray.rs:105`

## 1. Problem

RFC-0003 names delete-day as one of the retention controls a person has: "Bounded,
user-controlled retention with delete-all/delete-day/pause"
(`docs/rfc/RFC-0003-screen-capture.md:32`) and "User controls: delete-all, delete-day, pause
captures (tray), pin/unpin" (`:134`). Today only delete-all reaches a person. The store
already carries `pub fn delete_day(&self, day: &str)` at
`shell/src-tauri/src/capture_store.rs:360`, but its only caller is a unit test
(`shell/src-tauri/tests/capture_store.rs:139`); no Tauri command exposes it
(`shell/src-tauri/src/lib.rs:115` registers `capture_store::capture_delete_all` and nothing
for a day, and `docs/SYSTEM_FLOW.md:140` lists the same command set), the tray has no delete
item at all (`shell/src-tauri/src/tray.rs:105-170`), and the timeline's only delete is the
"Delete everything" section. A person who showed a bank statement or a colleague's screen for
an afternoon can only make it go away by deleting every capture they own.

The bigger cost is that the obvious way to add it deletes the wrong rows. The index keys each
row on a **UTC** day — `fn day_string(ts_ms: u64)` at
`shell/src-tauri/src/capture_store.rs:650-666` starts from `ts_ms / 86_400_000` — while the
timeline groups and labels rows by the **local** day (`localDayKey` at
`shell/ui/src/components/timeline/format.ts:84-87` reads the local `Date`). In Jakarta
(UTC+7) every capture taken between 00:00 and 06:59 local is stored under the previous UTC
day while the timeline shows it under today. So `delete_day(<today as the person sees it>)`
would remove yesterday's evening rows and leave this morning's captures — the sensitive
window — on disk, and report success. That is a privacy control that lies.

## 2. Solution

A day means the local calendar day its timestamps fall in. One pure function maps an instant
plus the machine's UTC offset to the day key and the half-open millisecond range that day
covers; forgetting a day selects the captures whose `ts` falls in that range, so the delete
acts on exactly the rows the timeline put in that group. Deleting is one pass in the shape
`clear_local_store` already uses — image, sidecar and index row go, and every memory entry
whose `source_refs` named one of them is rewritten to `[deleted-capture]` in the same call —
and it returns what it removed beside how many notes it marked. The control is one tray line
per RFC-0003's own wording, titled with today's count so the click states what it takes, and
the tooltip says what went.

| Rejected | Reason |
| --- | --- |
| Delete by the stored UTC `day` column | In UTC+7 (and every offset east of it) that is the wrong day: it removes yesterday's rows and leaves the first seven hours of today, which is the defect in §1 |
| Migrate `day` to local and keep `day = ?` | Rewrites every existing row and the `captures/YYYY/MM/DD` path partition a delete already walks; the index already carries `ts`, which is enough to select a local day with no migration |
| Ask the UI for the day's start and end and pass them in | The tray has no webview, and RFC-0003 `:134` puts delete-day in the tray — the shell itself has to be able to answer "today" |
| A confirmation dialog before the delete | No dialog plugin in the crate, and a run does not add dependencies; the count in the item's title is the confirmation, and an empty day cannot be clicked |
| Add `chrono` for local time | `libc` is already a macOS dependency (`shell/src-tauri/Cargo.toml:37`); one `localtime_r` call answers the offset and the range arithmetic stays pure and unit-testable |
| Put the button in the timeline window | The right long-term home, but it needs a UI build and a typed-confirmation row; the tray is where the RFC put it, and it ships without either |

## Northstar

- **Metric:** Count of the feature's six guarantees that hold: a local day is the half-open range its timestamps fall in, forgetting a local day removes only that day's captures and spares the ones beside it, the count a tray line prints is the same selection the delete removes, forgetting a day marks its memory refs, the tray line names today's count and disables an empty day, and a forget reads back the empty day and says what went
- **Command:** `out=$(cd shell/src-tauri && cargo test --lib -- --exact capture_store::tests::a_local_day_is_the_range_its_timestamps_fall_in capture_store::tests::forgetting_a_local_day_spares_the_one_beside_it capture_store::tests::counting_a_local_day_sees_the_same_rows_it_forgets capture_store::tests::forgetting_a_day_marks_its_memory_refs tray::tests::the_forget_line_names_the_count tray::tests::a_forget_reads_back_in_words 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 6` → one number on stdout, exit 0 only at the target
- **Target:** 6
- **Last measured:** 6 — 2026-12-23

## 3. Requirements

- [x] R1 — For a given instant and the machine's UTC offset, the shell shall answer the local
  day key and the half-open millisecond range that day covers, so a day is selected from the
  timestamps it holds and never from the UTC `day` column.
  · evidence: docs/evidence/2026-12-10/forget-a-day-of-captures/R1.md
  - Serves: a Jakarta capture saved at 01:00 local sitting under yesterday's UTC day while
    the timeline shows it under today.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::a_local_day_is_the_range_its_timestamps_fall_in` → `1 passed`
- [x] R2 — When the shell forgets a local day, it shall delete exactly the captures whose
  `ts` falls inside that range — image, sidecar and index row — and leave every capture
  outside the range, pinned or not, untouched.
  · evidence: docs/evidence/2026-12-10/forget-a-day-of-captures/R2.md
  - Serves: `delete_day`, which exists with a UTC key and no caller that can be trusted.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::forgetting_a_local_day_spares_the_one_beside_it` → `1 passed`
- [x] R3 — When a day is forgotten, every memory entry whose `source_refs` named one of its
  captures shall have that ref replaced by `[deleted-capture]` in the same pass, and the call
  shall return what it removed beside how many notes it marked, so the count a surface prints
  is true.
  · evidence: docs/evidence/2026-12-10/forget-a-day-of-captures/R3.md
  - Serves: a note that keeps citing a capture the person just forgot.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::forgetting_a_day_marks_its_memory_refs` → `1 passed`
- [x] R4 — The tray shall carry one line for this, `Forget Today's 7 Captures`, whose title
  names today's count, and the line shall be enabled only while today holds at least one
  capture, so a click states what it removes and an empty day cannot be forgotten.
  · evidence: docs/evidence/2026-12-10/forget-a-day-of-captures/R4.md
  - Serves: a tray with no delete-day control, and a delete that would have to guess what it
    takes.
  - Gate: `cd shell/src-tauri && cargo test --lib tray::tests::the_forget_line_names_the_count` → `1 passed`
- [x] R5 — When that line is clicked, the tray shall read the day back as empty and its
  tooltip shall say what went — `Ruoxi — forgot 7 captures · 2 notes marked` — so the result
  of the click is visible rather than assumed.
  · evidence: docs/evidence/2026-12-10/forget-a-day-of-captures/R5.md
  - Serves: a destructive click with no feedback, which is indistinguishable from a click
    that did nothing.
  - Gate: `cd shell/src-tauri && cargo test --lib tray::tests::a_forget_reads_back_in_words` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness).
These requirements are Rust-only, so the crate's suite (`rust: <n> passed`) is the build they
are developed against.

## 4. Out of scope

- Deleting a single capture from the timeline — a different control with a different
  confirmation.
- A per-day "Forget this day" button inside the timeline window; the tray carries the control
  this PRD adds, per RFC-0003 `:134`.
- Changing what the `day` column means, or the `captures/YYYY/MM/DD` path partition: they stay
  UTC, and the delete selects by timestamp instead. A later PRD may align the column itself.
- Making a manual delete honour a pin: `delete_all` and `delete_day` take pinned captures
  today, and this PRD leaves that rule as it is.
- The retention window (`retention_days`) and store cap (`quota_gb`) controls, which the
  Settings window does not offer and a separate PRD owns.
- Export or backup of the store.

## 5. History

- 2026-12-09 — PRD written.
- 2026-12-10 — R1 landed: `local_day` answers the local day key and its half-open range from
  an instant and an offset, with `day_string` factored onto the same civil-date arithmetic.
- 2026-12-10 — R2 landed: `delete_local_day` takes exactly the captures whose `ts` falls in the
  day's half-open range — image, sidecar, index row and thumbnail — and leaves the pinned and
  unpinned captures outside it alone; the file pass and the thumbnail sweep are shared with
  `delete_all` / `delete_day` so the three cannot drift.
- 2026-12-10 — R3 landed: `forget_local_day` pairs the day's delete with the memory sweep
  `clear_local_store` already ran for the whole store, and returns the removed ids beside how many
  notes it marked, so a surface can print both counts.
- 2026-12-10 — R4 landed: the tray carries `Forget Today's N Captures`, counted from the same
  half-open range the delete selects and refreshed by both insert routes, disabled as
  `No Captures Today` while the day holds nothing; `local_utc_offset_secs` reads the machine's
offset once through `localtime_r`, so `local_day` stays pure arithmetic.
- 2026-12-10 — R5 landed: a click on that line forgets the local day, writes what went on the
tooltip (`Ruoxi — forgot 7 captures · 2 notes marked`, from `forget_local_day`'s own report) and
re-reads the line from the store, so the day it just emptied reads `No Captures Today` and can no
longer be pressed.
- 2026-12-09 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the six local-day forgetting guarantees, ran the command on this Mac and measured `6` against the target `6`.
- 2026-12-20 — measure job: re-ran the six-guarantee command and measured `6` against the
  target `6`; the tray line now refreshes after the timeline/Settings "Delete all" and the
  viewer's single-capture delete, so its count cannot outlive the rows it offers.
- 2026-12-23 — measure job: re-ran the six-guarantee command and measured `6` against the
  target `6`; the tray line now also refreshes at the local midnight rollover, so a tray
  left running overnight stops naming yesterday's count and enabled state.
