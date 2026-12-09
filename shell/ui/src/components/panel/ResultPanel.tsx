import { useCallback, useEffect, useRef, useState } from "react";
import { invokeTauriAsync } from "../../tauri";
import AnswerStream from "./AnswerStream";
import PanelHeader from "./PanelHeader";
import ReadAloudButton from "./ReadAloudButton";
import SaveMemoryButton from "./SaveMemoryButton";
import { canonicalStateOf } from "./types";
import type { CaptureInfo, NetState, PanelState } from "./types";

export type ResultPanelProps = {
  state: PanelState;
  net: NetState;
  inflight?: boolean;
  answer?: string;
  transcript?: string;
  capture?: CaptureInfo;
  hotkeyLabel?: string;
  reducedMotion?: boolean;
  onDismiss?: () => void;
  onEscape?: () => boolean;
  onCollapse?: () => void;
  onRetry?: () => void;
  onInsert?: (answer: string) => void;
  onUndo?: () => void;
  onPttStart?: () => void;
  onPttStop?: () => void;
  onPttCancel?: () => void;
};

export default function ResultPanel({
  state,
  net,
  inflight,
  answer,
  transcript,
  capture,
  hotkeyLabel,
  reducedMotion,
  onDismiss,
  onEscape,
  onCollapse,
  onRetry,
  onInsert,
  onUndo,
  onPttStart,
  onPttStop,
  onPttCancel,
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

  /* ⌘⏎ writes the finished answer back into the app the capture came from.
     The shell resolves the target from the capture it holds — never from what
     is frontmost — so the panel only says "this text, now". */
  useEffect(() => {
    if (!onInsert) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Enter" || !e.metaKey || e.shiftKey || e.altKey || e.ctrlKey) return;
      if (state !== "complete" || !answer || !answer.trim()) return;
      e.preventDefault();
      onInsert(answer);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onInsert, state, answer]);

  /* ⌘Z is the panel's own undo: it puts back the text the last ⌘⏎ replaced, in
     the app that answer went to. The target app's undo stack is not involved —
     nothing was typed there, so it never saw an edit it could name — and the
     shell addresses the write from the span it recorded, never from what has
     focus now. */
  useEffect(() => {
    if (!onUndo) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== "z" || !e.metaKey || e.shiftKey || e.altKey || e.ctrlKey) return;
      e.preventDefault();
      onUndo();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onUndo]);

  /* The whole card is a drag surface; controls inside (buttons, the pill)
     must keep their clicks, so the drag only begins off-controls. */
  const beginDragIfNotControl = (e: React.MouseEvent<HTMLElement>) => {
    if ((e.target as HTMLElement).closest("button, a, input, textarea, [role='button']")) return;
    invokeTauriAsync("begin_panel_drag")?.catch(() => undefined);
  };

  const caption = (
    <span className="font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground">
      Three steps maximum · <span className="font-mono">Esc</span> aborts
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
      className={`panel-surface w-[400px] max-w-full overflow-hidden rounded-[14px] border border-border shadow-e3${
        entering ? " is-entering" : ""
      }${leaving ? " is-leaving" : ""}${reducedMotion ? " reduced-motion" : ""}`}
    >
      <PanelHeader state={state} net={net} inflight={inflight} onCollapse={onCollapse} />
      <div
        data-tauri-drag-region="deep"
        onMouseDown={beginDragIfNotControl}
        className="panel-body panel-scroll max-h-[60vh] overflow-y-auto px-4 py-3.5"
      >
        <AnswerStream
          state={state}
          answer={answer}
          transcript={transcript}
          capture={capture}
          net={net}
          hotkeyLabel={hotkeyLabel}
          onPttStart={onPttStart}
          onPttStop={onPttStop}
          onPttCancel={onPttCancel}
          onRetry={onRetry}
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
          className="flex items-center justify-between gap-2 border-t border-border px-3 py-2.5"
        >
          <SaveMemoryButton answer={answer ?? ""} captureId={capture?.id} />
          <ReadAloudButton reading={reading} onRead={startReading} onStop={stopReading} />
        </div>
      ) : null}
    </section>
  );
}
