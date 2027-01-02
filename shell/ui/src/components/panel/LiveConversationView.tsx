import { useEffect, useRef } from "react";
import { FOCUS_RING } from "../settings/primitives";
import { renderInline } from "./AnswerStream";
import LiveVoiceWave from "./LiveVoiceWave";
import type { LiveSessionState } from "./types";

export type LivePhase = "listening" | "thinking" | "speaking";

export type LiveTurn = {
  id: string;
  role: "user" | "assistant";
  text: string;
  at?: number;
  citations?: string[];
};

function clockLabel(at?: number): string {
  if (typeof at !== "number" || !Number.isFinite(at)) return "";
  const date = new Date(at);
  return [date.getHours(), date.getMinutes(), date.getSeconds()]
    .map((part) => String(part).padStart(2, "0"))
    .join(":");
}

function MicGlyph() {
  return (
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true" className="h-3.5 w-3.5">
      <rect x="6" y="2" width="4" height="7" rx="2" />
      <path d="M4 8a4 4 0 0 0 8 0M8 12v2" />
    </svg>
  );
}

function TurnRow({ turn }: { turn: LiveTurn }) {
  const who = turn.role === "user" ? "You" : "Ruoxi";
  const clock = clockLabel(turn.at);
  return (
    <div className={`live-turn ${turn.role}`} data-live-turn={turn.role}>
      <div className="live-turn-who">
        <span className={`live-turn-dot${turn.role === "assistant" ? " agent" : ""}`} aria-hidden="true" />
        {who}
        {clock ? ` · ${clock}` : ""}
      </div>
      <p className="live-turn-text">{renderInline(turn.text)}</p>
    </div>
  );
}

function Stage({
  liveState,
  phase,
  micLevel,
  muted,
  onLiveStop,
}: {
  liveState: LiveSessionState;
  phase: LivePhase;
  micLevel: number;
  muted: boolean;
  onLiveStop?: () => void;
}) {
  const connecting = liveState === "connecting";
  const word = connecting
    ? "Connecting."
    : phase === "thinking"
      ? "Thinking."
      : phase === "speaking"
        ? "Speaking."
        : "Listening.";
  const sub = connecting
    ? "checking the connection and voice"
    : phase === "thinking"
      ? "searching memory and the last capture…"
      : phase === "speaking"
        ? "speak to interrupt"
        : muted
          ? "microphone muted"
          : "speak naturally";
  const step = connecting
    ? "checking the connection and voice"
    : phase === "thinking"
      ? "searching memory and the last capture…"
      : phase === "speaking"
        ? "barge in by speaking"
        : "heard on this Mac · no cloud speech service";
  return (
    <div
      className={`live-stage${phase === "thinking" && !connecting ? " thinking" : ""}${phase === "speaking" && !connecting ? " speaking" : ""}`}
      data-live-stage
      data-live-phase={connecting ? "connecting" : phase}
    >
      <LiveVoiceWave
        bars={9}
        level={connecting ? 0.3 : phase === "thinking" ? 0.25 : micLevel}
        active={!connecting && phase !== "thinking" && !muted}
        tone={connecting || phase === "thinking" ? "thinking" : phase === "speaking" ? "speaking" : "mic"}
      />
      <div className="live-state-line">
        {!connecting && phase === "thinking" ? (
          <span className="thinking-dots" aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
        ) : null}
        <span role="status" aria-live="polite" className="live-state-word">
          {word}
        </span>
        <span className="live-state-sub">{sub}</span>
      </div>
      <div className="live-stage-step">
        <span className={`step-dot${connecting ? "" : phase === "thinking" ? "" : " done"}`} aria-hidden="true" />
        {step}
      </div>
      {connecting ? (
        <div className="live-controls">
          <span className="live-mic-status" aria-disabled="true">
            <MicGlyph /> Mic starting…
          </span>
          <button
            type="button"
            onClick={onLiveStop}
            aria-label="Cancel live conversation"
            className={`live-end-btn ${FOCUS_RING}`}
          >
            Cancel
          </button>
        </div>
      ) : null}
    </div>
  );
}

export function LiveConversationView({
  liveState,
  liveError,
  phase,
  turns,
  micLevel,
  muted,
  contextRow,
  reducedMotion = false,
  onLiveStop,
  onToggleMute,
}: {
  liveState: LiveSessionState;
  liveError?: string | null;
  phase: LivePhase;
  turns: LiveTurn[];
  micLevel: number;
  muted: boolean;
  contextRow?: string;
  reducedMotion?: boolean;
  onLiveStop?: () => void;
  onToggleMute?: () => void;
}) {
  const threadRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = threadRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [turns.length, phase]);

  const connecting = liveState === "connecting";
  return (
    <div
      className={`live-conversation${reducedMotion ? " reduced-motion" : ""}`}
      data-live-state={liveState}
      data-live-phase={connecting ? "connecting" : phase}
    >
      <div className="live-context-row">
        <span className="live-context-copy">
          {contextRow?.trim() ? `Seeing: ${contextRow.trim()}` : "No capture context"}
        </span>
        <span className="live-context-badge">Live session</span>
      </div>
      <Stage
        liveState={liveState}
        phase={phase}
        micLevel={micLevel}
        muted={muted}
        onLiveStop={onLiveStop}
      />
      <div className="live-thread" ref={threadRef}>
        {turns.map((turn) => (
          <TurnRow key={turn.id} turn={turn} />
        ))}
        {liveState === "live" && phase === "listening" ? (
          <div className="live-listening-row">
            <span className="live-listening-bars" aria-hidden="true">
              {[0.45, 0.8, 1, 0.7, 0.5].map((weight, index) => (
                <i
                  key={index}
                  style={{ height: `${Math.max(2, Math.round(2 + micLevel * weight * 8))}px` }}
                />
              ))}
            </span>
            <span>{turns.length > 0 ? "Listening for the next question…" : "Listening for your question…"}</span>
          </div>
        ) : null}
        {liveState === "live" && phase === "thinking" ? (
          <div className="live-listening-row">
            <span className="thinking-dots" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
            <span>Searching memory and the last capture…</span>
          </div>
        ) : null}
      </div>
      {liveError ? (
        <p role="alert" className="live-error-note">
          {liveError}
        </p>
      ) : null}
      {!connecting ? (
        <div className="live-controls">
          <button
            type="button"
            onClick={onToggleMute}
            aria-pressed={muted}
            aria-label={muted ? "Unmute microphone" : "Mute microphone"}
            className={`live-mic-btn${muted ? "" : " on"} ${FOCUS_RING}`}
          >
            <MicGlyph />
            {muted ? "Mic muted" : "Mic on"}
          </button>
          <span className="live-control-hint">Esc dismisses</span>
          <button
            type="button"
            onClick={onLiveStop}
            aria-label="End live conversation"
            className={`live-end-btn ${FOCUS_RING}`}
          >
            <span className="end-square" aria-hidden="true" />
            End live
          </button>
        </div>
      ) : null}
    </div>
  );
}

export function LiveEndedView({
  turns,
  startedAt,
  endedAt,
  onBackToAnswer,
  onStart,
}: {
  turns: LiveTurn[];
  startedAt?: number | null;
  endedAt?: number | null;
  onBackToAnswer?: () => void;
  onStart?: () => void;
}) {
  const start = startedAt ?? null;
  const end = endedAt ?? Date.now();
  const secs = start !== null ? Math.max(0, Math.round((end - start) / 1000)) : 0;
  const duration = secs >= 60 ? `${Math.floor(secs / 60)}m ${secs % 60}s` : `${secs}s`;
  return (
    <div className="live-ended" data-live-ended>
      <div className="live-ended-head">
        <span className="live-ended-title">Live ended</span>
        <span className="live-ended-meta">
          {turns.length} turn{turns.length === 1 ? "" : "s"} · {duration}
        </span>
      </div>
      <div className="live-thread">
        {turns.length === 0 ? (
          <p className="live-ended-empty">No turns were spoken in this session.</p>
        ) : (
          turns.map((turn) => <TurnRow key={turn.id} turn={turn} />)
        )}
      </div>
      <div className="live-ended-foot">
        <button type="button" onClick={onBackToAnswer} className={`live-ended-chip ${FOCUS_RING}`}>
          Last capture answer
        </button>
        {onStart ? (
          <button type="button" onClick={onStart} className={`live-ended-restart ${FOCUS_RING}`}>
            Start live again
          </button>
        ) : null}
      </div>
    </div>
  );
}
