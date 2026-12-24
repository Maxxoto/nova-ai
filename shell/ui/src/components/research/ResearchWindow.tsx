import { useCallback, useEffect, useRef, useState } from "react";
import type { ChangeEvent, FormEvent, KeyboardEvent as ReactKeyboardEvent } from "react";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import { FOCUS_RING, GHOST_BUTTON_SM, PRIMARY_BUTTON_SM } from "../settings/primitives";

/** In-place refusal for a whitespace-only question (R3, RFC-0026 §4.2). */
export const BLANK_QUESTION_REFUSAL = "Type a question to research.";

function refusalText(reason: unknown): string {
  if (typeof reason === "string" && reason.trim()) return reason;
  if (reason instanceof Error && reason.message.trim()) return reason.message;
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    const message = String((reason as { message?: unknown }).message ?? "");
    if (message.trim()) return message;
  }
  return String(reason ?? "research could not start");
}

/**
 * The research question window (`docs/prd/start-a-research-job.md` R3,
 * RFC-0026 §4.2): an ordinary focusable window whose form trims and submits
 * `research_start`, refuses a blank question in place, keeps the typed text
 * and the shell's refusal sentence when the start is refused, and closes on
 * Esc or Cancel without starting a job.
 */
export default function ResearchWindow() {
  const [question, setQuestion] = useState("");
  const [alert, setAlert] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const fieldRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    fieldRef.current?.focus();
    let cancelled = false;
    let off: (() => void) | null = null;
    void (async () => {
      const unsubscribe = await listenTauri("tauri://focus", () => {
        if (!cancelled) fieldRef.current?.focus();
      });
      if (cancelled) unsubscribe();
      else off = unsubscribe;
    })();
    return () => {
      cancelled = true;
      off?.();
    };
  }, []);

  const close = useCallback(() => {
    setQuestion("");
    setAlert(null);
    invokeTauriAsync("hide_research")?.catch(() => undefined);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      close();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [close]);

  const submit = () => {
    if (submittingRef.current) return;
    const trimmed = question.trim();
    if (!trimmed) {
      setAlert(BLANK_QUESTION_REFUSAL);
      return;
    }
    submittingRef.current = true;
    setSubmitting(true);
    setAlert(null);
    const pending = invokeTauriAsync("research_start", { question: trimmed });
    const done = pending ?? Promise.resolve(null);
    done.then(
      () => {
        submittingRef.current = false;
        setSubmitting(false);
        setQuestion("");
      },
      (reason: unknown) => {
        submittingRef.current = false;
        setSubmitting(false);
        setAlert(refusalText(reason));
      },
    );
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    submit();
  };

  const onFieldKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    submit();
  };

  const onChange = (event: ChangeEvent<HTMLTextAreaElement>) => {
    setQuestion(event.target.value);
    if (alert) setAlert(null);
  };

  return (
    <main className="flex min-h-screen flex-col gap-3 bg-background p-4 text-foreground">
      <form className="flex min-h-0 flex-1 flex-col gap-3" onSubmit={onSubmit}>
        <label
          htmlFor="research-question"
          className="font-ui text-[13px] font-semibold leading-[1.4] text-foreground"
        >
          Question
        </label>
        <textarea
          id="research-question"
          ref={fieldRef}
          value={question}
          onChange={onChange}
          onKeyDown={onFieldKeyDown}
          rows={3}
          placeholder="What do you want to research?"
          className={`min-h-[84px] w-full flex-1 resize-none rounded border border-border bg-card px-3 py-2 font-ui text-[14px] leading-[1.45] text-foreground placeholder:text-muted-foreground ${FOCUS_RING}`}
        />
        {alert ? (
          <p role="alert" className="font-ui text-[13px] leading-[1.45] text-destructive">
            {alert}
          </p>
        ) : null}
        <div className="flex flex-none items-center justify-end gap-2">
          <button type="button" onClick={close} className={GHOST_BUTTON_SM}>
            Cancel
          </button>
          <button type="submit" disabled={submitting} className={PRIMARY_BUTTON_SM}>
            Start research
          </button>
        </div>
      </form>
    </main>
  );
}
