import type { CaptureScope, ContextRowInfo } from "./types";

export const SCOPE_LABELS: Record<CaptureScope, string> = {
  region: "Region",
  window: "Window",
  screen: "Whole screen",
};

/** The row's glyph: the capture frame, or — for live context — the same frame
    with a dot that says what is held keeps moving (R6 of live-companion). */
function Glyph({ live }: { live: boolean }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      aria-hidden="true"
    >
      <path d="M4 8V5h3M20 8V5h-3M4 16v3h3M20 16v3h-3" />
      {live ? <circle cx="12" cy="12" r="2.2" fill="currentColor" stroke="none" /> : null}
    </svg>
  );
}

type CaptureRowProps = { scope: CaptureScope; width: number; height: number };
type LiveRowProps = { live: ContextRowInfo };

/** What the answer was read from. An aimed capture names its scope and pixel
    size; an answer read from the live buffer names the window and the seconds
    of it that were used, and marks the row as live instead (`R6 of
    docs/prd/live-companion.md`). */
export default function ContextRow(props: CaptureRowProps | LiveRowProps) {
  if ("live" in props) {
    return (
      <div className="ctx is-live">
        <Glyph live />
        <span className="ctx-label">{props.live.label}</span>
        <span className="ctx-dim">live</span>
      </div>
    );
  }
  return (
    <div className="ctx">
      <Glyph live={false} />
      <span className="ctx-label">Context · {SCOPE_LABELS[props.scope]}</span>
      <span className="ctx-dim">
        {props.width} × {props.height} px
      </span>
    </div>
  );
}
