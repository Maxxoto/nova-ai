import { FOCUS_RING } from "../settings/primitives";
import { invokeTauriAsync } from "../../tauri";
import CloudIndicator from "./CloudIndicator";
import { PAUSED_CHIP } from "./paused";
import Orb from "./Orb";
import type { LiveSessionState, NetState, PanelState } from "./types";

const LABELS: Record<PanelState, string> = {
  idle: "Ruoxi",
  ask: "Ready",
  listening: "Listening",
  transcribing: "Transcribing",
  thinking: "Thinking",
  speaking: "Speaking",
  streaming: "Writing",
  complete: "Complete",
  aborted: "Stopped",
  error: "Error",
  degraded: "Resting",
};

function PauseGlyph() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className="h-[9px] w-[9px]">
      <rect x="7" y="5" width="3.5" height="14" rx="1" fill="currentColor" />
      <rect x="13.5" y="5" width="3.5" height="14" rx="1" fill="currentColor" />
    </svg>
  );
}

function LiveGlyph() {
  return (
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true" className="h-3 w-3">
      <path d="M2.5 8v0M5.5 5v6M8.5 3v10M11.5 5v6M14.5 8v0" />
    </svg>
  );
}

export default function PanelHeader({
  state,
  net,
  inflight,
  paused = false,
  onCollapse,
  liveState = "idle",
  livePhase = "listening",
  onLiveStart,
}: {
  state: PanelState;
  net: NetState;
  inflight?: boolean;
  paused?: boolean;
  onCollapse?: () => void;
  liveState?: LiveSessionState;
  livePhase?: "listening" | "thinking" | "speaking";
  onLiveStart?: () => void;
}) {
  const liveWord =
    liveState === "live"
      ? livePhase === "thinking"
        ? "Thinking"
        : livePhase === "speaking"
          ? "Speaking"
          : "Listening"
      : null;
  return (
    <header
    data-tauri-drag-region="deep"
    onMouseDown={(e) => {
      if (e.target === e.currentTarget) invokeTauriAsync("begin_panel_drag")?.catch(() => undefined);
    }}
    onDoubleClick={(e) => {
      if (e.target === e.currentTarget) onCollapse?.();
    }}
    className="flex cursor-default items-center gap-2.5 border-b border-border px-3.5 py-2.5"
  >
      <Orb state={state} size={22} />
      <span className="min-w-0 truncate font-ui text-[13px] font-semibold text-foreground">{LABELS[state]}</span>
      {onLiveStart ? (
        liveState === "connecting" ? (
          <span className="panel-live-pill is-connecting" data-live-pill="connecting">
            <span className="live-dot" aria-hidden="true" />
            Connecting
          </span>
        ) : liveWord ? (
          <span
            className={`panel-live-pill is-live${livePhase === "speaking" ? " is-speaking" : livePhase === "thinking" ? " is-thinking" : ""}`}
            data-live-pill={livePhase}
          >
            <span className="live-dot" aria-hidden="true" />
            {liveWord}
          </span>
        ) : (
          <button
            type="button"
            onClick={onLiveStart}
            aria-label="Start live conversation"
            title="Start live conversation"
            className={`panel-live-pill is-idle ${FOCUS_RING}`}
          >
            <LiveGlyph />
            Live
          </button>
        )
      ) : null}
      {paused ? (
        <span
          role="status"
          data-captures-paused="true"
          className="panel-paused-chip inline-flex flex-none items-center gap-1 rounded-pill border border-border bg-card px-1.5 py-0.5 font-ui text-[10px] font-medium leading-[1.3] text-muted-foreground"
        >
          <PauseGlyph />
          <span>{PAUSED_CHIP}</span>
        </span>
      ) : null}
      <span className="min-w-2 flex-1" />
      <CloudIndicator net={net} inflight={inflight} />
      {onCollapse ? (
        <button
          type="button"
          onClick={onCollapse}
          aria-label="Collapse to mini"
          title="Collapse to mini"
          className={`inline-flex h-[26px] flex-none items-center justify-center rounded px-2.5 text-body transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-muted hover:text-foreground ${FOCUS_RING}`}
        >
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={2}
            strokeLinecap="round"
            className="h-[15px] w-[15px]"
            aria-hidden="true"
          >
            <path d="M6 12h12" />
          </svg>
        </button>
      ) : null}
      <kbd
        aria-label="Press Escape to dismiss"
        className="rounded-[5px] border border-border-strong border-b-2 bg-card px-1.5 py-0.5 font-mono text-[11px] leading-4 text-muted-foreground"
      >
        Esc
      </kbd>
    </header>
  );
}
