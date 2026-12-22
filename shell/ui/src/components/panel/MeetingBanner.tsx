import { useEffect, useState } from "react";
import { FOCUS_RING } from "../settings/primitives";
import { formatElapsed, MEETING_STOP_KEY, meetingElapsedSeconds } from "./meeting";
import type { MeetingState } from "./meeting";

/** The call's clock, ticking while the panel is open. A capture passes a fixed
 *  `now` so the screenshot shows one moment instead of racing the wall clock. */
function useMeetingNow(active: boolean, fixed?: number): number {
  const [now, setNow] = useState(() => fixed ?? Date.now());
  useEffect(() => {
    if (fixed !== undefined) {
      setNow(fixed);
      return;
    }
    if (!active) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [active, fixed]);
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
 * The band the panel carries while a meeting records (R9): the line the tray
 * says — "Recording — Meet with Andi" — the time the call has run, and the
 * shortcut that stops it. It renders nothing when nothing is recording, so the
 * panel a person uses for an ordinary ask is unchanged.
 */
export default function MeetingBanner({
  meeting,
  now,
  onStop,
}: {
  meeting: MeetingState;
  now?: number;
  onStop?: () => void;
}) {
  const clock = useMeetingNow(meeting.active, now);
  if (!meeting.active) return null;

  const elapsed = formatElapsed(meetingElapsedSeconds(meeting, clock));
  const stopKey = meeting.shortcut || MEETING_STOP_KEY;

  return (
    <div
      role="status"
      aria-live="polite"
      className="flex items-center gap-2.5 border-b border-border bg-primary-soft px-3.5 py-2"
    >
      <span
        aria-hidden="true"
        className="h-[7px] w-[7px] flex-none rounded-full bg-[hsl(var(--danger))] panel-meeting-dot"
      />
      <span className="flex min-w-0 flex-col">
        <span className="truncate font-ui text-[12px] font-semibold leading-[1.35] text-foreground">
          {meeting.label}
        </span>
        {meeting.sources ? (
          <span className="font-ui text-[11px] leading-[1.3] text-muted-foreground">
            {meeting.sources}
          </span>
        ) : null}
      </span>
      <span className="flex-none font-mono text-[11px] leading-[1.35] text-muted-foreground">{elapsed}</span>
      <span className="min-w-2 flex-1" />
      <button
        type="button"
        onClick={onStop}
        title={`Stop recording · ${stopKey}`}
        aria-label={`Stop recording · ${stopKey}`}
        className={`panel-meeting-stop ${FOCUS_RING}`}
      >
        <StopGlyph />
        <span>Stop</span>
        <kbd>{stopKey}</kbd>
      </button>
    </div>
  );
}
