import { useCallback, useEffect, useId, useRef, useState, type FormEvent, type ReactElement } from "react";
import { invokeTauriAsync } from "../../tauri";
import { FOCUS_RING } from "../settings/primitives";
import AnswerStream from "./AnswerStream";
import MeetingBanner from "./MeetingBanner";
import PanelBanner from "./PanelBanner";
import type { MeetingState } from "./meeting";
import PanelHeader from "./PanelHeader";
import ReadAloudButton from "./ReadAloudButton";
import SaveMemoryButton from "./SaveMemoryButton";
import { canonicalStateOf } from "./types";
import type { CaptureInfo, NetState, PanelState, ResearchView, RestingPhase } from "./types";

/** What the shell may offer for a finished answer — `insert::WriteAffordance`
    (R7 of `docs/prd/write-the-answer-in-place.md`). The shell decides, because
    whether this process may write into another app is the OS's verdict. */
export type WriteAffordance = {
  primary: "insert" | "copy";
  label: string;
  trust: string;
  missing_permission?: string | null;
  settings_pane?: string | null;
};

function InsertGlyph(): ReactElement {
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
      <path d="M12 4v12m0 0 4-4m-4 4-4-4" />
      <path d="M5 20h14" />
    </svg>
  );
}

/** The shell rejects a refused command with the serialised `InsertFailure`:
 *  `{ reason, message }`. Keep the shell's sentence verbatim; only fall back
 *  when the rejection carries no words at all. */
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

export type ResultPanelProps = {
  state: PanelState;
  net: NetState;
  inflight?: boolean;
  answer?: string;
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
  /** R2/R3: the shell accepted a start and its first event has not arrived. */
  researchStarting?: boolean;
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
  onInsert?: (answer: string) => Promise<unknown> | void;
  onCopy?: (answer: string) => Promise<unknown> | void;
  onUndo?: () => Promise<unknown> | void;
  onPttStart?: () => void;
  onPttStop?: () => void;
  onPttCancel?: () => void;
  /** Bumped by the tray's `panel:research_compose` event (or the dev-QA
   *  `?research_compose=open`) to open the composer and focus its field. */
  composeSignal?: number;
  /** R2/R3: submits the trimmed question to the shell's `research_start`. */
  onStartResearch?: (question: string) => Promise<unknown> | void;
};

export default function ResultPanel({
  state,
  net,
  inflight,
  answer,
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
  researchStarting = false,
  meetingNow,
  resting,
  onRestartBrain,
  onStopMeeting,
  onDismiss,
  onEscape,
  onCollapse,
  onRetry,
  onInsert,
  onCopy,
  onUndo,
  onPttStart,
  onPttStop,
  onPttCancel,
  composeSignal = 0,
  onStartResearch,
}: ResultPanelProps) {
  const [reading, setReading] = useState(false);
  const [entering, setEntering] = useState(true);
  const [leaving, setLeaving] = useState(false);
  const [composerOpen, setComposerOpen] = useState(false);
  const [question, setQuestion] = useState("");
  const [composerRefusal, setComposerRefusal] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const questionRef = useRef<HTMLTextAreaElement | null>(null);
  const questionId = useId();
  const readingRef = useRef(false);
  const leavingRef = useRef(false);
  const readTimerRef = useRef<number | null>(null);

  /* R2: a research job is running while the panel is thinking/streaming with
     a research view, including the accepted-start window before the first
     research event; its two doors (the tray item and this control) are
     disabled so a second job cannot start and Esc keeps its abort meaning. */
  const researchRunning =
    Boolean(research || researchStarting) && (state === "thinking" || state === "streaming");
  const researchRunningRef = useRef(researchRunning);
  researchRunningRef.current = researchRunning;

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
    const seconds = Math.min(120, Math.max(1.5, answer.length / 5.5 + 0.6));
    readTimerRef.current = window.setTimeout(() => {
      readTimerRef.current = null;
      readingRef.current = false;
      setReading(false);
    }, seconds * 1000);
  };

  useEffect(() => {
    if (state !== "complete") stopReading();
  }, [state]);

  const closeComposer = useCallback(() => {
    setComposerOpen(false);
    setQuestion("");
    setComposerRefusal(null);
  }, []);

  /* The tray route asks for the composer through `panel:research_compose`
     (App bumps composeSignal) or the dev-QA `?research_compose=open`. Only
     open it while no research job runs, never repeatedly when the job ends. */
  useEffect(() => {
    if (composeSignal > 0 && !researchRunningRef.current) {
      setComposerRefusal(null);
      setComposerOpen(true);
    }
  }, [composeSignal]);

  /* R2: opening the composer puts keyboard focus in the question field. */
  useEffect(() => {
    if (composerOpen) questionRef.current?.focus();
  }, [composerOpen]);

  const openComposer = () => {
    if (researchRunning) return;
    setComposerRefusal(null);
    setComposerOpen(true);
  };

  const submitResearch = (event: FormEvent) => {
    event.preventDefault();
    if (researchRunning || submittingRef.current) return;
    const trimmed = question.trim();
    if (!trimmed) {
      setComposerRefusal("Type a research question first.");
      return;
    }
    setComposerRefusal(null);
    submittingRef.current = true;
    setSubmitting(true);
    Promise.resolve()
      .then(() => onStartResearch?.(trimmed))
      .then(
        () => {
          submittingRef.current = false;
          setSubmitting(false);
          setComposerOpen(false);
          setQuestion("");
        },
        (error) => {
          submittingRef.current = false;
          setSubmitting(false);
          setComposerRefusal(refusalMessage(error));
        },
      );
  };

  useEffect(() => {
    if (!onDismiss) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      /* R2: an open composer consumes Esc to close itself without starting
         or aborting a job; a closed composer keeps the shell's Esc path. */
      if (composerOpen) {
        e.preventDefault();
        if (!submittingRef.current) closeComposer();
        return;
      }
      if (onEscape?.()) return;
      stopReading();
      /* A bare Esc never dismisses the Tauri panel (the dismiss hotkey owns
         hiding there); on a webview-owned surface it does, so it fades first. */
      if (!onEscape) requestDismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss, onEscape, requestDismiss, composerOpen, closeComposer]);

  useEffect(
    () => () => {
      clearReadTimer();
      if (readingRef.current) invokeTauriAsync("tts_stop");
    },
    [],
  );

  /* The panel's primary action. Which one that is belongs to the shell (R7):
     with Accessibility granted it writes the finished answer back into the app
     the capture came from — the target comes from the capture it holds, never
     from what is frontmost — and without it the action copies, because a write
     would be refused. The button is the only way in: the panel floats without
     taking keyboard focus, so a webview keydown chord never fires here. */
  const [affordance, setAffordance] = useState<WriteAffordance | null>(null);
  const [copied, setCopied] = useState(false);
  const [inserted, setInserted] = useState(false);
  const [writeNotice, setWriteNotice] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  const copyTimer = useRef<number | null>(null);
  /* Bumped whenever a new answer/capture renders so a promise from the old
     write cannot mark the new answer as inserted or show its refusal. */
  const writeEpoch = useRef(0);
  /* Synchronous guard for one primary write at a time: the disabled button
     covers a second click after the render, this covers the same tick. */
  const writeBusy = useRef(false);

  /* A new answer is a new write: the undo target and the previous refusal
     belong to the capture the ask was made from, not to the next one. */
  useEffect(() => {
    writeEpoch.current += 1;
    writeBusy.current = false;
    setWriting(false);
    setInserted(false);
    setCopied(false);
    if (copyTimer.current !== null) {
      window.clearTimeout(copyTimer.current);
      copyTimer.current = null;
    }
    setWriteNotice(null);
  }, [state, capture?.id, answer]);

  useEffect(() => {
    if (state !== "complete") return;
    const pending = invokeTauriAsync("panel_write_affordance");
    if (!pending) return;
    let live = true;
    pending
      .then((value) => {
        if (live) setAffordance(value as WriteAffordance);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [state]);

  useEffect(
    () => () => {
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
    },
    [],
  );

  const copyAnswer = useCallback((): Promise<void> | undefined => {
    if (!answer || !answer.trim()) return;
    const epoch = writeEpoch.current;
    setWriteNotice(null);
    const copiedNow = () => {
      if (writeEpoch.current !== epoch) return;
      setCopied(true);
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => {
        copyTimer.current = null;
        setCopied(false);
      }, 2000);
    };
    const refused = (error: unknown) => {
      if (writeEpoch.current === epoch) setWriteNotice(refusalMessage(error));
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

  const runPrimary = useCallback(() => {
    if (state !== "complete" || !answer || !answer.trim() || writeBusy.current) return;
    const epoch = writeEpoch.current;
    setWriteNotice(null);
    const settle = () => {
      if (writeEpoch.current !== epoch) return false;
      writeBusy.current = false;
      setWriting(false);
      return true;
    };
    if (affordance?.primary === "copy") {
      const pending = copyAnswer();
      if (!pending) return;
      writeBusy.current = true;
      setWriting(true);
      void pending.then(settle, settle);
      return;
    }
    writeBusy.current = true;
    setWriting(true);
    /* Chained through `then` so a synchronous throw from the callback is a
       refusal like a rejected promise, never an uncaught click-handler error. */
    Promise.resolve()
      .then(() => onInsert?.(answer))
      .then(
        () => {
          if (!settle()) return;
          setInserted(true);
        },
        (error) => {
          if (!settle()) return;
          setWriteNotice(refusalMessage(error));
        },
      );
  }, [affordance, answer, copyAnswer, onInsert, state]);

  /* The panel's undo (R6): put back the text the last insertion replaced, in
     the app that answer went to. It is a button because the panel floats
     without taking keyboard focus, so a webview ⌘Z keydown never fires here —
     the same reason the ⌘⏎ chord was withdrawn. */
  const runUndo = useCallback(() => {
    if (!onUndo) return;
    const epoch = writeEpoch.current;
    setWriteNotice(null);
    Promise.resolve()
      .then(() => onUndo())
      .then(
        () => {
          if (writeEpoch.current === epoch) setInserted(false);
        },
        (error) => {
          if (writeEpoch.current === epoch) setWriteNotice(refusalMessage(error));
        },
      );
  }, [onUndo]);

  /* The trust chip is the one place the panel says why it cannot write. It
     opens the Privacy pane the shell resolves through `permissions.rs`'s map
     (`pane_for`), never a pane name the UI made up. */
  const openMissingPermission = () => {
    if (!affordance?.missing_permission) return;
    invokeTauriAsync("open_privacy_pane", { kind: affordance.missing_permission })?.catch(
      () => undefined,
    );
  };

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
  /* R4: a research job that finished or was aborted leaves its brief on
     screen and offers New research to open the composer again. */
  const researchFinished = Boolean(research) && (state === "complete" || state === "aborted");
  const canonical = canonicalStateOf(state);

  return (
    <section
      role="group"
      aria-label="Ruoxi result panel"
      data-tauri-drag-region="deep"
      onMouseDown={beginDragIfNotControl}
      data-state={canonical}
      data-phase={state}
      className={`panel-surface w-[400px] max-w-full overflow-hidden rounded-[14px] border border-border shadow-e3${
        entering ? " is-entering" : ""
      }${leaving ? " is-leaving" : ""}${reducedMotion ? " reduced-motion" : ""}`}
    >
      <PanelHeader state={state} net={net} inflight={inflight} paused={paused} onCollapse={onCollapse} />
      {meeting ? <MeetingBanner meeting={meeting} now={meetingNow} onStop={onStopMeeting} /> : null}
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
        {composerOpen ? (
          <div
            role="region"
            aria-label="Start a research job"
            className="mb-3 rounded-[10px] border border-border bg-card p-2.5"
          >
            <form onSubmit={submitResearch} className="flex flex-col gap-2">
              <label htmlFor={questionId} className="font-ui text-[12px] font-semibold text-foreground">
                Research question
              </label>
              <textarea
                id={questionId}
                ref={questionRef}
                value={question}
                onChange={(event) => {
                  setQuestion(event.target.value);
                  if (composerRefusal) setComposerRefusal(null);
                }}
                rows={2}
                disabled={submitting}
                placeholder="What should Ruoxi research?"
                className={`w-full resize-none rounded border border-border bg-background px-2.5 py-1.5 font-ui text-[13px] leading-[1.4] text-foreground focus:border-primary ${FOCUS_RING}`}
              />
              {composerRefusal ? (
                <p role="alert" className="panel-write-notice">
                  {composerRefusal}
                </p>
              ) : null}
              <div className="flex items-center justify-end gap-1.5">
                <button
                  type="button"
                  onClick={closeComposer}
                  disabled={submitting}
                  className={`panel-secondary-action ${FOCUS_RING}`}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={submitting}
                  aria-busy={submitting}
                  className={`panel-primary-action ${FOCUS_RING}`}
                >
                  Start research
                </button>
              </div>
            </form>
          </div>
        ) : null}
        <AnswerStream
          state={state}
          answer={answer}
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
              {inserted && onUndo ? (
                <button
                  type="button"
                  onClick={runUndo}
                  title="Put back the text the last insertion replaced"
                  className={`panel-secondary-action ${FOCUS_RING}`}
                >
                  <span>Undo</span>
                </button>
              ) : null}
              {affordance ? (
                <button
                  type="button"
                  onClick={runPrimary}
                  title={affordance.label}
                  disabled={writing}
                  className={`panel-primary-action ${FOCUS_RING}`}
                >
                  {affordance.primary === "copy" ? <CopyGlyph /> : <InsertGlyph />}
                  <span>{copied ? "Copied" : affordance.label}</span>
                </button>
              ) : null}
            </div>
          </div>
          {writeNotice ? (
            <p role="alert" className="panel-write-notice">
              {writeNotice}
            </p>
          ) : null}
          {affordance?.missing_permission ? (
            <button
              type="button"
              onClick={openMissingPermission}
              title="Open Accessibility in System Settings"
              className={`panel-trust-chip ${FOCUS_RING}`}
            >
              <span aria-hidden="true">!</span>
              <span>{affordance.trust}</span>
            </button>
          ) : null}
        </div>
      ) : null}
      {!composerOpen ? (
        <div
          data-tauri-drag-region="deep"
          onMouseDown={beginDragIfNotControl}
          className="flex items-center justify-end border-t border-border px-3 py-2.5"
        >
          <button
            type="button"
            onClick={openComposer}
            disabled={researchRunning}
            title={
              researchRunning
                ? "A research job is already running"
                : researchFinished
                  ? "Start another research job"
                  : "Start a research job"
            }
            className={`panel-secondary-action ${FOCUS_RING}`}
          >
            {researchFinished ? "New research" : "Research…"}
          </button>
        </div>
      ) : null}
    </section>
  );
}
