import { useCallback, useEffect, useRef, useState, type ReactElement } from "react";
import { invokeTauriAsync } from "../../tauri";
import { FOCUS_RING } from "../settings/primitives";
import AnswerStream from "./AnswerStream";
import LiveVoiceWave from "./LiveVoiceWave";
import MeetingBanner from "./MeetingBanner";
import PanelBanner from "./PanelBanner";
import type { MeetingState } from "./meeting";
import PanelHeader from "./PanelHeader";
import ReadAloudButton from "./ReadAloudButton";
import SaveMemoryButton from "./SaveMemoryButton";
import { canonicalStateOf } from "./types";
import { answerProse } from "./answerText";
import type {
  CaptureInfo,
  LiveSessionState,
  NetState,
  PanelState,
  ResearchView,
  RestingPhase,
} from "./types";

/** The shell rejects a refused command with `{ reason, message }`. Keep the
 *  shell's sentence verbatim; only fall back when the rejection carries no
 *  words at all. */
function refusalMessage(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error.trim();
  if (error && typeof error === "object" && typeof (error as { message?: unknown }).message === "string") {
    const message = (error as { message: string }).message.trim();
    if (message) return message;
  }
  return "Ruoxi could not complete that action.";
}

function CopyGlyph(): ReactElement {
  return (
    <svg
      viewBox="0 0 24 24"
      className="h-3.5 w-3.5"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3" />
    </svg>
  );
}

function CheckGlyph(): ReactElement {
  return (
    <svg
      viewBox="0 0 24 24"
      className="h-3.5 w-3.5"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="m5 12 4 4 10-10" />
    </svg>
  );
}

export type ResultPanelProps = {
  state: PanelState;
  net: NetState;
  inflight?: boolean;
  answer?: string;
  errorMessage?: string | null;
  /** R5 of `docs/prd/live-companion.md`: the frames this answer was read
     from, named but not carried — a save records them as provenance. */
  liveRefs?: string[];
  /** R6 of `docs/prd/live-companion.md`: the panel's context row while an
     answer came from the live buffer — window name and seconds, instead of
     the capture row. */
  liveContextRow?: string;
  transcript?: string;
  capture?: CaptureInfo;
  captureSkipped?: string | null;
  paused?: boolean;
  hotkeyLabel?: string;
  reducedMotion?: boolean;
  /** R9: the meeting recording now, or nothing. The band hides when idle. */
  meeting?: MeetingState;
  /** R6: the running research job, or nothing. The shell reports it; the panel
      only renders the step and the tool it names. */
  research?: ResearchView | null;
  meetingNow?: number;
  /** R2 of `bring-the-brain-back`: the brain link is down and which half of
   *  the state it is in, or `null` while the core answers. */
  resting?: RestingPhase | null;
  onRestartBrain?: () => void;
  onStopMeeting?: () => void;
  onDismiss?: () => void;
  onEscape?: () => boolean;
  onCollapse?: () => void;
  onRetry?: () => void;
  onCopy?: (answer: string) => Promise<unknown> | void;
  onPttStart?: () => void;
  onPttStop?: () => void;
  onPttCancel?: () => void;
  /** R2: the shell's live conversation state; the controls start and stop the
   *  shell session, which keeps running when the panel collapses. */
  liveState?: LiveSessionState;
  liveError?: string | null;
  /** Live microphone input level for the waveform, 0..1. */
  liveMicLevel?: number;
  onLiveStart?: () => void;
  onLiveStop?: () => void;
};

export default function ResultPanel({
  state,
  net,
  inflight,
  answer,
  errorMessage,
  liveRefs,
  liveContextRow,
  transcript,
  capture,
  captureSkipped,
  paused,
  hotkeyLabel,
  reducedMotion,
  meeting,
  research,
  meetingNow,
  resting,
  onRestartBrain,
  onStopMeeting,
  onDismiss,
  onEscape,
  onCollapse,
  onRetry,
  onCopy,
  onPttStart,
  onPttStop,
  onPttCancel,
  liveState = "idle",
  liveError,
  liveMicLevel = 0,
  onLiveStart,
  onLiveStop,
}: ResultPanelProps) {
  const [reading, setReading] = useState(false);
  const [entering, setEntering] = useState(true);
  const [leaving, setLeaving] = useState(false);
  const readingRef = useRef(false);
  const leavingRef = useRef(false);
  const readTimerRef = useRef<number | null>(null);

  /* The panel rises in once, on mount (`rise-in 200ms --ease-out`); the class
     is dropped after the gesture so a later state change cannot replay it. */
  useEffect(() => {
    const timer = window.setTimeout(() => setEntering(false), 200);
    return () => window.clearTimeout(timer);
  }, []);

  /* Fade out before hiding on a surface the webview itself owns — that is,
     where no shell Esc handler is attached (the browser dev harness and the
     review board). The Tauri shell hides the panel window itself via
     `hide_panel` and the ⌥⇧D accelerator, and cannot await this transition, so
     a shell-owned hide cuts instead of fading. */
  const requestDismiss = useCallback(() => {
    if (leavingRef.current) return;
    leavingRef.current = true;
    setLeaving(true);
    window.setTimeout(() => onDismiss?.(), reducedMotion ? 0 : 120);
  }, [onDismiss, reducedMotion]);

  const clearReadTimer = () => {
    if (readTimerRef.current !== null) {
      window.clearTimeout(readTimerRef.current);
      readTimerRef.current = null;
    }
  };

  const stopReading = () => {
    clearReadTimer();
    if (!readingRef.current) return;
    readingRef.current = false;
    setReading(false);
    invokeTauriAsync("tts_stop");
  };

  const startReading = () => {
    if (!answer || !answer.trim()) return;
    invokeTauriAsync("tts_speak_text", { text: answer });
    readingRef.current = true;
    setReading(true);
    clearReadTimer();
    /* The shell speaks the answer's prose (its `spoken_text`), not the
       provenance line the context row already states, so the Reading state is
       timed against the words that are actually read. */
    const seconds = Math.min(120, Math.max(1.5, answerProse(answer).length / 5.5 + 0.6));
    readTimerRef.current = window.setTimeout(() => {
      readTimerRef.current = null;
      readingRef.current = false;
      setReading(false);
    }, seconds * 1000);
  };

  useEffect(() => {
    if (state !== "complete") stopReading();
  }, [state]);

  useEffect(() => {
    if (!onDismiss) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (onEscape?.()) return;
      stopReading();
      /* A bare Esc never dismisses the Tauri panel (the dismiss hotkey owns
         hiding there); on a webview-owned surface it does, so it fades first. */
      if (!onEscape) requestDismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss, onEscape, requestDismiss]);

  useEffect(
    () => () => {
      clearReadTimer();
      if (readingRef.current) invokeTauriAsync("tts_stop");
    },
    [],
  );

  /* Copy is the panel's one answer action: the finished answer goes to the
     pasteboard, never into another app. The button is the only way in because
     the panel floats without taking keyboard focus. */
  const [copied, setCopied] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [copying, setCopying] = useState(false);
  const copyTimer = useRef<number | null>(null);
  /* Bumped whenever a new answer/capture renders so a promise from the old
     copy cannot mark the new answer as copied or show its refusal. */
  const copyEpoch = useRef(0);
  /* Synchronous guard for one copy at a time: the disabled button covers a
     second click after the render, this covers the same tick. */
  const copyBusy = useRef(false);

  /* A new answer is a new copy: the previous confirmation and refusal belong
     to the answer before it. */
  useEffect(() => {
    copyEpoch.current += 1;
    copyBusy.current = false;
    setCopying(false);
    setCopied(false);
    if (copyTimer.current !== null) {
      window.clearTimeout(copyTimer.current);
      copyTimer.current = null;
    }
    setNotice(null);
  }, [state, capture?.id, answer]);

  useEffect(
    () => () => {
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
    },
    [],
  );

  const copyAnswer = useCallback((): Promise<void> | undefined => {
    if (!answer || !answer.trim()) return;
    const epoch = copyEpoch.current;
    setNotice(null);
    const copiedNow = () => {
      if (copyEpoch.current !== epoch) return;
      setCopied(true);
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => {
        copyTimer.current = null;
        setCopied(false);
      }, 2000);
    };
    const refused = (error: unknown) => {
      if (copyEpoch.current === epoch) setNotice(refusalMessage(error));
    };
    if (onCopy) {
      return Promise.resolve()
        .then(() => onCopy(answer))
        .then(copiedNow, refused);
    }
    /* The browser harness has no shell, so the webview pasteboard is the only
       one there. A failed write is a refusal the panel shows, never a false
       "Copied" label. */
    if (!navigator.clipboard?.writeText) {
      refused("This browser has no clipboard to copy into.");
      return;
    }
    return navigator.clipboard.writeText(answer).then(copiedNow, refused);
  }, [answer, onCopy]);

  const runCopy = useCallback(() => {
    if (state !== "complete" || !answer || !answer.trim() || copyBusy.current) return;
    const epoch = copyEpoch.current;
    const pending = copyAnswer();
    if (!pending) return;
    copyBusy.current = true;
    setCopying(true);
    const settle = () => {
      if (copyEpoch.current !== epoch) return;
      copyBusy.current = false;
      setCopying(false);
    };
    void pending.then(settle, settle);
  }, [answer, copyAnswer, state]);

  /* The whole card is a drag surface; controls inside (buttons, the pill)
     must keep their clicks, so the drag only begins off-controls. */
  const beginDragIfNotControl = (e: React.MouseEvent<HTMLElement>) => {
    if ((e.target as HTMLElement).closest("button, a, input, textarea, [role='button']")) return;
    invokeTauriAsync("begin_panel_drag")?.catch(() => undefined);
  };

  /* A research job runs its own, larger budget (R2 of
     `docs/prd/research-assistant.md`), so the footer names the job's number
     while it runs instead of promising three steps to a twelve-step job. */
  const caption = (
    <span className="font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground">
      {research?.step ? `${research.step.of} steps maximum` : "Three steps maximum"} ·{" "}
      <span className="font-mono">Esc</span> aborts
    </span>
  );
  const inFlight =
    state === "ask" || state === "listening" || state === "transcribing" || state === "thinking" || state === "streaming";
  const canonical = canonicalStateOf(state);

  return (
    <section
      role="group"
      aria-label="Ruoxi result panel"
      data-tauri-drag-region="deep"
      onMouseDown={beginDragIfNotControl}
      data-state={canonical}
      data-phase={state}
      data-error-message={errorMessage || undefined}
      className={`panel-surface w-[400px] max-w-full overflow-hidden rounded-[14px] border border-border shadow-e3${
        entering ? " is-entering" : ""
      }${leaving ? " is-leaving" : ""}${reducedMotion ? " reduced-motion" : ""}`}
    >
      <PanelHeader state={state} net={net} inflight={inflight} paused={paused} onCollapse={onCollapse} />
      {meeting ? <MeetingBanner meeting={meeting} now={meetingNow} onStop={onStopMeeting} /> : null}
      {onLiveStart ? (
        <div
          data-live-state={liveState}
          className="flex items-center justify-between gap-2 border-b border-border px-3.5 py-2"
        >
          <div className="flex min-w-0 items-center gap-2">
            <div className="flex min-w-0 flex-col">
              <span
                role={liveState === "error" ? "alert" : "status"}
                aria-live="polite"
                className="font-ui text-[12px] font-medium leading-[1.4] text-foreground"
              >
                {liveState === "live"
                  ? "Live conversation is active"
                  : liveState === "connecting"
                    ? "Connecting live conversation…"
                    : liveState === "error"
                      ? "Live conversation could not start"
                      : "Live conversation is off"}
              </span>
              {liveState === "error" && liveError ? (
                <span className="font-ui text-[11px] leading-[1.4] text-destructive">{liveError}</span>
              ) : null}
            </div>
            {liveState === "live" || liveState === "connecting" ? (
              <LiveVoiceWave level={liveMicLevel} active={liveState === "live"} />
            ) : null}
          </div>
          {liveState === "live" || liveState === "connecting" ? (
            <button
              type="button"
              onClick={onLiveStop}
              title="Stop live conversation"
              aria-label="Stop live conversation"
              className={`flex-none rounded-pill border border-border bg-card px-2.5 py-1 font-ui text-[11px] font-semibold text-foreground transition-colors hover:bg-muted ${FOCUS_RING}`}
            >
              Stop live
            </button>
          ) : (
            <button
              type="button"
              onClick={onLiveStart}
              title="Start live conversation"
              aria-label="Start live conversation"
              className={`flex-none rounded-pill border border-border bg-card px-2.5 py-1 font-ui text-[11px] font-semibold text-foreground transition-colors hover:bg-muted ${FOCUS_RING}`}
            >
              Start live
            </button>
          )}
        </div>
      ) : null}
      <div
        data-tauri-drag-region="deep"
        onMouseDown={beginDragIfNotControl}
        className="panel-body panel-scroll max-h-[60vh] overflow-y-auto px-4 py-3.5"
      >
        {/* R2: the link's banner sits above the answer and never replaces it,
            so a resting core is visible over an answer already on screen. */}
        {resting ? (
          <div className="mb-3">
            <PanelBanner kind="degraded" phase={resting} onAction={onRestartBrain} />
          </div>
        ) : null}
        <AnswerStream
          state={state}
          answer={answer}
          errorMessage={errorMessage}
          transcript={transcript}
          capture={capture}
          captureSkipped={captureSkipped}
          liveContextRow={liveContextRow}
          net={net}
          research={research}
          hotkeyLabel={hotkeyLabel}
          onPttStart={onPttStart}
          onPttStop={onPttStop}
          onPttCancel={onPttCancel}
          onRetry={onRetry}
          onRestartBrain={onRestartBrain}
        />
      </div>
      {inFlight ? (
        <div
          data-tauri-drag-region="deep"
          onMouseDown={beginDragIfNotControl}
          className="flex items-center border-t border-border px-3 py-2.5"
        >
          {caption}
        </div>
      ) : state === "complete" ? (
        <div
          data-tauri-drag-region="deep"
          onMouseDown={beginDragIfNotControl}
          className="flex flex-col gap-2 border-t border-border px-3 py-2.5"
        >
          <div className="flex items-center justify-between gap-2">
            <SaveMemoryButton
              answer={answer ?? ""}
              captureId={capture?.id}
              liveRefs={liveRefs}
            />
            <div className="flex items-center gap-1.5">
              <ReadAloudButton reading={reading} onRead={startReading} onStop={stopReading} />
              <button
                type="button"
                onClick={runCopy}
                title={copied ? "Copied" : "Copy"}
                aria-label={copied ? "Copied" : "Copy"}
                disabled={copying}
                className={`panel-copy-action ${FOCUS_RING}`}
              >
                {copied ? <CheckGlyph /> : <CopyGlyph />}
              </button>
            </div>
          </div>
          {notice ? (
            <p role="alert" className="panel-write-notice">
              {notice}
            </p>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
