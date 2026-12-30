import { useEffect, useMemo, useRef, useState } from "react";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import {
  CAPTURE_DELETE_FAILED_NOTICE,
  CLEAR_FAILED_NOTICE,
  CLEAR_FALLBACK_NOTICE,
  clearedStoreNotice,
  parseClearedStore,
} from "../../clearedStore";
import {
  SAMPLE_ROWS,
  formatAge,
  formatBytes,
  formatClock,
  formatDayLabel,
  formatDimensions,
  formatInsertion,
  formatScope,
  groupByDay,
  localDayKey,
  normalizeCaptureRows,
  normalizeCaptureStats,
  sameDayRows,
  sampleStats,
} from "./format";
import type { CaptureRow, CaptureStats } from "./format";
import CaptureViewer from "./CaptureViewer";
import ConfirmDelete from "./ConfirmDelete";
import { CARD_BUTTON, FOCUS_RING, GHOST_BUTTON_SM, SECONDARY_BUTTON } from "./styles";

/* ── wire commands (backend contract; every call is guarded by tauri.ts) ── */
const LOAD_LIMIT = 1000;
/* Only the newest few cards get pixels; each one is a multi-megabyte PNG the
   backend has to decode, so a burst of forty used to stall the window. */
const THUMB_LIMIT = 12;
const THUMB_MAX_PX = 480;
/* Cards mounted at once. A thousand captures in the DOM took seconds to lay
   out; the rest arrive on request. */
const RENDER_STEP = 60;

type Mode = "loading" | "ready" | "demo" | "fallback" | "error";

function SearchIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      aria-hidden="true"
      className={className}
    >
      <circle cx="11" cy="11" r="6" />
      <path d="m20 20-3.4-3.4" />
    </svg>
  );
}

function StatLine({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <span className="font-ui text-[13px] leading-[1.45] text-muted-foreground">{label}</span>
      <span className="font-mono text-[13px] font-semibold tabular-nums text-foreground">{value}</span>
    </div>
  );
}

function StatsRow({
  stats,
  rows,
  sample,
  filtered,
  paging,
  exhausted,
  onLoadOlder,
}: {
  stats: CaptureStats | null;
  rows: CaptureRow[];
  sample: boolean;
  filtered: boolean;
  paging: boolean;
  exhausted: boolean;
  onLoadOlder: () => void;
}) {
  const loaded = rows.length;
  const total = stats?.count ?? loaded;
  /* What the store holds that the window has not read yet. The count line is
     where the window already admitted it was truncated, so it is where the gap
     gets named and where the control that closes it belongs — the person
     reading "1010 captures" should not have to scroll a thousand cards to
     reach the 11th hundred. */
  const remaining = stats === null ? 0 : Math.max(total - loaded, 0);
  const countScope = (scope: string) => rows.reduce((n, row) => (row.scope === scope ? n + 1 : n), 0);

  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <section className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4">
        <h2 className="font-mono text-[11px] font-medium uppercase tracking-[0.08em] text-muted-foreground">
          Store
        </h2>
        <div className="flex flex-col gap-2">
          <StatLine label="Captures" value={stats ? String(total) : "…"} />
          <StatLine label="On disk" value={stats ? formatBytes(stats.bytes) : "…"} />
          <StatLine label="Oldest capture" value={stats ? formatAge(stats.oldest_ms) : "…"} />
        </div>
        <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">
          {sample
            ? "Sample numbers from the demo view — not your store."
            : "Read from your local capture store. Nothing leaves this Mac."}
        </p>
      </section>

      <section className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4">
        <h2 className="font-mono text-[11px] font-medium uppercase tracking-[0.08em] text-muted-foreground">
          Captures by scope
        </h2>
        <div className="flex flex-col gap-2">
          <StatLine label="Region" value={String(countScope("region"))} />
          <StatLine label="Window" value={String(countScope("window"))} />
          <StatLine label="Fullscreen" value={String(countScope("fullscreen"))} />
        </div>
        <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">
          {sample
            ? "Sample counts derived from the demo rows."
            : filtered
              ? exhausted
                ? `Counts cover every capture matching this filter — ${loaded} in total.`
                : `Counts cover the newest ${loaded} captures matching this filter.`
              : remaining > 0
                ? `Counts cover the newest ${loaded} of ${total} captures — ${remaining} older ${
                    remaining === 1 ? "capture is" : "captures are"
                  } still on disk.`
                : `Counts cover every one of your ${loaded} captures.`}
        </p>
        {!sample && !exhausted && (filtered ? loaded >= LOAD_LIMIT : remaining > 0) ? (
          <button
            type="button"
            onClick={onLoadOlder}
            disabled={paging}
            className={`${SECONDARY_BUTTON} self-start disabled:cursor-default disabled:opacity-70`}
          >
            {paging
              ? "Reading older captures…"
              : filtered
                ? `Load ${LOAD_LIMIT} older matches (next page)`
                : remaining > LOAD_LIMIT
                  ? `Load ${LOAD_LIMIT} older captures (next page)`
                  : `Load ${remaining} older ${remaining === 1 ? "capture" : "captures"}`}
          </button>
        ) : null}
      </section>
    </div>
  );
}

function CaptureCard({
  row,
  thumb,
  sample,
  onOpen,
}: {
  row: CaptureRow;
  thumb?: string;
  sample: boolean;
  onOpen: (row: CaptureRow) => void;
}) {
  const title = row.window_title?.trim() || row.app?.trim() || "Untitled capture";
  const scopeLine = `${formatScope(row.scope)}${row.app ? ` · ${row.app}` : ""}`;
  const insertion = formatInsertion(row.inserted);
  return (
    <article className="flex flex-col overflow-hidden rounded-lg border border-border bg-card transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:border-primary">
      <button
        type="button"
        data-capture-id={row.capture_id}
        onClick={() => onOpen(row)}
        title="Open at full size"
        aria-label={`Open capture ${row.capture_id} at full size`}
        className={`flex flex-1 flex-col text-left ${FOCUS_RING}`}
      >
        <div className="relative grid h-[112px] place-items-center border-b border-border bg-muted">
          {thumb ? (
            <img
              src={thumb}
              alt={`Thumbnail of capture ${row.capture_id}`}
              className="h-full w-full object-cover"
            />
          ) : (
            <span className="px-3 text-center font-mono text-[11px] leading-[1.5] text-muted-foreground">
              {sample ? "sample · no pixels" : "no preview"}
            </span>
          )}
          {sample ? (
            <span className="absolute left-2 top-2 rounded-pill border border-border bg-card px-2 py-0.5 font-mono text-[10px] font-medium uppercase tracking-[0.06em] text-muted-foreground">
              sample
            </span>
          ) : null}
        </div>
        <div className="flex flex-col gap-2 p-3">
          <span className="font-ui text-[13px] font-semibold leading-[1.4] text-foreground">{title}</span>
          {row.text_match ? (
            <span
              data-text-match
              title="Recognized screen text"
              className="rounded-md bg-muted px-2 py-1 font-mono text-[11px] leading-[1.45] text-muted-foreground"
            >
              {row.text_match}
            </span>
          ) : null}
          <span className="flex items-center justify-between gap-2 font-mono text-[11px] leading-[1.4] text-muted-foreground">
            <span className="truncate">{row.capture_id}</span>
            <span className="flex-none tabular-nums">{formatClock(row.ts_ms)}</span>
          </span>
          <span className="flex items-center justify-between gap-2 font-mono text-[11px] leading-[1.4] text-muted-foreground">
            <span className="truncate">{scopeLine}</span>
            <span className="flex-none tabular-nums">{formatDimensions(row)}</span>
          </span>
          {insertion ? (
            <span
              data-inserted="true"
              title="Where the inserted answer went"
              className="truncate font-mono text-[11px] leading-[1.4] text-muted-foreground"
            >
              {insertion}
            </span>
          ) : null}
        </div>
      </button>
    </article>
  );
}

function EmptyCard({ title, body }: { title: string; body: string }) {
  return (
    <div className="flex flex-col items-center gap-2 rounded-lg border border-dashed border-border bg-card px-5 py-10 text-center">
      <p className="font-ui text-[14px] font-semibold leading-[1.4] text-foreground">{title}</p>
      <p className="max-w-[56ch] font-ui text-[13px] leading-[1.45] text-muted-foreground">{body}</p>
    </div>
  );
}

export default function TimelineView({
  demo = false,
  reducedMotion = false,
}: {
  demo?: boolean;
  reducedMotion?: boolean;
}) {
  const isTauri = typeof window !== "undefined" && !!window.__TAURI_INTERNALS__?.invoke;
  const [mode, setMode] = useState<Mode>(demo ? "demo" : isTauri ? "loading" : "fallback");
  /* Rows live in a ref as well as state: an older page that resolves after a
     capture was inserted must dedup and reveal against the latest list, not the
     rows captured when the press happened. */
  const rowsRef = useRef<CaptureRow[]>(demo ? SAMPLE_ROWS : []);
  const [rows, setRowsState] = useState<CaptureRow[]>(rowsRef.current);
  const setRows = (next: CaptureRow[] | ((prev: CaptureRow[]) => CaptureRow[])) => {
    const value = typeof next === "function" ? next(rowsRef.current) : next;
    rowsRef.current = value;
    setRowsState(value);
  };
  const [stats, setStats] = useState<CaptureStats | null>(demo ? sampleStats(SAMPLE_ROWS) : null);
  const [reloadKey, setReloadKey] = useState(0);
  const [query, setQuery] = useState("");
  const queryText = query.trim();
  const trimmed = queryText.toLowerCase();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [viewing, setViewing] = useState<CaptureRow | null>(null);
  const [shown, setShown] = useState(RENDER_STEP);
  /* Paging: the store answers pages, and a page shorter than it asked for is
     the store saying there is nothing older left. */
  const [paging, setPaging] = useState(false);
  const [exhausted, setExhausted] = useState(false);
  const requestedRef = useRef<Set<string>>(new Set());
  /* Every reload starts a new generation; a page that was in flight when the
     store was cleared must not land on the fresh first page. */
  const generationRef = useRef(0);
  const requestReload = () => {
    generationRef.current += 1;
    setReloadKey((key) => key + 1);
  };
  /* The count came from the store, so a full first page that already holds
     every row needs no "load older" control — there is nothing to ask for. */
  const hasOlderOnDisk = queryText
    ? rows.length >= LOAD_LIMIT && !exhausted
    : stats === null
      ? true
      : stats.count > rows.length;

  useEffect(() => {
    if (demo) {
      setMode("demo");
      setRows(SAMPLE_ROWS);
      setPaging(false);
      setExhausted(false);
      return;
    }
    if (!isTauri) {
      setMode("fallback");
      return;
    }
    let active = true;
    const generation = (generationRef.current += 1);
    if (!queryText) setMode("loading");
    setPaging(false);
    setExhausted(false);

    const run = () => {
      const filter: Record<string, unknown> = { limit: LOAD_LIMIT };
      if (queryText) filter.text = queryText;
      /* Rows and store stats are one refresh pass: both requests carry the
         same generation, so a stale stats answer cannot overwrite a newer one
         and a filter change does not drop its own rows page. */
      const statsPending = invokeTauriAsync("capture_store_stats");
      statsPending?.then(
        (raw) => {
          if (!active || generation !== generationRef.current) return;
          setStats(normalizeCaptureStats(raw));
        },
        () => undefined,
      );
      const list = invokeTauriAsync("timeline_list", { filter });
      if (!list) {
        if (active && generation === generationRef.current) setMode("fallback");
        return;
      }
      list.then(
        (raw) => {
          if (!active || generation !== generationRef.current) return;
          const page = normalizeCaptureRows(raw);
          setRows(page);
          setExhausted(page.length < LOAD_LIMIT);
          setMode("ready");
        },
        () => {
          if (active && generation === generationRef.current) setMode("error");
        },
      );
    };

    let timer: number | undefined;
    if (queryText) {
      /* Debounce typing: a query is one request after the pause, and its
         generation token keeps an older answer from replacing it. */
      timer = window.setTimeout(run, 150);
    } else {
      run();
    }
    return () => {
      active = false;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [demo, isTauri, reloadKey, queryText]);

  /* The store changes while this window sits in the background — a capture
     saved to the store adds a card and moves the count — so the rows and stats
     re-read when the shell reports the window focused (`tauri://focus` follows
     the OS window, including a title-bar click that never hands the webview
     DOM focus) instead of keeping the snapshot from when it opened. */
  useEffect(() => {
    if (demo || !isTauri) return;
    let cancelled = false;
    let off: (() => void) | null = null;
    void (async () => {
      const unsubscribe = await listenTauri("tauri://focus", () => {
        if (!cancelled) requestReload();
      });
      if (cancelled) unsubscribe();
      else off = unsubscribe;
    })();
    return () => {
      cancelled = true;
      off?.();
    };
  }, [demo, isTauri]);

  const filtered = useMemo(() => {
    if (!trimmed) return rows;
    /* The shell already applied the text filter across the whole store; only
       the demo view filters its sample rows in the browser. */
    if (!demo && isTauri) return rows;
    return rows.filter((row) => {
      const haystack = [
        row.capture_id,
        row.app ?? "",
        row.window_title ?? "",
        row.text_match ?? "",
        row.scope,
        localDayKey(row.ts_ms),
        formatDayLabel(row.ts_ms),
      ]
        .join(" ")
        .toLowerCase();
      return haystack.includes(trimmed);
    });
  }, [rows, trimmed, demo, isTauri]);

  useEffect(() => {
    setShown(RENDER_STEP);
  }, [query, reloadKey]);

  const visible = useMemo(() => filtered.slice(0, shown), [filtered, shown]);
  const groups = useMemo(() => groupByDay(visible), [visible]);
  /* The day the open viewer walks. Taken from every matching row, not the
     rendered slice: the viewer may step past the cards mounted so far. */
  const viewingDay = useMemo(() => (viewing ? sameDayRows(filtered, viewing) : []), [filtered, viewing]);

  /* Thumbnails: only the newest THUMB_LIMIT matching cards ever fetch pixels;
     the rest keep the placeholder, and the line below says so plainly. */
  const thumbTargets = useMemo(() => filtered.slice(0, THUMB_LIMIT).map((row) => row.capture_id), [filtered]);
  const thumbSignature = thumbTargets.join(",");
  useEffect(() => {
    if (demo || !isTauri) return;
    let active = true;
    const wanted = thumbTargets.filter((id) => !requestedRef.current.has(id));
    if (wanted.length === 0) return;
    /* One at a time: twelve decodes in parallel saturated every core and made
       the window stutter worse than the wait. */
    (async () => {
      for (const id of wanted) {
        if (!active) return;
        requestedRef.current.add(id);
        const pending = invokeTauriAsync("capture_thumbnail", { captureId: id, maxPx: THUMB_MAX_PX });
        if (!pending) continue;
        try {
          const raw = await pending;
          if (!active) return;
          if (typeof raw === "string" && raw.startsWith("data:image/")) {
            setThumbs((prev) => (prev[id] ? prev : { ...prev, [id]: raw }));
          }
        } catch {
          /* a deleted capture or a failed decode keeps the placeholder */
        }
      }
    })();
    return () => {
      active = false;
    };
  }, [thumbTargets, thumbSignature, demo, isTauri]);

  /* Older captures are one more page at the offset already on screen. The rows
     arrive newest-first, so appending keeps the day groups in order; a page that
     comes back short ends the list instead of asking again. */
  const loadOlder = () => {
    if (paging || exhausted || !hasOlderOnDisk) return;
    const generation = generationRef.current;
    const filter: Record<string, unknown> = {
      limit: LOAD_LIMIT,
      offset: rowsRef.current.length,
    };
    if (queryText) filter.text = queryText;
    const pending = invokeTauriAsync("timeline_list", { filter });
    if (!pending) return;
    setPaging(true);
    pending.then(
      (raw) => {
        if (generation !== generationRef.current) return;
        const older = normalizeCaptureRows(raw);
        const current = rowsRef.current;
        const seen = new Set(current.map((row) => row.capture_id));
        const fresh = older.filter((row) => !seen.has(row.capture_id));
        if (fresh.length > 0) {
          const next = [...current, ...fresh].sort((a, b) => b.ts_ms - a.ts_ms);
          setRows(next);
          /* Reveal the page just read through to its last row, so a press on
             the count-row control does not hide the loaded captures behind a
             thousand "Show more" steps. */
          setShown((n) => Math.max(n, next.length));
        }
        if (older.length < LOAD_LIMIT) setExhausted(true);
        setPaging(false);
      },
      () => {
        if (generation !== generationRef.current) return;
        setNotice("Could not read older captures. Nothing was changed.");
        setPaging(false);
      },
    );
  };

  const handleConfirmDelete = () => {
    setConfirmOpen(false);
    if (demo) {
      setNotice("Sample view — nothing on disk was touched.");
      return;
    }
    const pending = invokeTauriAsync("capture_delete_all");
    if (!pending) {
      setNotice("Not running in the app — there is no local store to clear.");
      return;
    }
    pending.then(
      (raw) => {
        const cleared = parseClearedStore(raw);
        setNotice(cleared ? clearedStoreNotice(cleared) : CLEAR_FALLBACK_NOTICE);
        requestReload();
      },
      () => {
        setNotice(CLEAR_FAILED_NOTICE);
        /* clear_local_store deletes the captures before opening the memory
           store, so a failure can already have removed them; re-read instead
           of leaving rows that are gone on screen. */
        requestReload();
      },
    );
  };

  const rootClass = `mx-auto flex w-full max-w-[980px] flex-col gap-6 p-8${
    reducedMotion ? " reduced-motion" : ""
  }`;

  const header = (
    <header className="flex flex-col gap-1.5">
      <h1 className="font-ui text-[22px] font-bold leading-[1.2] tracking-[-0.02em] text-foreground">
        Your captures are the source.
      </h1>
      <p className="max-w-[66ch] font-ui text-[14px] leading-[1.5] text-muted-foreground">
        Ask a question and Ruoxi answers from what you saved — with the exact region or window it came from attached
        to the answer. Everything on this screen lives on the machine; the timeline is the proof, not a sync log.
      </p>
    </header>
  );

  if (mode === "fallback" || mode === "error") {
    return (
      <div className={rootClass}>
        {header}
        <EmptyCard
          title={mode === "error" ? "Couldn’t read the local store." : "This screen reads your local capture store."}
          body={
            mode === "error"
              ? "The timeline command didn’t answer, so nothing is shown. Nothing was changed — reopen this window, or add ?demo=1 to review the surface with labelled sample rows."
              : "Open it from the Ruoxi desktop app to see your captures. In the browser there is no store to read — no sample rows appear unless you open this view with ?view=timeline&demo=1."
          }
        />
      </div>
    );
  }

  return (
    <div className={rootClass}>
      {header}

      {demo ? (
        <p className="rounded border border-dashed border-border px-3 py-2 font-mono text-[11px] leading-[1.45] text-muted-foreground">
          Sample view (?demo=1) — representative rows for review. Nothing here is read from or written to a real
          store.
        </p>
      ) : null}

      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-2 rounded-pill border border-border bg-card py-1.5 pl-3 pr-1.5 shadow-e1">
          <SearchIcon className="h-[15px] w-[15px] flex-none text-muted-foreground" />
          <input
            type="text"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Filter by app, window, capture id, day, or screen text…"
            aria-label="Filter captures"
            spellCheck={false}
            autoComplete="off"
            className={`min-w-0 flex-1 border-0 bg-transparent font-mono text-[13px] text-foreground placeholder:text-muted-foreground ${FOCUS_RING}`}
          />
          {query ? (
            <button type="button" onClick={() => setQuery("")} aria-label="Clear filter" className={GHOST_BUTTON_SM}>
              clear
            </button>
          ) : null}
        </div>
        <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">
          Searches app, window, capture id, day, and recognized screen text across your whole local store as you type.
        </p>
      </div>

      <StatsRow
        stats={stats}
        rows={rows}
        sample={demo}
        filtered={queryText.length > 0}
        paging={paging}
        exhausted={exhausted}
        onLoadOlder={loadOlder}
      />

      <div className="flex flex-col gap-6" role="region" aria-label="Capture timeline">
        {mode === "loading" ? (
          <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">Reading the local store…</p>
        ) : rows.length === 0 && !trimmed ? (
          <EmptyCard
            title="Nothing captured yet."
            body="Save something and it lands here — the timeline is the proof, not a sync log. Until then, there is nothing to show."
          />
        ) : filtered.length === 0 ? (
          <EmptyCard title="Nothing matches that filter." body="Clear the filter to see every capture again." />
        ) : (
          <>
            {filtered.length > THUMB_LIMIT ? (
              <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">
                Showing {THUMB_LIMIT} of {filtered.length} matching captures with thumbnails — newest first.
              </p>
            ) : null}
            {groups.map((group) => (
              <section key={group.key} className="flex flex-col gap-3">
                <h2 className="font-mono text-[11px] font-medium tracking-[0.08em] text-muted-foreground">
                  {group.label}
                </h2>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3">
                  {group.rows.map((row) => (
                    <CaptureCard
                      key={row.capture_id}
                      row={row}
                      thumb={thumbs[row.capture_id]}
                      sample={demo}
                      onOpen={setViewing}
                    />
                  ))}
                </div>
              </section>
            ))}
            {filtered.length > visible.length ? (
              <button
                type="button"
                onClick={() => setShown((n) => n + RENDER_STEP)}
                className={`${SECONDARY_BUTTON} self-center`}
              >
                Show {Math.min(RENDER_STEP, filtered.length - visible.length)} more of {filtered.length}
              </button>
            ) : !demo && isTauri && rows.length > 0 && !exhausted && hasOlderOnDisk ? (
              <button
                type="button"
                onClick={loadOlder}
                disabled={paging}
                className={`${SECONDARY_BUTTON} self-center disabled:cursor-default disabled:opacity-70`}
              >
                {paging ? "Reading older captures…" : "Load older captures"}
              </button>
            ) : null}
          </>
        )}
      </div>

      {notice ? (
        <p role="status" className="rounded border border-border bg-muted px-3 py-2 font-ui text-[13px] leading-[1.45] text-muted-foreground">
          {notice}
        </p>
      ) : null}

      <section className="flex flex-col gap-3 rounded-xl border border-border bg-card p-5 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex max-w-[60ch] flex-col gap-1">
          <h2 className="font-ui text-[17px] font-semibold leading-[1.3] tracking-[-0.01em] text-foreground">
            Delete everything
          </h2>
          <p className="font-ui text-[13px] leading-[1.45] text-muted-foreground">
            Removes every stored capture from this Mac. There is no cloud copy to fall back on — which is the point,
            and why this needs typing.
          </p>
          {demo ? (
            <p className="font-mono text-[11px] leading-[1.45] text-muted-foreground">
              Sample view — confirming only previews the dialog.
            </p>
          ) : null}
        </div>
        <button type="button" onClick={() => setConfirmOpen(true)} className={`${CARD_BUTTON} h-9 px-3.5`}>
          Delete all captures…
        </button>
      </section>

      {confirmOpen ? (
        <ConfirmDelete
          title={
            (stats?.count ?? rows.length) === 0
              ? "Delete all captures?"
              : `Delete all ${stats?.count ?? rows.length} capture${(stats?.count ?? rows.length) === 1 ? "" : "s"}?`
          }
          body="This removes every stored capture from this Mac. It cannot be undone, and nothing is recoverable from a server."
          confirmLabel="Delete all"
          onCancel={() => setConfirmOpen(false)}
          onConfirm={handleConfirmDelete}
        />
      ) : null}

      {viewing ? (
        <CaptureViewer
          row={viewing}
          day={viewingDay}
          onShow={setViewing}
          onClose={() => setViewing(null)}
          onDeleteFailed={() => {
            /* capture_delete calls the internal forget_capture, which deletes
               the capture before sweeping memory refs, so a rejection can
               mean the row is gone and the note is not marked. Close the
               dialog, re-read the store and say what we actually know
               instead of claiming nothing was removed. */
            setViewing(null);
            setNotice(CAPTURE_DELETE_FAILED_NOTICE);
            requestReload();
          }}
          onDeleted={(row) => {
            /* The viewer deleted the frame it was showing: drop that card so
               the list matches the store, and say what happened rather than
               leave a hole nobody explained. */
            setViewing(null);
            setRows((prev) => prev.filter((candidate) => candidate.capture_id !== row.capture_id));
            /* A delete changes the store's count, so the line that names what
               is left must follow it instead of offering a capture that is gone
               (or a load control that has nothing to ask for). */
            setStats((prev) =>
              prev === null
                ? prev
                : {
                    count: Math.max(prev.count - 1, 0),
                    bytes: Math.max(prev.bytes - row.bytes, 0),
                    oldest_ms: prev.oldest_ms,
                  },
            );
            invokeTauriAsync("capture_store_stats")?.then(
              (raw) => setStats(normalizeCaptureStats(raw)),
              () => undefined,
            );
            setNotice("Capture deleted from this Mac. Nothing left the machine.");
          }}
        />
      ) : null}
    </div>
  );
}
