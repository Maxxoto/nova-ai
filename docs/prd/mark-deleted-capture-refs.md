---
feature: mark-deleted-capture-refs
branch: feat/mark-deleted-capture-refs
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: shell
order: 50
depends: []
---

# Mark the memory refs of a deleted capture

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 4/4 requirements ticked, merged in [#30](https://github.com/Maxxoto/nova-ai/pull/30); evidence in [`docs/evidence/2026-12-09/mark-deleted-capture-refs/`](../evidence/2026-12-09/mark-deleted-capture-refs/)
- **Refs:** `shell/src-tauri/src/capture_store.rs:310-341` (what a delete touches),
  `:577-590` (`capture_delete_all`) · `shell/src-tauri/src/memory.rs:47`
  (`source_refs`), `:308` (index join), `:552` (whitespace parse), `:640-650`
  (refs served back) · `src/app/interfaces/sidecar/server.py:548-555` (refs in the
  prompt) · `shell/ui/src/components/settings/MemorySection.tsx:52` (refs in the
  panel) · `shell/ui/src/components/timeline/TimelineView.tsx:332-345` (the delete
  notice) · RFC-0003 §4.7 lines 135-136 · RFC-0009 §4.5 lines 101-102

## 1. Problem

Both RFCs promise the same thing when captures are deleted:

> All deletes hard-delete image + index row + cascade to memory citations
> (RFC-0006 marks dangling refs as `[deleted capture]`). — RFC-0003:135-136

> "delete all captures" also sweeps memory `source_refs` to `[deleted capture]`
> — RFC-0009:101-102

Nothing implements it. `delete_where` collects paths, removes the PNG and its JSON
sidecar, deletes the index rows, and returns a count:

```rust
for rel in &paths {
    let _ = fs::remove_file(self.root.join(rel).with_extension("json"));  // :330
    let _ = fs::remove_file(self.root.join(rel));                         // :331
}
let removed = conn.execute("DELETE FROM captures", [])?;                  // :337
```

It never queries `source_refs`, and the literal it is supposed to write appears in
no code path at all:

```
$ grep -rn "deleted.capture" --include=*.rs --include=*.py --include=*.ts --include=*.tsx shell/ src/ | wc -l
       0
```

The memory store keeps every capture id that was attached to an entry
(`supervisor.rs:380` writes the ask's `capture_ids`; `memory.rs:308` joins them into
the index row), so after a delete the entry still names a capture that no longer
exists. Reproduced against the live tree with a scratch test that inserts a capture
and a memory note citing it, then clears the store:

```
$ cd shell/src-tauri && cargo test --test repro_deleted_capture_ref -- --nocapture
captures removed: 1
capture lookup after delete: None
memory hit mem_2Q3KBDA0010000000000000000 source_refs=["cap_01M9BHSNPG0EZSN43C59ZD8BTB"]
memory still cites the deleted capture: true
memory marks the ref as [deleted capture]: false
test result: FAILED. 0 passed; 1 failed
```

Three surfaces then show the dead id as if it were live:

1. **The prompt.** `server.py:548-555` prints `(captures: cap_01M9…)` next to the
   memory and tells the model "cite captures as [cap_id]". The model cites a capture
   the user deleted; `_valid_citations` (`server.py:625`) only knows the current
   ask's capture ids, so the citation is stripped as bogus and the memory's
   provenance disappears from the answer with no explanation.
2. **The settings panel.** `MemorySection.tsx:52` prints `source_refs[0]` under the
   note, so the user who just purged their captures still reads one on screen.
3. **The notice.** `TimelineView.tsx:332-345` says "Local store cleared. Nothing
   left the machine at any point." while the note that quoted the capture stays
   behind, still labelled with it.

**Cost:** the user clears their captures for privacy, is told it is done, and the
trail is not cleared — the note derived from the capture survives and still points at
it. A citation to a deleted capture is also the one case where the product's "cite
what you used" promise is provably wrong.

## 2. Solution

Make the delete sweep memory: the store reports the capture ids it removed, and each
memory entry whose `source_refs` names one of them is rewritten with that ref
replaced by a `[deleted-capture]` marker, through `MemoryStore::write` so the
Markdown file, the index row and the digest all read the same thing. The note itself
stays — a fact the user saved is still theirs — only its pointer changes from "this
capture" to "that capture is gone".

The marker is hyphenated on purpose. RFC-0003 writes it as `[deleted capture]`, but
`source_refs` is space-joined into the index (`memory.rs:308`) and split back on
whitespace (`:552`), so a literal space would come back as two refs, `[deleted` and
`capture]`, and the next search would serve half a marker. One token round-trips both
the front-matter (`join(", ")` / `split(',')`) and the index.

| Rejected | Reason |
| --- | --- |
| Delete the memory notes too | The note is the user's saved fact, not the capture; RFC-0009 asks for a swept ref, not a lost fact |
| Store `[deleted capture]` and teach the parser to keep bracketed refs | Rewrites the serialization of every ref on disk to preserve a space nobody displays, and legacy rows would still split |
| Drop the ref from `source_refs` entirely | Then a note that came from a capture is indistinguishable from one typed by hand, and a later "why do you know this?" has no answer |
| Verify the ref at read time instead of rewriting it | Every `memory.search`, digest and panel read would have to open the capture index; the delete already knows what it removed |
| Sweep only on `capture_delete_all` and leave `delete_day` alone | Both go through `delete_where`; a future delete-day command would silently reintroduce the orphan |

## Northstar

- **Metric:** Count of the feature's five guarantees that hold: a deleted capture's ref is replaced by `[deleted-capture]` while the note body and other refs stay, the marker survives a reopen from Markdown, delete reports every removed capture id, clearing the local store sweeps memory refs in the same pass, and the clearing UI reports the swept counts and refreshes the Memory list, including after a partial failure (the Playwright spec `shell/ui/tests/deleted-capture-refs.spec.ts`)
- **Command:** `out=$(cd shell/src-tauri && cargo test --lib -- --exact memory::tests::deleting_a_capture_marks_its_ref memory::tests::a_marked_ref_survives_reopen capture_store::tests::delete_all_reports_the_ids_it_removed capture_store::tests::clearing_the_store_marks_memory_refs 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; if pnpm --dir shell/ui exec playwright test tests/deleted-capture-refs.spec.ts >/dev/null 2>&1; then ui=1; else ui=0; fi; n=$((n + ui)); echo "$n"; test "$st" -eq 0 && test "$n" -eq 5` → one number on stdout, exit 0 only at the target
- **Target:** 5
- **Last measured:** 5 — 2027-01-02

## 3. Requirements

- [x] R1 — When a capture is deleted, every memory entry whose `source_refs` names it
  shall have that ref replaced by `[deleted-capture]`, leaving the note body and its
  other refs unchanged.
  - Serves: the memory note that keeps pointing at a capture the user deleted.
  - Gate: `cd shell/src-tauri && cargo test --lib memory::tests::deleting_a_capture_marks_its_ref` → `1 passed`
  - evidence: docs/evidence/2026-12-09/mark-deleted-capture-refs/R1.md
- [x] R2 — When that rewrite happens, the entry shall be written through the store, so
  the Markdown file, the rebuilt index and `memory.search` all serve the marker after
  a reopen, not only the copy held in memory.
  - Serves: a marker that exists only until the next restart.
  - Gate: `cd shell/src-tauri && cargo test --lib memory::tests::a_marked_ref_survives_reopen` → `1 passed`
  - evidence: docs/evidence/2026-12-09/mark-deleted-capture-refs/R2.md
- [x] R3 — When the capture store deletes rows, it shall return the capture ids it
  removed alongside the count, so the sweep never has to infer an id from a file path.
  - Serves: a sweep that cannot know what it is sweeping.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::delete_all_reports_the_ids_it_removed` → `1 passed`
  - evidence: docs/evidence/2026-12-09/mark-deleted-capture-refs/R3.md
- [x] R4 — When the local store is cleared from the timeline or the settings window,
  the shell command shall delete the captures and mark their refs in one pass, so the
  notice the user reads is true.
  - Serves: "Local store cleared" printed while the memory note still cites the capture.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::clearing_the_store_marks_memory_refs` → `1 passed`
  - evidence: docs/evidence/2026-12-09/mark-deleted-capture-refs/R4.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`. These requirements touch the Rust shell, which that gate does not
build, so each names its own `cargo test` command above as well.

## 4. Out of scope

- Quota, LRU trim and the opt-in auto-delete window (RFC-0003 §4.7) — this PRD only
  fixes what a delete does, not when one happens.
- Pin/unpin, and a per-capture delete control — no command or UI exists today.
- Sweeping entries orphaned by deletes that already happened; they stay as they are
  until a later delete sweeps again. A read-time check would make every search pay for
  it.
- Editing bodies: only `source_refs` is a citation, and a note that mentions a capture
  in its text keeps that text.
- The digest, the panel and the prompt need no change: they already print whatever
  `source_refs` holds, so the marker reaches them once the store carries it.

## 5. History

- 2026-12-09 — PRD written after reproducing the orphaned `cap_` ref with a failing
  cargo test and finding zero occurrences of the promised marker in the tree.
- 2026-12-09 — R1 built: `MemoryStore::mark_deleted_captures` rewrites a deleted capture's
  refs to `[deleted-capture]` and writes the entry back through the store. The delete path
  does not call it yet — R3 reports the removed ids and R4 wires the sweep.
- 2026-12-09 — R2 built: the marker did not survive a reopen. `from_markdown` parsed the
  front-matter list with `trim_matches(['[', ']'])`, which ate the brackets of a ref that is
  itself bracketed, so a rebuilt index served `[deleted-capture` — or a bare
  `deleted-capture` when it was the only ref. It now strips exactly one outer pair, and the
  test rebuilds from the files and reads the marker back through `lookup` and `search`.
- 2026-12-09 — R3 built: `delete_all` / `delete_day` return `DeletedCaptures`
  (`capture_ids` + `removed`) instead of a bare count, taken from the same locked statement
  that deletes the rows, so R4's sweep is handed the ids instead of parsing them out of a
  file path. `tests/capture_store.rs` was updated to the new type and its `capture()` helper
  given the `selection` field it had been missing since the selection column landed.
- 2026-12-09 — R4: `clear_local_store` joins the delete to the sweep and
  `capture_delete_all` calls it, so the timeline and the settings window clear the
  store in one pass and the notice they print is true.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the four memory-ref sweep guarantees, ran the command on this Mac and measured `4` against the target `4`.
- 2026-12-19 — measure job: measured `4` again; at target, refined the clear-store path so
  `capture_delete_all` reports its `ClearedStore`, both windows say how many captures went
  and how many notes were marked (or that the clear failed), and the Settings Memory list
  refreshes in place instead of keeping the deleted capture's id on screen.
- 2026-12-22 — measure job: measured `4` again; at target, made the Timeline re-read the
  store after a failed clear so captures already deleted before the memory sweep failed
  cannot stay on screen as live rows, test-first (`5 passed`).
- 2026-12-27 — measure job: measured `4` again; at target, made Settings re-read the
  Memory list after a failed clear too, so notes already marked before the sweep failed
  cannot stay on screen with their old capture refs, test-first (`6 passed`).
- 2026-12-27 — northstar metric grew from four guarantees to five by counting the
  Playwright UI spec as the fifth guarantee; the 2026-12-27 evidence keeps its original
  4/4 record with an addendum for the 5/5 re-measurement.
- 2026-12-30 — measure job: measured `5` again; at target, made a failed single-capture
  delete from the viewer close the dialog, re-read the store and say the delete may be
  incomplete instead of claiming nothing was removed, test-first (`9 passed`).
- 2027-01-02 — measure job: measured `5` again; at target, made a failed Archive/Restore
  from the Settings Memory list clear its busy state and say the note is unchanged
  instead of leaving the button disabled forever with no feedback, test-first (`10 passed`).
