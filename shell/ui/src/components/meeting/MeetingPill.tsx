import { useEffect, useState } from "react";
import { FOCUS_RING } from "../settings/primitives";
import { formatElapsed, formatMeetingStopKey } from "../panel/meeting";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import type { TauriUnlisten } from "../../tauri";

/** What the shell says about the running meeting: the meeting's name, when it
 *  started (the clock counts from here), and the one control that ends it. */
export type MeetingPillState = {
  title: string;
  started_ms: number;
  control: string;
  shortcut: string;
};

function asText(raw: unknown, fallback: string): string {
  return typeof raw === "string" && raw.trim() ? raw : fallback;
}

function readPill(raw: unknown): MeetingPillState | null {
  if (typeof raw !== "object" || raw === null) return null;
  const value = raw as Record<string, unknown>;
  const title = asText(value.title, "").trim();
  const started = typeof value.started_ms === "number" && Number.isFinite(value.started_ms) ? value.started_ms : 0;
  if (!title || started <= 0) return null;
  return {
    title,
    started_ms: started,
    control: asText(value.control, "Stop"),
    shortcut: asText(value.shortcut, ""),
  };
}

/** The call's clock, ticking while the pill is on screen. A capture passes a
 *  fixed `now` so the shot shows one moment instead of racing the wall clock. */
function useNow(fixed?: number): number {
  const [now, setNow] = useState(() => fixed ?? Date.now());
  useEffect(() => {
    if (fixed !== undefined) {
      setNow(fixed);
      return;
    }
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [fixed]);
  return now;
}

function StopGlyph() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className="h-[9px] w-[9px]">
      <rect x="5" y="5" width="14" height="14" rx="2" fill="currentColor" />
    </svg>
  );
}

/**
 * The indicator a recording puts on screen (R2 of `notice-a-meeting`): the
 * meeting's own title, how long it has run, and **Stop**. It floats above every
 * window and never takes the keyboard — it is read, not typed into — and the
 * first click on Stop still lands, so ending a call is one click and no
 * window switch. The state comes from the shell; the clock ticks here between
 * the shell's own updates.
 */
export default function MeetingPill({
  preview,
  now,
}: {
  preview?: MeetingPillState;
  now?: number;
}) {
  const [pill, setPill] = useState<MeetingPillState | null>(preview ?? null);
  const clock = useNow(preview ? now : undefined);

  useEffect(() => {
    if (preview) return;
    let live = true;
    const unlisteners: TauriUnlisten[] = [];
    invokeTauriAsync("meeting_indicator_state")?.then(
      (raw) => {
        if (live) setPill(readPill(raw));
      },
      () => undefined,
    );
    listenTauri<unknown>("meeting:pill", (payload) => {
      if (live) setPill(readPill(payload));
    }).then((off) => {
      if (live) unlisteners.push(off);
      else off();
    });
    return () => {
      live = false;
      unlisteners.forEach((off) => off());
    };
  }, [preview]);

  if (!pill) return null;

  const elapsed = formatElapsed(Math.max(0, Math.floor((clock - pill.started_ms) / 1000)));
  /* The shell reports a Tauri accelerator (`Alt+Shift+D`); the pill prints the
     keys a Mac user reads (`⌥⇧D`), or the default when the shell reports none. */
  const shortcut = formatMeetingStopKey(pill.shortcut);

  const stop = () => {
    // The shell stops the meeting, files its note and hides this window: the
    // view says nothing about an outcome it does not read.
    invokeTauriAsync("meeting_indicator_stop")?.catch(() => undefined);
    setPill(null);
  };

  return (
    <div className="meeting-indicator-shell">
      <div
        role="status"
        aria-live="polite"
        aria-label={`Recording ${pill.title}`}
        className="panel-surface flex items-center gap-2.5 rounded-pill border border-border px-3 py-2 shadow-e2"
      >
        <span aria-hidden="true" className="h-[7px] w-[7px] flex-none rounded-full bg-[hsl(var(--danger))] panel-meeting-dot" />
        <span
          title={pill.title}
          className="min-w-0 flex-1 truncate font-ui text-[12px] font-semibold leading-[1.35] text-foreground"
        >
          {pill.title}
        </span>
        <span className="flex-none font-mono text-[11px] leading-[1.35] text-muted-foreground">{elapsed}</span>
        <button
          type="button"
          onClick={stop}
          title={`${pill.control} recording · ${shortcut}`}
          aria-label={`${pill.control} recording · ${shortcut}`}
          className={`panel-meeting-stop ${FOCUS_RING}`}
        >
          <StopGlyph />
          <span>{pill.control}</span>
          <kbd>{shortcut}</kbd>
        </button>
      </div>
    </div>
  );
}
