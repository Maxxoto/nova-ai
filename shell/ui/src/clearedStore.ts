/** What `capture_delete_all` reports after sweeping the store. */
export type ClearedStore = {
  captures: number;
  markedMemory: number;
};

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
  return { captures, markedMemory: record.marked_memory };
}

/** The one sentence both delete surfaces print, matching the tray's wording
 *  (`forgotten_label`): how many captures went and how many notes were marked. */
export function clearedStoreNotice(cleared: ClearedStore): string {
  const captures = cleared.captures === 1 ? "1 capture" : `${cleared.captures} captures`;
  const notes =
    cleared.markedMemory === 0
      ? "no notes marked"
      : cleared.markedMemory === 1
        ? "1 note marked"
        : `${cleared.markedMemory} notes marked`;
  return `Local store cleared — ${captures} · ${notes}.`;
}
