/** What `capture_delete_all` reports after sweeping the store. */
export type ClearedStore = {
  removedCaptures: number;
  markedMemory: number;
};

/** Shown when the shell refuses the clear. `clear_local_store` deletes the
 *  captures before sweeping memory refs, so a failure can leave the store
 *  partially cleared — never claim "Nothing was removed". */
export const CLEAR_FAILED_NOTICE =
  "Could not clear the local store. The clear may be incomplete.";

/** Fallback for an older shell that returns no sweep report. */
export const CLEAR_FALLBACK_NOTICE =
  "Local store cleared. Nothing left the machine at any point.";

/** Read the shell's `ClearedStore` payload; older stubs that return nothing
 *  leave the caller on its generic wording rather than inventing counts. */
export function parseClearedStore(raw: unknown): ClearedStore | null {
  if (!raw || typeof raw !== "object") return null;
  const record = raw as Record<string, unknown>;
  const capturesRecord =
    record.captures && typeof record.captures === "object"
      ? (record.captures as Record<string, unknown>)
      : null;
  if (!capturesRecord || typeof record.marked_memory !== "number") return null;
  const captures =
    typeof capturesRecord.removed === "number"
      ? capturesRecord.removed
      : Array.isArray(capturesRecord.capture_ids)
        ? capturesRecord.capture_ids.length
        : null;
  if (captures === null) return null;
  return { removedCaptures: captures, markedMemory: record.marked_memory };
}

/** The notice both delete surfaces print, matching the tray's wording
 *  (`forgotten_label`): how many captures went, how many notes were marked,
 *  and the privacy assurance. */
export function clearedStoreNotice(cleared: ClearedStore): string {
  const captures =
    cleared.removedCaptures === 1 ? "1 capture" : `${cleared.removedCaptures} captures`;
  const notes =
    cleared.markedMemory === 0
      ? "no notes marked"
      : cleared.markedMemory === 1
        ? "1 note marked"
        : `${cleared.markedMemory} notes marked`;
  return `Local store cleared — ${captures} · ${notes}. Nothing left the machine at any point.`;
}

/** Shown when the single-capture delete rejects. `capture_delete` calls the
 *  internal `forget_capture`, which deletes the row before sweeping memory
 *  refs, so a failure can leave the capture gone and its note unmarked — never
 *  claim "Nothing was removed". */
export const CAPTURE_DELETE_FAILED_NOTICE =
  "Could not delete that capture. The delete may be incomplete.";
