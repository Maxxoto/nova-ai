import { useEffect, useState } from "react";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import type { TauriUnlisten } from "../../tauri";

/** What the shell says when it refuses a capture: the switch's own words. */
export type CaptureNoteState = { words: string };

function readNote(raw: unknown): string | null {
  if (typeof raw === "string" && raw.trim()) return raw;
  if (typeof raw !== "object" || raw === null) return null;
  const words = (raw as Record<string, unknown>).words;
  return typeof words === "string" && words.trim() ? words : null;
}

function PauseGlyph() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className="h-[10px] w-[10px]">
      <rect x="7" y="5" width="3.5" height="14" rx="1" fill="currentColor" />
      <rect x="13.5" y="5" width="3.5" height="14" rx="1" fill="currentColor" />
    </svg>
  );
}

/**
 * The one line a refused capture gesture raises (RFC-0017 R2): a paused switch
 * means no bitmap, and this is the sentence that says so instead of a hotkey
 * that silently does nothing. It is read, never answered — the shell hides it
 * on its own — and it draws the shell's words rather than inventing a second
 * spelling of the paused state.
 */
export default function CaptureNote({ preview }: { preview?: string }) {
  const [words, setWords] = useState<string | null>(preview ?? null);

  useEffect(() => {
    if (preview) return;
    let live = true;
    const unlisteners: TauriUnlisten[] = [];
    // The first paint reads the state the refusal wrote before this window
    // existed; every later refusal arrives as an event on the same window.
    invokeTauriAsync("capture_note_state")?.then(
      (raw) => {
        if (live) setWords(readNote(raw));
      },
      () => undefined,
    );
    listenTauri<unknown>("capture:note", (payload) => {
      if (live) setWords(readNote(payload));
    }).then((off) => {
      if (live) unlisteners.push(off);
      else off();
    });
    return () => {
      live = false;
      unlisteners.forEach((off) => off());
    };
  }, [preview]);

  if (!words) return null;

  return (
    <div className="capture-note-shell">
      <div
        role="status"
        aria-live="polite"
        aria-label={words}
        className="panel-surface flex items-center gap-2 rounded-pill border border-border px-3 py-1.5 opacity-90 shadow-e2"
      >
        <span aria-hidden="true" className="flex-none text-muted-foreground">
          <PauseGlyph />
        </span>
        <span className="min-w-0 flex-1 truncate font-ui text-[12px] font-medium leading-[1.35] text-muted-foreground">
          {words}
        </span>
      </div>
    </div>
  );
}
