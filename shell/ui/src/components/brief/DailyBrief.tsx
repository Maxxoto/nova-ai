import { useEffect, useState } from "react";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import type { TauriUnlisten } from "../../tauri";

/** The most memory highlights the card draws (`DESIGN.md:513`). The shell
 *  already caps the list; this is the second half of one rule, not a second
 *  rule, and it keeps a hand-written preview honest. */
const MAX_HIGHLIGHTS = 3;

/** One memory the card points at: the store's own id and its one line. */
export type BriefHighlight = { id: string; text: string };

/** One day's card, in the shape the shell builds it: greeting, line,
 *  highlights (`brief::BriefCard`). */
export type BriefCard = {
  greeting: string;
  line: string;
  highlights: BriefHighlight[];
};

function readCard(raw: unknown): BriefCard | null {
  if (typeof raw !== "object" || raw === null) return null;
  const value = raw as Record<string, unknown>;
  const greeting = typeof value.greeting === "string" ? value.greeting.trim() : "";
  const line = typeof value.line === "string" ? value.line.trim() : "";
  if (!greeting && !line) return null;
  const highlights = Array.isArray(value.highlights)
    ? value.highlights
        .filter((row): row is Record<string, unknown> => typeof row === "object" && row !== null)
        .map((row) => ({
          id: typeof row.id === "string" ? row.id.trim() : "",
          text: typeof row.text === "string" ? row.text.trim() : "",
        }))
        .filter((row) => row.text.length > 0)
        .slice(0, MAX_HIGHLIGHTS)
    : [];
  return { greeting, line, highlights };
}

/**
 * The day's brief (F-12, J6, R6 of `daily-brief`): one greeting, one line about
 * yesterday and at most three memory highlights, in the card `DESIGN.md:248-255`
 * draws — the surface, the `{rounded.xl}` corner and the panel's elevation.
 *
 * Nothing is asked for here. The shell opens the window, answers the day from
 * its cache or from the brain, and hands the card over — `brief_state` on
 * mount (the card may already be ready) and `brief:card` for a window that is
 * already open. A card that never arrives leaves the quiet line below, not a
 * blank surface.
 */
export default function DailyBrief({ preview }: { preview?: BriefCard }) {
  const [card, setCard] = useState<BriefCard | null>(preview ?? null);

  useEffect(() => {
    if (preview) return;
    let live = true;
    const unlisteners: TauriUnlisten[] = [];
    invokeTauriAsync("brief_state")?.then(
      (raw) => {
        if (!live) return;
        const next = readCard(raw);
        if (next) setCard(next);
      },
      () => undefined,
    );
    listenTauri<unknown>("brief:card", (payload) => {
      if (!live) return;
      const next = readCard(payload);
      if (next) setCard(next);
    }).then((off) => {
      if (live) unlisteners.push(off);
      else off();
    });
    return () => {
      live = false;
      unlisteners.forEach((off) => off());
    };
  }, [preview]);

  // The window is read, not worked in: one control puts it away, and the
  // shell keeps its own Esc for the same act.
  const close = () => {
    invokeTauriAsync("hide_brief")?.catch(() => undefined);
  };

  return (
    <div className="brief-shell">
      <section
        aria-labelledby="brief-greeting"
        className="panel-surface relative flex flex-col gap-1.5 rounded-xl border border-border p-[18px] shadow-e3"
      >
        <button
          type="button"
          onClick={close}
          aria-label="Put the brief away"
          className="absolute right-2 top-2 flex h-5 w-5 items-center justify-center rounded-sm text-[13px] leading-none text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:ring-offset-2"
        >
          ×
        </button>
        <h2
          id="brief-greeting"
          data-brief="greeting"
          className="pr-6 font-companion text-[15px] font-bold leading-[1.3] text-foreground"
        >
          {card?.greeting ?? "Good morning."}
        </h2>
        <p
          data-brief="line"
          className="font-ui text-[13px] leading-[1.45] text-muted-foreground"
        >
          {card?.line ?? "Reading yesterday…"}
        </p>
        {card && card.highlights.length > 0 ? (
          <ul data-brief="highlights" className="mt-1 flex flex-col gap-1.5">
            {card.highlights.map((highlight) => (
              <li key={highlight.id} className="flex items-baseline gap-2">
                <span className="flex-none font-mono text-[10px] leading-[1.6] text-muted-foreground/80">
                  {highlight.id}
                </span>
                <span className="min-w-0 font-ui text-[12px] leading-[1.45] text-foreground">
                  {highlight.text}
                </span>
              </li>
            ))}
          </ul>
        ) : null}
      </section>
    </div>
  );
}
