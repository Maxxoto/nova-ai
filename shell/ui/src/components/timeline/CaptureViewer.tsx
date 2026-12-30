import { useEffect, useId, useMemo, useRef, useState } from "react";
import type { CSSProperties, PointerEvent as ReactPointerEvent } from "react";
import { invokeTauriAsync } from "../../tauri";
import ConfirmDelete from "./ConfirmDelete";
import { DANGER_BUTTON, GHOST_BUTTON_SM, SECONDARY_BUTTON } from "./styles";
import {
  formatBytes,
  formatClock,
  formatDayLabel,
  formatDimensions,
  formatInsertion,
  formatScope,
  stepWithin,
} from "./format";
import type { CaptureRow } from "./format";

/**
 * The capture viewer: a Timeline card opened at the size the store saved it.
 *
 * The image is `capture_original`, not `capture_thumbnail` — the stored file's
 * bytes, un-cropped and un-re-encoded, so what is on screen is what
 * `capture_image.for_model` handed the model. 1× is *fit*: scaled down to the
 * window when the frame is bigger, never blown up past its own pixels.
 *
 * `day` is the calendar day the viewer was opened on, so ← and → walk that
 * day's captures and stop there — the Timeline's day groups are where a person
 * remembers a capture from, and stepping into yesterday was never asked for.
 */

/** The zoom range the PRD states: fit at 1×, and no closer than 8×. */
export const ZOOM_MIN = 1;
export const ZOOM_MAX = 8;
/** One step doubles or halves, so every stop is a whole number a reader can name. */
const ZOOM_STEP = 2;
/** A wheel notch is 100–120px and a trackpad pinch arrives as a burst of small
 *  deltas, so the stage steps once the gesture has travelled this far. */
const WHEEL_STEP_PX = 50;
/** Breathing room between the frame and the stage's edges at fit. */
const STAGE_INSET_PX = 32;

/** One step of the viewer's zoom, clamped to the 1×–8× range. */
export function stepZoom(zoom: number, direction: 1 | -1): number {
  const stepped = direction > 0 ? zoom * ZOOM_STEP : zoom / ZOOM_STEP;
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, stepped));
}

/** Fit the stored frame inside the stage: scale down to fit, never up. */
export function fitWithin(
  natural: { w: number; h: number },
  stage: { w: number; h: number },
): { w: number; h: number } | null {
  const roomW = stage.w - STAGE_INSET_PX;
  const roomH = stage.h - STAGE_INSET_PX;
  if (natural.w <= 0 || natural.h <= 0 || roomW <= 0 || roomH <= 0) return null;
  const scale = Math.min(roomW / natural.w, roomH / natural.h, 1);
  return { w: Math.max(1, Math.round(natural.w * scale)), h: Math.max(1, Math.round(natural.h * scale)) };
}

export default function CaptureViewer({
  row,
  day,
  onShow,
  onClose,
  onDeleted,
  onDeleteFailed,
}: {
  row: CaptureRow;
  day: CaptureRow[];
  onShow: (row: CaptureRow) => void;
  onClose: () => void;
  onDeleted: (row: CaptureRow) => void;
  onDeleteFailed: (row: CaptureRow) => void;
}) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const wheelRef = useRef(0);
  const dragRef = useRef<{ pointerId: number; x: number; y: number; left: number; top: number } | null>(null);
  const [panning, setPanning] = useState(false);
  const [canPan, setCanPan] = useState(false);
  const [source, setSource] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [zoom, setZoom] = useState(ZOOM_MIN);
  const [natural, setNatural] = useState<{ w: number; h: number } | null>(null);
  const [stage, setStage] = useState({ w: 0, h: 0 });

  /* The stored bytes, once per capture: the shell hands the file over whole. */
  useEffect(() => {
    let active = true;
    setSource(null);
    setFailure(null);
    setNote(null);
    setConfirmOpen(false);
    setNatural(null);
    setZoom(ZOOM_MIN);
    const pending = invokeTauriAsync("capture_original", { captureId: row.capture_id });
    if (!pending) {
      setFailure("The viewer reads the stored file through the app — this browser view has no pixels to show.");
      return;
    }
    pending.then(
      (raw) => {
        if (!active) return;
        if (typeof raw === "string" && raw.startsWith("data:image/")) setSource(raw);
        else setFailure("That capture's file is not readable right now. Nothing was changed.");
      },
      () => {
        if (active) setFailure("That capture's file is not readable right now. Nothing was changed.");
      },
    );
    return () => {
      active = false;
    };
  }, [row.capture_id]);

  /* The Timeline keeps its position while the overlay is open: it is a fixed
     layer over the list, so nothing behind it is re-laid-out and closing hands
     the reader back the card they opened instead of the top of the list. */

  /* A modal owns the keyboard: move focus in when it opens, and hand it back to
     the card that opened it on close, so Tab cannot walk the Timeline behind. */
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialogRef.current?.focus();
    return () => {
      if (previous && previous.isConnected) previous.focus();
    };
  }, []);

  /* Esc leaves, ← / → walk the day, Tab stays inside, ⌘+ / ⌘− step the zoom. */
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      /* The confirmation owns the keyboard while it is open: Esc cancels the
         delete, it does not also dismiss the viewer behind it. */
      if (confirmOpen) return;
      if (event.key === "Tab") {
        const root = dialogRef.current;
        if (!root) return;
        const focusables = Array.from(
          root.querySelectorAll<HTMLElement>(
            'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
          ),
        ).filter((node) => {
          if (typeof node.checkVisibility === "function") {
            return node.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
          }
          return node.offsetParent !== null;
        });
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
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        const next = stepWithin(day, row.capture_id, event.key === "ArrowRight" ? 1 : -1);
        if (!next) return;
        event.preventDefault();
        onShow(next);
        return;
      }
      if (!(event.metaKey || event.ctrlKey)) return;
      if (event.key === "+" || event.key === "=") {
        event.preventDefault();
        setZoom((current) => stepZoom(current, 1));
      } else if (event.key === "-" || event.key === "_") {
        event.preventDefault();
        setZoom((current) => stepZoom(current, -1));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [confirmOpen, day, onClose, onShow, row.capture_id]);

  /* Wheel and trackpad pinch step the same zoom. A native listener, because
     React's root `wheel` handler is passive and cannot stop the page scroll. */
  useEffect(() => {
    const node = stageRef.current;
    if (!node) return;
    const onWheel = (event: WheelEvent) => {
      if (event.deltaY === 0) return;
      event.preventDefault();
      wheelRef.current += event.deltaY;
      if (Math.abs(wheelRef.current) < WHEEL_STEP_PX) return;
      const direction: 1 | -1 = wheelRef.current < 0 ? 1 : -1;
      wheelRef.current = 0;
      setZoom((current) => stepZoom(current, direction));
    };
    node.addEventListener("wheel", onWheel, { passive: false });
    return () => node.removeEventListener("wheel", onWheel);
  }, []);

  /* The stage's size, so "fit" means the window the viewer is in, not a guess. */
  useEffect(() => {
    const node = stageRef.current;
    if (!node) return;
    const measure = () => setStage({ w: node.clientWidth, h: node.clientHeight });
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const fit = useMemo(() => (natural ? fitWithin(natural, stage) : null), [natural, stage]);

  /* The grab cursor only appears when there is somewhere to pan to. */
  useEffect(() => {
    const node = stageRef.current;
    if (!node) return;
    setCanPan(node.scrollWidth > node.clientWidth || node.scrollHeight > node.clientHeight);
  }, [zoom, source, natural, stage]);

  /* A primary-button drag pans the overflowing stage by the pointer delta:
     dragging right/down moves the frame right/down, so scroll offsets shrink. */
  const onStagePointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const node = stageRef.current;
    if (!node) return;
    if (node.scrollWidth <= node.clientWidth && node.scrollHeight <= node.clientHeight) return;
    dragRef.current = {
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      left: node.scrollLeft,
      top: node.scrollTop,
    };
    node.setPointerCapture(event.pointerId);
    setPanning(true);
  };

  const onStagePointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const node = stageRef.current;
    if (!node) return;
    event.preventDefault();
    node.scrollLeft = drag.left - (event.clientX - drag.x);
    node.scrollTop = drag.top - (event.clientY - drag.y);
  };

  const endStagePan = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    dragRef.current = null;
    setPanning(false);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const zoomBy = (direction: 1 | -1) => setZoom((current) => stepZoom(current, direction));
  const resetZoom = () => setZoom(ZOOM_MIN);

  /* Reveal in Finder shows the stored file itself: the same confined path the
     viewer read, so what opens in Finder is what is on screen. */
  const reveal = () => {
    setNote(null);
    const pending = invokeTauriAsync("capture_reveal", { captureId: row.capture_id });
    if (!pending) {
      setNote("Reveal in Finder needs the app — this browser view has no file to open.");
      return;
    }
    pending.then(
      () => setNote("Shown in Finder."),
      () => setNote("That capture's file is not on disk right now. Nothing was changed."),
    );
  };

  /* Deleting the frame on screen goes through the same typed word the Timeline
     asks for, then closes the viewer: a dialog that outlived its capture would
     be showing pixels that no longer exist. */
  const confirmDelete = () => {
    setConfirmOpen(false);
    const pending = invokeTauriAsync("capture_delete", { captureId: row.capture_id });
    if (!pending) {
      setNote("Deleting a capture needs the app — this browser view has no store to change.");
      return;
    }
    pending.then(
      () => onDeleted(row),
      () => onDeleteFailed(row),
    );
  };

  /* Every field the row carries, printed beside the pixels: the viewer exists to
     check what was captured, and a frame with no provenance is hard to trust. */
  const insertion = formatInsertion(row.inserted);
  const metadata = [
    row.app?.trim() || "Unknown app",
    formatScope(row.scope),
    `${formatDayLabel(row.ts_ms)} ${formatClock(row.ts_ms)}`,
    formatDimensions(row),
    formatBytes(row.bytes),
    ...(insertion ? [insertion] : []),
  ].join(" · ");

  const sized: CSSProperties | undefined = fit
    ? { width: Math.round(fit.w * zoom), height: Math.round(fit.h * zoom) }
    : undefined;

  const title = row.window_title?.trim() || row.app?.trim() || "Capture";

  return (
    <div className="fixed inset-0 z-50 flex flex-col p-3 sm:p-6">
      <div aria-hidden="true" className="absolute inset-0 bg-foreground/40" onClick={onClose} />
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className="relative mx-auto flex h-full w-full max-w-[1180px] flex-col overflow-hidden rounded-xl border border-border bg-card shadow-e3 focus:outline-none"
      >
        <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-2.5">
          <div className="flex min-w-0 flex-col">
            <h2 id={titleId} className="truncate font-ui text-[15px] font-semibold leading-[1.35] text-foreground">
              {title}
            </h2>
            <span
              data-capture-metadata="true"
              className="truncate font-mono text-[11px] leading-[1.4] text-muted-foreground"
            >
              {metadata}
            </span>
          </div>
          <div className="flex flex-none items-center gap-1.5">
            <button
              type="button"
              onClick={() => zoomBy(-1)}
              aria-label="Zoom out"
              disabled={zoom <= ZOOM_MIN}
              className={`${GHOST_BUTTON_SM} w-8 px-0 disabled:cursor-default disabled:text-muted-foreground/60`}
            >
              −
            </button>
            <span
              aria-live="polite"
              aria-label={`Zoom ${zoom} of ${ZOOM_MAX}`}
              className="w-[52px] text-center font-mono text-[13px] tabular-nums text-foreground"
            >
              {zoom}×
            </span>
            <button
              type="button"
              onClick={() => zoomBy(1)}
              aria-label="Zoom in"
              disabled={zoom >= ZOOM_MAX}
              className={`${GHOST_BUTTON_SM} w-8 px-0 disabled:cursor-default disabled:text-muted-foreground/60`}
            >
              +
            </button>
            <button type="button" onClick={resetZoom} aria-label="Reset zoom to fit" className={SECONDARY_BUTTON}>
              Fit
            </button>
            <button
              type="button"
              onClick={reveal}
              aria-label="Reveal in Finder"
              title="Show the stored file in Finder"
              className={GHOST_BUTTON_SM}
            >
              Reveal in Finder
            </button>
            <button
              type="button"
              onClick={() => setConfirmOpen(true)}
              aria-label="Delete capture"
              title="Delete this capture from this Mac"
              className={DANGER_BUTTON}
            >
              Delete
            </button>
            <button type="button" onClick={onClose} aria-label="Close viewer" className={GHOST_BUTTON_SM}>
              Close
            </button>
          </div>
        </header>

        {note ? (
          <p role="status" className="border-b border-border px-4 py-1.5 font-ui text-[11px] leading-[1.4] text-muted-foreground">
            {note}
          </p>
        ) : null}

        <div
          ref={stageRef}
          data-zoom-stage="true"
          onPointerDown={onStagePointerDown}
          onPointerMove={onStagePointerMove}
          onPointerUp={endStagePan}
          onPointerCancel={endStagePan}
          onDoubleClick={resetZoom}
          onDragStart={(event) => event.preventDefault()}
          className={`min-h-0 flex-1 overflow-auto bg-muted ${
            canPan ? (panning ? "cursor-grabbing select-none" : "cursor-grab select-none") : ""
          }`}
        >
          <div className="grid min-h-full min-w-full place-items-center p-4">
            {failure ? (
              <p className="max-w-[48ch] text-center font-ui text-[13px] leading-[1.45] text-muted-foreground">
                {failure}
              </p>
            ) : source ? (
              <img
                src={source}
                alt={`Capture ${row.capture_id} at ${zoom}×`}
                draggable={false}
                style={sized}
                onLoad={(event) => {
                  const image = event.currentTarget;
                  setNatural({ w: image.naturalWidth || image.width, h: image.naturalHeight || image.height });
                }}
                onDoubleClick={resetZoom}
                title="Double-click to fit"
                className="max-w-none select-none rounded-md shadow-e2"
              />
            ) : (
              <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">Reading the stored file…</p>
            )}
          </div>
        </div>
      </div>

      {confirmOpen ? (
        <ConfirmDelete
          title="Delete this capture?"
          body="This removes the stored capture from this Mac — the image, its index row and the memory notes that cited it. It cannot be undone, and nothing is recoverable from a server."
          confirmLabel="Delete capture"
          onCancel={() => setConfirmOpen(false)}
          onConfirm={confirmDelete}
        />
      ) : null}
    </div>
  );
}
