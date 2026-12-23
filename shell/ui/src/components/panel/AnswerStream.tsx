import type { ReactNode } from "react";
import { invokeTauriAsync } from "../../tauri";
import { FOCUS_RING } from "../settings/primitives";
import ContextRow, { SCOPE_LABELS } from "./ContextRow";
import PanelBanner from "./PanelBanner";
import PttPill from "./PttPill";
import ToolStepIndicator from "./ToolStepIndicator";
import type { AskMode, CaptureInfo, NetState, PanelState, ResearchView } from "./types";

/** Renders the answer's inline markdown (**bold**) as real <strong> runs. */
function renderInline(text: string): ReactNode[] {
  return text.split(/(\*\*[^*]+\*\*)/g).map((part, index) =>
    part.startsWith("**") && part.endsWith("**") && part.length > 4 ? (
      <strong key={index} className="font-semibold">
        {part.slice(2, -2)}
      </strong>
    ) : (
      <span key={index}>{part}</span>
    ),
  );
}

function AnswerText({ text, caret = false }: { text: string; caret?: boolean }) {
  const paragraphs = text
    .split(/\n+/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  return (
    <>
      {paragraphs.map((line, index) => (
        <p
          key={index}
          className={`font-ui text-[14px] leading-[1.5] text-foreground${index > 0 ? " mt-2.5" : ""}`}
        >
          {renderInline(line)}
          {caret && index === paragraphs.length - 1 ? (
            <span className="panel-caret" aria-hidden="true" />
          ) : null}
        </p>
      ))}
    </>
  );
}

const CAPTION = "flex flex-wrap items-center gap-2 font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground";

/** The job's current step and the tool it ran, in the shell's own numbers —
    never a count of the panel's own (`docs/prd/research-assistant.md` R6). */
function ResearchStepCaption({ research, label }: { research: ResearchView; label?: string }) {
  const step = research.step;
  if (!step) return null;
  return (
    <span className={`${CAPTION} mb-2.5`}>
      <ToolStepIndicator active={Math.max(0, step.step - 1)} total={Math.max(step.step, step.of)} />
      <span>
        Step {step.step} of {step.of}
        {step.tool ? ` — ${step.tool}` : ""}
        {label ? ` · ${label}` : ""}
      </span>
    </span>
  );
}

/** The sub-questions the job set out to answer, before it searched. */
function ResearchPlan({ questions }: { questions: string[] }) {
  if (questions.length === 0) return null;
  return (
    <ol className="mb-2.5 flex list-none flex-col gap-1.5 pl-0">
      {questions.map((question, index) => (
        <li
          key={index}
          className="flex gap-1.5 font-ui text-[12px] leading-[1.4] text-muted-foreground"
        >
          <span className="flex-none font-mono text-[11px] text-primary">{index + 1}.</span>
          <span>{question}</span>
        </li>
      ))}
    </ol>
  );
}

function CiteChip({ capture }: { capture: { id: string; time: string } }) {
  return (
    <span className="group relative inline-flex">
      <button
        type="button"
        onClick={() => invokeTauriAsync("show_timeline")?.catch(() => undefined)}
        className="inline-flex items-center gap-1.5 rounded-[6px] border border-primary/25 bg-primary-soft px-2 py-[3px] font-mono text-[11px] leading-[1.4] text-primary-active transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:border-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
      >
        {capture.id} · {capture.time}
      </button>
      <span
        aria-hidden="true"
        className="pointer-events-none invisible absolute bottom-[calc(100%+8px)] left-0 z-[6] w-[190px] translate-y-1.5 rounded-[10px] border border-border bg-card p-1.5 opacity-0 shadow-e2 transition-[transform,opacity] duration-[120ms] ease-[cubic-bezier(.2,.8,.3,1)] group-hover:visible group-hover:translate-y-0 group-hover:opacity-100 group-focus-within:visible group-focus-within:translate-y-0 group-focus-within:opacity-100"
      >
        <span className="grid h-[58px] place-items-center rounded-[6px] border border-border bg-muted px-1 text-center font-mono text-[11px] leading-[1.4] text-muted-foreground">
          screenshot · capture
        </span>
        <span className="mt-1.5 flex justify-between gap-1.5 font-mono text-[11px] text-muted-foreground">
          <span>{capture.id}</span>
          <span>{capture.time}</span>
        </span>
      </span>
    </span>
  );
}

function AskModeChoice({
  mode,
  onChange,
}: {
  mode: AskMode;
  onChange: (mode: AskMode) => void;
}) {
  return (
    <div
      role="group"
      aria-label="Ask or research"
      className="inline-flex items-center gap-1 rounded-pill border border-border bg-card p-1"
    >
      {(["ask", "research"] as const).map((option) => (
        <button
          key={option}
          type="button"
          aria-pressed={mode === option}
          onClick={() => onChange(option)}
          className={`rounded-pill px-3 py-[3px] font-ui text-[11px] font-semibold transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] ${FOCUS_RING} ${
            mode === option
              ? "bg-primary-soft text-primary-active"
              : "text-muted-foreground hover:text-foreground"
          }`}
        >
          {option === "ask" ? "Ask" : "Research"}
        </button>
      ))}
    </div>
  );
}

export default function AnswerStream({
  state,
  answer,
  transcript,
  capture,
  captureSkipped,
  liveContextRow,
  net,
  research,
  hotkeyLabel = "⌥⇧V",
  askMode = "ask",
  onAskModeChange,
  onPttStart,
  onPttStop,
  onPttCancel,
  onRetry,
  onRestartBrain,
}: {
  state: PanelState;
  answer?: string;
  transcript?: string;
  capture?: CaptureInfo;
  captureSkipped?: string | null;
  liveContextRow?: string;
  net: NetState;
  research?: ResearchView | null;
  hotkeyLabel?: string;
  askMode?: AskMode;
  onAskModeChange?: (mode: AskMode) => void;
  onPttStart?: () => void;
  onPttStop?: () => void;
  onPttCancel?: () => void;
  onRetry?: () => void;
  /** R2 of `bring-the-brain-back`: the link's restart, handed to the banner
   *  this stream paints so its action is live wherever the banner appears. */
  onRestartBrain?: () => void;
}) {
  const start = onPttStart ?? (() => undefined);
  const stop = onPttStop ?? (() => undefined);
  const cancel = onPttCancel ?? (() => undefined);
  const changeAskMode = onAskModeChange ?? (() => undefined);
  const researching = askMode === "research";

  if (state === "error") {
    return <PanelBanner kind="error" capture={capture} offline={net === "offline"} onAction={onRetry} />;
  }
  /* The design's `degraded` chip is the spent budget — the state `?state=`
     paints in the gallery. The live link's phase arrives as `resting` below.
     The action goes with it: a banner whose Restart is live but unhandled is a
     click that does nothing. */
  if (state === "degraded")
    return <PanelBanner kind="degraded" phase="stopped" onAction={onRestartBrain} />;

  const context = liveContextRow ? (
    <ContextRow live={liveContextRow} />
  ) : capture ? (
    <ContextRow scope={capture.scope} width={capture.width} height={capture.height} />
  ) : captureSkipped ? (
    <div className="ctx ctx-skipped" role="status">
      <span className="ctx-label">no capture — {captureSkipped}</span>
    </div>
  ) : null;

  if (state === "ask") {
    return (
      <>
        {context}
        <div className="mb-2.5 flex justify-center">
          <AskModeChoice mode={askMode} onChange={changeAskMode} />
        </div>
        <div className="ask-stage">
          <PttPill
            label={researching ? `Hold ${hotkeyLabel} to research` : `Hold ${hotkeyLabel} to ask`}
            onPressStart={start}
            onRelease={stop}
            onCancel={cancel}
          />
        </div>
        <p className="ask-note font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground">
          {researching
            ? "Speak the research question. Release to start a research job."
            : "Speak the question about what you captured. Release to send."}
        </p>
      </>
    );
  }

  if (state === "listening") {
    return (
      <>
        {context}
        <div className="ask-stage">
          <PttPill live label="Listening…" onPressStart={start} onRelease={stop} onCancel={cancel} />
        </div>
        <p className="ask-note font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground">
          Release to send · Esc cancels.
        </p>
      </>
    );
  }

  if (state === "transcribing") {
    return (
      <>
        {context}
        <div className="transcript">
          {transcript && transcript.trim() ? <p className="text-[13px] text-body">{transcript}</p> : null}
        </div>
        <span className="font-ui text-[11px] font-medium leading-[1.4] text-muted-foreground">Transcribing…</span>
      </>
    );
  }

  if (state === "thinking") {
    const scopeWord = capture
      ? SCOPE_LABELS[capture.scope].toLowerCase()
      : captureSkipped
        ? "question"
        : "capture";
    if (research) {
      return (
        <>
          {context}
          <ResearchPlan questions={research.plan} />
          <ResearchStepCaption research={research} />
        </>
      );
    }
    return (
      <>
        {context}
        <span className={`${CAPTION} mb-2.5`}>
          <ToolStepIndicator active={1} />
          <span>reading the {scopeWord}</span>
        </span>
        <div className="flex flex-col gap-2" aria-hidden="true">
          <span className="panel-skeleton h-[9px] w-[94%] rounded-[3px]" />
          <span className="panel-skeleton h-[9px] w-[86%] rounded-[3px]" />
          <span className="panel-skeleton h-[9px] w-[62%] rounded-[3px]" />
        </div>
      </>
    );
  }

  if (state === "idle") {
    return <p className="font-ui text-[13px] text-muted-foreground">no answer yet</p>;
  }

  if (state === "streaming") {
    return (
      <>
        {context}
        {answer ? (
          <AnswerText text={answer} caret />
        ) : (
          <p className="font-ui text-[14px] leading-[1.5] text-foreground">
            <span className="panel-caret" aria-hidden="true" />
          </p>
        )}
        {research ? (
          <span className="mt-2.5">
            <ResearchStepCaption research={research} label="writing the brief" />
          </span>
        ) : (
          <span className={`${CAPTION} mt-2.5`}>
            <ToolStepIndicator active={2} />
            <span>writing the answer</span>
          </span>
        )}
      </>
    );
  }

  /* Esc stopped the job. What it had already found is still on screen — that is
     the point of stopping it (`docs/prd/research-assistant.md` R6). */
  if (state === "aborted") {
    return (
      <>
        {context}
        {answer ? <AnswerText text={answer} /> : null}
        <span className={`${CAPTION} mt-2.5`}>
          <span>
            {answer
              ? "Research stopped — showing what it found so far."
              : "Research stopped before it found anything."}
          </span>
        </span>
      </>
    );
  }

  if (!answer) return null;

  return (
    <>
      {context}
      <AnswerText text={answer} />
      <span className="mt-3 flex flex-wrap items-center gap-2">
        {capture && !liveContextRow ? <CiteChip capture={capture} /> : null}
        <ToolStepIndicator
          active={research?.step ? Math.max(0, research.step.step - 1) : 3}
          total={research?.step ? Math.max(research.step.step, research.step.of) : 3}
        />
      </span>
    </>
  );
}
