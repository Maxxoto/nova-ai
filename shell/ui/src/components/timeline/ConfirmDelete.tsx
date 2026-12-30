import { useEffect, useId, useRef, useState } from "react";
import type { ReactNode } from "react";
import { DANGER_BUTTON, FOCUS_RING, GHOST_BUTTON_SM } from "./styles";

function isVisibleFocusable(node: HTMLElement): boolean {
  if (typeof node.checkVisibility === "function") {
    return node.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
  }
  return node.offsetParent !== null;
}

/**
 * The type-DELETE confirmation every delete surface uses.
 *
 * The Timeline clears the whole store and the capture viewer forgets the one
 * frame it is showing; the sentences differ, the guard must not. One component
 * means a destructive action reachable from a new surface cannot arrive with a
 * weaker confirmation than the old one had — the typed word, the disabled
 * button and Esc-to-cancel live here once.
 */
export default function ConfirmDelete({
  title,
  body,
  confirmLabel,
  onCancel,
  onConfirm,
}: {
  title: string;
  body: ReactNode;
  confirmLabel: string;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const [typed, setTyped] = useState("");
  const inputId = useId();
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const canDelete = typed === "DELETE";

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onCancel();
        return;
      }
      if (event.key !== "Tab") return;
      const root = dialogRef.current;
      if (!root) return;
      const focusables = Array.from(
        root.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      ).filter(isVisibleFocusable);
      if (focusables.length === 0) {
        event.preventDefault();
        root.focus();
        return;
      }
      const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      const index = active ? focusables.indexOf(active) : -1;
      if (event.shiftKey) {
        if (index <= 0) {
          event.preventDefault();
          focusables[focusables.length - 1]?.focus();
        }
      } else if (index === -1 || index === focusables.length - 1) {
        event.preventDefault();
        focusables[0]?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return (
    <div className="fixed inset-0 z-50 grid place-items-center p-6">
      <div aria-hidden="true" className="absolute inset-0 bg-foreground/40" onClick={onCancel} />
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        data-confirm-delete="true"
        tabIndex={-1}
        className="relative w-[440px] max-w-full rounded-lg border border-border bg-card p-6 shadow-e3 focus:outline-none"
      >
        <h3 id={titleId} className="font-ui text-[17px] font-semibold leading-[1.3] text-foreground">
          {title}
        </h3>
        <p className="mt-2 font-ui text-[13px] leading-[1.45] text-muted-foreground">
          {body} Type <span className="font-mono font-medium text-foreground">DELETE</span> to confirm.
        </p>
        <div className="mt-4 flex flex-col gap-1.5">
          <label htmlFor={inputId} className="font-ui text-[13px] text-muted-foreground">
            Confirmation
          </label>
          <input
            id={inputId}
            value={typed}
            autoFocus
            spellCheck={false}
            autoComplete="off"
            placeholder="DELETE"
            onChange={(event) => setTyped(event.target.value)}
            className={`rounded border border-border bg-card px-3 py-2 font-mono text-[13px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
          />
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" onClick={onCancel} className={GHOST_BUTTON_SM}>
            Cancel
          </button>
          <button type="button" disabled={!canDelete} onClick={onConfirm} className={DANGER_BUTTON}>
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
