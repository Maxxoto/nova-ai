#!/usr/bin/env node
/**
 * Capture a PRD's evidence image from the shipping UI.
 *
 *   pnpm --dir shell/ui dev                                    # one process
 *   node shell/ui/scripts/capture-design-screens.mjs \
 *     --only meeting --out docs/evidence/2026-12-10/meeting-secretary
 *
 * `LOOP.md` *Visual evidence* is the rule this serves: a requirement the user
 * can see is proven by the image, not by a sentence about one. The pages are the
 * real Vite build — the same components the shell loads — driven through the
 * dev-QA query parameters `App.tsx` already reads (`?view=`, `?state=`,
 * `?meeting=`, `?vault=`). Nothing here is a mock of the UI.
 *
 * Groups (`--only`), one file each:
 *   meeting → ui-meeting-indicator.png — the panel recording a call in the dawn
 *             theme and in the night theme, beside the Settings row that picks
 *             the Obsidian vault (`docs/prd/meeting-secretary.md`, R9).
 *   notice  → ui-meeting-notice.png — the meeting prompt and the running
 *             indicator, each in the dawn theme and in the night theme
 *             (`docs/prd/notice-a-meeting.md`, R7).
 *   meeting-pill → ui-meeting-pill.png — the running meeting pill with a real
 *             Meet title, elapsed clock and glyph Stop control, in the dawn
 *             and night themes (`docs/prd/read-the-meeting-pill.md`, R3).
 *   timeline → ui-timeline.png — the timeline past its first page: the count
 *             line before and after the older rows are read, beside a day
 *             older than the newest thousand (`docs/prd/reach-the-older-captures.md`,
 *             R4). The browser has no Rust store behind the window, so the
 *             group seeds one through the same `__TAURI_INTERNALS__.invoke`
 *             boundary the e2e harness stubs; the view and its paging are the
 *             shipping ones.
 *   capture-text → ui-capture-text.png — the timeline after typing a query
 *             that matches one capture by metadata and one older capture only
 *             by its recognized screen text, with the excerpt visible on the
 *             card, in the dawn and night themes
 *             (`docs/prd/find-a-capture-by-its-text.md`, R5). The browser has
 *             no Rust store, so the group seeds one through the same
 *             `__TAURI_INTERNALS__.invoke` boundary the e2e harness stubs; the
 *             timeline, the search box and the excerpt are the shipping
 *             components.
 *   store-views → ui-store-views.png — the timeline after a capture arrives
 *             while the window is open and the window regains focus: the
 *             `STORE` card, the `CAPTURES BY SCOPE` caption and the rendered
 *             cards all count the same store, in the dawn and night themes
 *             (`docs/prd/keep-the-store-views-current.md`, R3). The browser has
 *             no Rust store or shell focus event, so the group seeds the store
 *             and emits `tauri://focus` through the same invoke/event boundary
 *             the e2e harness stubs; the timeline and its cards are the
 *             shipping components.
 *   language → ui-language-row.png — the Settings speech-to-text row: the
 *             language a transcript is taken in, the English-only mark on
 *             Parakeet before it is picked, and the refusal when the pinned
 *             language and the selected model disagree
 *             (`docs/prd/transcribe-my-language.md`, R6). The browser has no
 *             shell behind the window, so the group seeds `stt_catalog` and
 *             `get_settings` through the same invoke boundary; the row and its
 *             words are the shipping `SttRow`.
 *   answer-length → ui-answer-length.png — Settings → Voice and answers with
 *             Answer length on `Normal`, so the switch and the help line beside
 *             it are read together (`docs/prd/make-the-answer-length-count.md`,
 *             R4). The browser has no shell behind the window, so the group
 *             seeds the saved `answer_length` through the same invoke boundary;
 *             the section and its words are the shipping `SettingsWindow`.
 *   brain-settings → ui-brain-settings.png — Settings → Models' Brain section
 *             with the saved sidecar command and arguments fields and the Save
 *             control in the dawn theme
 *             (`docs/prd/configure-the-brain-sidecar.md`, R4). The browser has
 *             no shell behind the window, so the group seeds the saved
 *             `sidecar_command` and `sidecar_args` through the same invoke
 *             boundary; the Brain rows are the shipping `SettingsWindow`.
 *   brain-running → ui-panel.png — the result panel keeping its answer with no
 *             resting banner beside Settings → Voice and answers with Answer
 *             length on `Normal`, in the dawn and night themes
 *             (`docs/prd/keep-the-brain-running-on-setting-changes.md`, R3).
 *             The browser has no shell listener to toggle, so the panel's
 *             dev-QA `?state=complete` query seeds the running link and the
 *             group seeds the saved `answer_length` through the same invoke
 *             boundary; the panel, its answer and the switch are the shipping
 *             components.
 *   live-context → ui-live-context.png — the panel answering from the live
 *             buffer: its context row naming the window and the seconds used
 *             (`Terminal — last 40 s`) in place of the capture chip, in the
 *             dawn theme and in the night theme (`docs/prd/live-companion.md`,
 *             R7). The browser has no live buffer, so the row comes from the
 *             panel's dev-QA `?live_context=` query; the row and the panel are
 *             the shipping `ContextRow` and `ResultPanel`.
 *   default-scope → ui-default-scope.png — the result panel's context row for
 *             both values of Settings' Default capture scope: the active
 *             window, then the whole screen
 *             (`docs/prd/honour-the-default-scope.md`, R6). The row is the
 *             shipping `ContextRow`; the scope comes from the panel's dev-QA
 *             `?scope=` query, because a browser has no screen to capture.
 *   viewer → ui-viewer.png — the capture viewer open on a region capture at
 *             fit, then at 4× (`docs/prd/zoom-a-capture.md`, R6). The browser
 *             has no capture store, so the group seeds one row and its stored
 *             frame through the same invoke boundary the viewer's test stubs;
 *             the viewer and its zoom are the shipping `CaptureViewer`.
 *   zoom-pan → ui-zoom-pan.png — the capture viewer at 4× after a
 *             primary-button pointer drag pans an overflowing stored frame to
 *             its lower-right region (`docs/prd/pan-a-zoomed-capture.md`, R3).
 *             The browser has no capture store, so the group seeds one row and
 *             its stored frame through the same invoke boundary the viewer's
 *             test stubs; the viewer, its drag-pan and its scroll offsets are
 *             the shipping `CaptureViewer`.
 *   store-policy → ui-store-policy.png — Settings → Privacy with the cap and the
 *             `Keep captures` window both off their defaults, so the two
 *             controls are legible beside the store's size and the `Delete
 *             all…` button (`docs/prd/set-the-store-policy.md`, R4). The
 *             browser has no shell behind the window, so the group seeds
 *             `get_settings` and `capture_store_stats` through the same invoke
 *             boundary; the row and its words are the shipping
 *             `SettingsWindow`.
 *   research → ui-research-brief.png — a research job in the panel: the plan it
 *             wrote before its first search with the step in flight, then the
 *             finished brief with its Sources list, each in the dawn theme and
 *             in the night theme (`docs/prd/research-assistant.md`, R8). The
 *             shell owns the job, so the group supplies what it would report
 *             through the panel's dev-QA query parameters; the view, the step
 *             caption and the brief are the shipping `ResultPanel`.
 *   pause   → ui-captures-paused.png — the panel with its `captures paused`
 *             chip and the skipped-context line of an ask sent without a
 *             capture, beside the one-line refusal note
 *             (`docs/prd/honour-the-pause-switch.md`, R7). The browser has no
 *             tray switch, so the panel's dev-QA `?pause=1` query seeds the
 *             paused state; the note's words are the shell's own reason.
 *   resting → ui-resting-banner.png — the panel with the brain link down, in
 *             both phases and both themes: the coming-back phase with its
 *             action disabled, and the stopped phase with the live `Restart`,
 *             each above the answer it must not take away
 *             (`docs/prd/bring-the-brain-back.md`, R5). A browser has no child
 *             process to kill, so the link is seeded through the panel's
 *             dev-QA `?resting=` query; the banner and the panel are the
 *             shipping components.
 *   annotations → ui-annotations-row.png — Settings → Annotations with the
 *             colour, stroke width and lifetime pickers showing a saved
 *             non-default style (`docs/prd/annotate-the-screen.md`, R5). The
 *             browser has no shell behind the window, so the group seeds
 *             `get_settings` through the same invoke boundary; the section and
 *             its words are the shipping `SettingsWindow`.
 *   meeting-summary → ui-meeting-summary.png — Settings → Meetings with the
 *             `Meeting context summary` switch on and off in the dawn and night
 *             themes (`docs/prd/offer-the-meeting-summary-switch.md`, R3). The
 *             browser has no shell behind the window, so the group seeds
 *             `get_settings` through the same invoke boundary; the vault row,
 *             the switch and its help line are the shipping `SettingsWindow`.
 *   safe-insert → ui-safe-insert.png — the result panel after clicking Insert
 *             when the write is refused with `TextUnchanged`, beside a real
 *             screenshot of the captured app's untouched target text
 *             (`docs/prd/write-the-answer-safely.md`, R4). The browser has no
 *             shell, so the group drives the shipping `ResultPanel` through the
 *             same event/invoke boundary the e2e harness uses and takes the
 *             target window shot through `--target-shot <png>`.
 *   panel-error → ui-panel-error.png — the panel error banner carrying the
 *             shell's own corrupt-model refusal sentence, with the capture-safe
 *             detail line and Retry (`docs/prd/show-the-panel-refusal.md`, R4).
 *             The browser has no shell, so the group drives the shipping
 *             `App`/`ResultPanel` through the same event/invoke boundary the
 *             e2e harness uses and emits `panel:capture` then `panel:error`.
 *
 * The tiles are composed into one PNG with `@resvg/resvg-js` (already a dev
 * dependency) so the PRD embeds a single image, and the panel's clock is frozen
 * at a fixed instant so the capture does not race the wall clock.
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

import { Resvg } from "@resvg/resvg-js";
import { chromium } from "@playwright/test";

const PANEL_SIZE = { width: 480, height: 640 };
const SETTINGS_SIZE = { width: 980, height: 900 };
const BACKGROUND = "#e8e2d6";
const PAD = 28;
const GAP = 22;

/** A fixed meeting clock: started 14 min 5 s before the shot is taken. */
const MEETING_STARTED_MS = 1_767_000_000_000;
const MEETING_AT_MS = MEETING_STARTED_MS + (14 * 60 + 5) * 1000;

/* The notice windows are sized to their card and their pill — `PROMPT_W`/`PROMPT_H`
   and `INDICATOR_W`/`INDICATOR_H` in `shell/src-tauri/src/meeting_notice.rs` — so the
   shot's viewport is the window the shell would raise, not a wider one that would
   leave the card stretched. */
const PROMPT_SIZE = { width: 340, height: 148 };
const PILL_SIZE = { width: 420, height: 52 };
const PROMPT_TITLE = "Meet with Andi";
const PROMPT_RULE = "Google Meet";

function parseArgs(argv) {
  const args = { only: null, out: null, baseUrl: "http://localhost:5173", targetShot: null };
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i];
    const next = argv[i + 1];
    if (flag === "--only") args.only = next;
    else if (flag === "--out") args.out = next;
    else if (flag === "--base-url") args.baseUrl = next;
    else if (flag === "--target-shot") args.targetShot = next;
    else if (flag === "--help" || flag === "-h") {
      process.stdout.write(
        "usage: capture-design-screens.mjs --only <group> --out <dir> [--base-url <url>] [--target-shot <png>]\n",
      );
      process.exit(0);
    } else {
      process.stderr.write(`capture: unknown argument '${flag}'\n`);
      process.exit(2);
    }
    i += 1;
  }
  if (!args.only || !args.out) {
    process.stderr.write("capture: --only <group> and --out <dir> are required\n");
    process.exit(2);
  }
  return args;
}

function url(base, query) {
  return `${base.replace(/\/$/, "")}/?${new URLSearchParams(query).toString()}`;
}

/** One element of one page, at 2x, with the dev-QA selection applied. */
async function shot(browser, { baseUrl, query, selector, colorScheme, size, transparent = false }) {
  const page = await browser.newPage({
    viewport: size,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  try {
    const response = await page.goto(url(baseUrl, query), { waitUntil: "networkidle" });
    if (!response || !response.ok()) {
      throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
    }
    const target = page.locator(selector).first();
    await target.waitFor({ state: "visible", timeout: 15_000 });
    /* The panel rises in over 200 ms and the fonts settle after it; a shot taken
       before that is a blur, not the UI. */
    await page.waitForTimeout(400);
    /* The notice windows paint no page of their own — in the app they are
       transparent windows over the desktop. Without `omitBackground` a dark
       shot keeps the browser's own dark canvas and the tile arrives as a black
       rectangle instead of the card the user would see. */
    return await target.screenshot({ omitBackground: transparent });
  } finally {
    await page.close();
  }
}

function base64(png) {
  return png.toString("base64");
}

/** Stack the tiles into one image: the panels side by side, the row beneath. */
function compose({ top, bottom }) {
  return composeRows(bottom ? [top, [bottom]] : [top]);
}

/** One image from rows of tiles: each row side by side, rows centred and stacked. */
function composeRows(rows) {
  const rowWidths = rows.map((row) =>
    row.reduce((sum, png, index) => sum + readWidth(png) + (index === 0 ? 0 : GAP), 0),
  );
  const rowHeights = rows.map((row) => Math.max(...row.map(readHeight)));
  const contentWidth = Math.max(...rowWidths);
  const width = contentWidth + PAD * 2;
  const height = PAD * 2 + rowHeights.reduce((sum, row) => sum + row, 0) + GAP * (rows.length - 1);

  const images = [];
  let y = PAD;
  rows.forEach((row, index) => {
    let x = PAD + Math.round((contentWidth - rowWidths[index]) / 2);
    for (const png of row) {
      images.push({
        png,
        x,
        y: y + Math.round((rowHeights[index] - readHeight(png)) / 2),
        w: readWidth(png),
        h: readHeight(png),
      });
      x += readWidth(png) + GAP;
    }
    y += rowHeights[index] + GAP;
  });

  const tiles = images
    .map(
      (tile) =>
        `<image x="${tile.x}" y="${tile.y}" width="${tile.w}" height="${tile.h}" ` +
        `href="data:image/png;base64,${base64(tile.png)}"/>`,
    )
    .join("\n  ");
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" ` +
    `viewBox="0 0 ${width} ${height}">\n  ` +
    `<rect width="${width}" height="${height}" fill="${BACKGROUND}"/>\n  ${tiles}\n</svg>`;

  return new Resvg(svg, { fitTo: { mode: "original" } }).render().asPng();
}

/** PNG width/height, read from the IHDR chunk — no image library needed. */
function readWidth(png) {
  return png.readUInt32BE(16);
}

function readHeight(png) {
  return png.readUInt32BE(20);
}

/* ── the timeline, seeded past one page ──
   In the app the window asks the Rust store for each page; in the browser there
   is no store, so the group seeds one through the same invoke boundary the e2e
   harness stubs (`shell/ui/e2e/timeline.spec.ts`). Only the rows are supplied —
   the view, the paging and the count line are the shipping components. */
const TIMELINE_SIZE = { width: 1040, height: 760 };
/** `LOAD_LIMIT` in `TimelineView.tsx`: the page the window asks for. */
const TIMELINE_PAGE = 1000;
const TIMELINE_TOTAL = TIMELINE_PAGE + 10;
/** Fixed clock, so a day header never depends on the day the capture runs.
 *  `cap-999` lands exactly on a local midnight and rows older than it step ten
 *  minutes back into the previous local day, so `cap-1000` starts the older
 *  day in any timezone instead of only on UTC+7. */
const TIMELINE_ANCHOR = new Date(2026, 11, 1, 0, 0, 0).getTime() + 999 * 600_000;

/** A store of `count` rows, newest first, one capture every ten minutes. */
function timelineStore(count) {
  return Array.from({ length: count }, (_, index) => ({
    capture_id: `cap-${index}`,
    ts_ms: TIMELINE_ANCHOR - index * 600_000,
    scope: "region",
    app: "Safari",
    window_title: `Capture ${index}`,
    w_px: 800,
    h_px: 600,
    scale: 2,
    bytes: 120_000,
  }));
}

/** The timeline window at 2x, answering `timeline_list` from a seeded store.
 *  A row's `ocr_text` is test-only seed data: a `text` filter matches it like
 *  the Rust store does and returns `text_match` for a screen-text hit. */
async function openTimeline(browser, { baseUrl, rows, colorScheme = "light", size = TIMELINE_SIZE }) {
  const page = await browser.newPage({
    viewport: size,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ rows }) => {
      const answer = (filter) => {
        const text = typeof filter.text === "string" ? filter.text.trim().toLowerCase() : "";
        const matching = text
          ? rows.filter((row) =>
              [row.capture_id, row.app, row.window_title, row.ocr_text ?? ""].some((value) =>
                (value ?? "").toLowerCase().includes(text),
              ),
            )
          : rows;
        const offset = typeof filter.offset === "number" ? filter.offset : 0;
        const limit = typeof filter.limit === "number" ? filter.limit : matching.length;
        return matching.slice(offset, offset + limit).map((row) => {
          const ocr = row.ocr_text;
          const text_match =
            text && ocr && ocr.toLowerCase().includes(text) ? ocr : undefined;
          const base = {
            capture_id: row.capture_id,
            ts_ms: row.ts_ms,
            scope: row.scope,
            app: row.app,
            window_title: row.window_title,
            w_px: row.w_px,
            h_px: row.h_px,
            scale: row.scale,
            bytes: row.bytes,
            ...(row.inserted ? { inserted: row.inserted } : {}),
          };
          return text_match ? { ...base, text_match } : base;
        });
      };
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd, args) => {
          if (cmd === "timeline_list") {
            const filter = (args && args.filter) || {};
            return answer(filter);
          }
          if (cmd === "capture_store_stats") {
            return {
              count: rows.length,
              bytes: rows.reduce((sum, row) => sum + row.bytes, 0),
              oldest_ms: rows.length > 0 ? rows[rows.length - 1].ts_ms : null,
            };
          }
          return null;
        },
      };
    },
    { rows },
  );
  const response = await page.goto(url(baseUrl, { view: "timeline" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  return page;
}

/** The rows the timeline-search capture seeds: one capture that matches the
 *  query in its window title, one older capture that matches only in its
 *  recognized screen text, and one unrelated row that the search drops. */
const CAPTURE_TEXT_ROWS = [
  {
    capture_id: "cap-verify-checklist",
    ts_ms: new Date(2026, 11, 9, 14, 2, 0).getTime(),
    scope: "window",
    app: "Notes",
    window_title: "Verification checklist",
    w_px: 1280,
    h_px: 820,
    scale: 2,
    bytes: 284_620,
    ocr_text: "Review the checklist before release",
  },
  {
    capture_id: "cap-build-log",
    ts_ms: new Date(2026, 11, 8, 11, 40, 0).getTime(),
    scope: "window",
    app: "Terminal",
    window_title: "Build log",
    w_px: 1200,
    h_px: 800,
    scale: 2,
    bytes: 188_410,
    ocr_text: "ERROR: verification token expired while refreshing session",
  },
  {
    capture_id: "cap-invoice",
    ts_ms: new Date(2026, 11, 7, 9, 15, 0).getTime(),
    scope: "region",
    app: "Preview",
    window_title: "Invoice 2041",
    w_px: 920,
    h_px: 540,
    scale: 2,
    bytes: 104_400,
    ocr_text: "Total due 42.00 USD",
  },
];

/** One timeline at `colorScheme` with `verification` typed into the search box. */
async function captureTimelineText(browser, { baseUrl, colorScheme }) {
  const page = await openTimeline(browser, {
    baseUrl,
    rows: CAPTURE_TEXT_ROWS,
    colorScheme,
    size: { width: TIMELINE_SIZE.width, height: 1080 },
  });
  try {
    await page.getByText("Verification checklist", { exact: true }).waitFor({
      state: "visible",
      timeout: 15_000,
    });
    await page.getByLabel("Filter captures").fill("verification");
    const ocrCard = page.locator('[data-capture-id="cap-build-log"]');
    await ocrCard.waitFor({ state: "visible", timeout: 15_000 });
    await page.locator('[data-text-match]').waitFor({ state: "visible", timeout: 15_000 });
    await page.locator('[data-capture-id="cap-verify-checklist"]').waitFor({
      state: "visible",
      timeout: 15_000,
    });
    await page.mouse.move(1, 1);
    await page.waitForTimeout(400);
    return await page.screenshot();
  } finally {
    await page.close();
  }
}

/** The timeline after a capture arrives while the window is open and the
 *  window regains focus (`docs/prd/keep-the-store-views-current.md`, R3).
 *  The browser has no Rust store or shell focus event, so the store and the
 *  `tauri://focus` event come through the same invoke/event boundary the e2e
 *  harness stubs; the timeline, its stats cards and its capture cards are the
 *  shipping components. */
async function captureStoreViews(browser, { baseUrl, colorScheme }) {
  const page = await browser.newPage({
    viewport: { width: TIMELINE_SIZE.width, height: 1080 },
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(() => {
    const anchor = Date.UTC(2026, 11, 24, 12, 0, 0);
    const rows = Array.from({ length: 5 }, (_, index) => ({
      capture_id: `cap_${String(index + 1).padStart(2, "0")}`,
      ts_ms: anchor - index * 60_000,
      scope: index % 2 === 0 ? "window" : "region",
      app: index % 2 === 0 ? "Safari" : "Notes",
      window_title: `Capture ${index + 1}`,
      w_px: 800,
      h_px: 600,
      scale: 2,
      bytes: 120_000,
    }));
    const stub = { rows, focusListening: false };
    const callbacks = new Map();
    const listeners = new Map();
    let nextId = 1;
    window.__STORE_VIEWS_CAPTURE_STUB__ = stub;
    window.__emitTauri = (event, payload) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ payload });
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd, args) => {
        if (cmd === "plugin:event|listen") {
          const event = String((args && args.event) || "");
          const list = listeners.get(event) ?? [];
          list.push(Number(args && args.handler));
          listeners.set(event, list);
          if (event === "tauri://focus") stub.focusListening = true;
          return nextId++;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "timeline_list") {
          const filter = (args && args.filter) || {};
          const text = typeof filter.text === "string" ? filter.text.trim().toLowerCase() : "";
          const matching = text
            ? rows.filter((row) =>
                [row.capture_id, row.app, row.window_title].some((value) =>
                  value.toLowerCase().includes(text),
                ),
              )
            : rows;
          const offset = typeof filter.offset === "number" ? filter.offset : 0;
          const limit = typeof filter.limit === "number" ? filter.limit : matching.length;
          return matching.slice(offset, offset + limit).map((row) => ({ ...row }));
        }
        if (cmd === "capture_store_stats") {
          return {
            count: rows.length,
            bytes: rows.reduce((sum, row) => sum + row.bytes, 0),
            oldest_ms: rows.length > 0 ? rows[rows.length - 1].ts_ms : null,
          };
        }
        if (cmd === "capture_thumbnail") return null;
        return null;
      },
    };
  });
  try {
    const response = await page.goto(url(baseUrl, { view: "timeline" }), {
      waitUntil: "networkidle",
    });
    if (!response || !response.ok()) {
      throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
    }
    await page.getByText("Capture 1", { exact: true }).waitFor({
      state: "visible",
      timeout: 15_000,
    });
    await page.waitForFunction(
      () => window.__STORE_VIEWS_CAPTURE_STUB__?.focusListening === true,
      undefined,
      { timeout: 15_000 },
    );

    /* A capture saved elsewhere lands in the store while Timeline is open;
       focusing the window re-reads rows and stats in one pass. */
    await page.evaluate(() => {
      const stub = window.__STORE_VIEWS_CAPTURE_STUB__;
      stub.rows.unshift({
        capture_id: "cap_06",
        ts_ms: Date.UTC(2026, 11, 24, 12, 1, 0),
        scope: "window",
        app: "Terminal",
        window_title: "New capture",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 140_000,
      });
      window.__emitTauri("tauri://focus");
    });

    await page.locator('[data-capture-id="cap_06"]').waitFor({
      state: "visible",
      timeout: 15_000,
    });
    const storeCard = page.locator("section", {
      has: page.getByRole("heading", { name: "Store" }),
    });
    await storeCard.getByText("6", { exact: true }).waitFor({
      state: "visible",
      timeout: 15_000,
    });
    await page
      .getByText("Counts cover every one of your 6 captures.")
      .waitFor({ state: "visible", timeout: 15_000 });
    await page.mouse.move(1, 1);
    await page.waitForTimeout(400);
    return await page.screenshot();
  } finally {
    await page.close();
  }
}

/* ── the speech-to-text language row ──
   In the app the shell answers `stt_catalog` and `get_settings`; in the browser
   there is no shell, so the group seeds those two commands through the same
   `__TAURI_INTERNALS__.invoke` boundary the e2e harness stubs
   (`shell/ui/e2e/timeline.spec.ts`). The catalog rows and the saved
   `stt_language` are the only supplied values — the language tag, the
   English-only mark and the refusal sentence are the shipping `SttRow`. */
const LANGUAGE_MODELS = [
  {
    id: "whisper-base-q5",
    kind: "stt",
    family: "whisper",
    name: "Whisper Base",
    file: "ggml-base-q5_1.bin",
    size_bytes: 59_707_625,
    zh: "marginal",
    note: "RFC-0004 default for M1 bring-up",
    languages: ["auto", "en", "id"],
    cpu_p50_ms: 536,
    downloaded: true,
  },
  {
    id: "whisper-small-q5",
    kind: "stt",
    family: "whisper",
    name: "Whisper Small",
    file: "ggml-small-q5_1.bin",
    size_bytes: 190_085_487,
    zh: "decent",
    note: "quality option; larger RAM envelope",
    languages: ["auto", "en", "id"],
    cpu_p50_ms: 1435,
    downloaded: false,
  },
  {
    id: "whisper-large-v3-turbo-q5",
    kind: "stt",
    family: "whisper",
    name: "Whisper Large v3 Turbo",
    file: "ggml-large-v3-turbo-q5_0.bin",
    size_bytes: 574_041_195,
    zh: "good",
    note: "largest multilingual model here; 574 MB download",
    languages: ["auto", "en", "id"],
    // The one row `models.rs` measures, so the one whose cost is stated
    // (`docs/prd/offer-whisper-large-v3-turbo.md`, R2 and R6).
    resident_mb: 101.5,
    cpu_p50_ms: 7031,
    downloaded: false,
  },
  {
    id: "parakeet-tdt-0.6b",
    kind: "stt",
    family: "parakeet",
    name: "Parakeet 0.6B",
    file: "ggml-parakeet-tdt-0.6b-v2-q5_0.bin",
    size_bytes: 474_677_421,
    zh: "none",
    note: "English only; fastest on Apple silicon",
    languages: ["auto", "en"],
    downloaded: true,
  },
];

/** Settings → Models with `selected` speech-to-text model and a pinned language.
 *
 *  `expandPicker` shots the speech-to-text `<select>` itself, expanded into the
 *  browser's own listbox rendering. The shipping control is a native select:
 *  its option list is painted by the browser outside the page, so no page
 *  screenshot can hold it, and the closed control is 230 px wide, which clips
 *  the cost a measured row states. Setting `size` to the rows the picker
 *  carries is the only change; the option labels are the shipping `sttGroups`,
 *  unmodified (`docs/prd/offer-whisper-large-v3-turbo.md`, R6). */
async function openModels(browser, { baseUrl, language, selected, colorScheme, expandPicker = false }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ language, selected, models }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "stt_catalog") {
            return models.map((model) => ({ ...model, selected: model.id === selected }));
          }
          if (cmd === "get_settings") {
            return {
              offline: true,
              stt: { language },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { language, selected, models: LANGUAGE_MODELS },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  /* The first row of Settings → Models is the speech-to-text row; the rows
     beneath it (voice, rate, model endpoint) are the same card, not the claim. */
  const row = page.locator("#models div.flex.items-start.justify-between").first();
  await row.waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    if (!expandPicker) return await row.screenshot();
    const picker = page.locator('select[aria-label="Speech to text model"]');
    await picker.evaluate((select) => {
      const inGroups = select.querySelectorAll("optgroup").length;
      // Every option plus the family heading each group draws, so the last
      // model is not scrolled out of the box.
      select.size = select.options.length + inGroups;
      select.style.maxWidth = "none";
      select.style.width = "auto";
      select.style.height = "auto";
      select.style.padding = "4px 8px";
    });
    await page.waitForTimeout(200);
    return await picker.screenshot();
  } finally {
    await page.close();
  }
}

/* ── the capture viewer ──
   In the app the shell answers `timeline_list` with the store's rows and
   `capture_original` with the stored file's bytes; in the browser there is no
   capture store, so this group seeds one frame through the same
   `__TAURI_INTERNALS__.invoke` boundary the viewer's own test stubs
   (`shell/ui/tests/zoom.spec.ts`). The frame is a whole 2560 × 1080 display
   with one region marked — the way `region_marked_png` bakes the mark into the
   stored bytes — and the viewer, its fit and its zoom are the shipping
   `CaptureViewer` (`docs/prd/zoom-a-capture.md`, R6). */
const VIEWER_SIZE = { width: 1180, height: 780 };
/** Fixed clock, so the metadata line never depends on the day the capture runs. */
const VIEWER_ANCHOR = Date.UTC(2026, 11, 7, 15, 30, 0);
const VIEWER_ROW = {
  capture_id: "cap-zoom-viewer",
  ts_ms: VIEWER_ANCHOR,
  scope: "region",
  app: "Preview",
  window_title: "Oxidative phosphorylation",
  w_px: 2560,
  h_px: 1080,
  scale: 2,
  bytes: 555_000,
};
/** The selection the store marked on this frame, in the frame's own pixels. */
const VIEWER_SELECTION = { x: 943, y: 108, w: 1034, h: 672 };

/** The stored frame: the whole display with one region marked, so the viewer
 *  shows the mark that is in the pixels instead of drawing a second rectangle. */
function viewerFrame() {
  const { w_px: w, h_px: h } = VIEWER_ROW;
  const mark = VIEWER_SELECTION;
  /* Rows of a document, drawn as text lines: a 2560 × 1080 screen is mostly
     prose, and the lines are what a reader zooms in to check. */
  const body = Array.from({ length: 11 }, (_, index) => {
    const y = 188 + index * 76;
    const width = 560 + ((index * 137) % 720);
    return `<rect x="460" y="${y}" width="${width}" height="20" rx="10" fill="#2b3038" opacity="0.8"/>`;
  }).join("");
  const gutter = Array.from({ length: 11 }, (_, index) => {
    const y = 188 + index * 76;
    return `<rect x="392" y="${y}" width="34" height="20" rx="10" fill="#8d9199"/>`;
  }).join("");
  const sidebar = Array.from({ length: 7 }, (_, index) => {
    const y = 210 + index * 52;
    const width = 160 + ((index * 71) % 150);
    return `<rect x="56" y="${y}" width="${width}" height="16" rx="8" fill="#6f747d" opacity="0.7"/>`;
  }).join("");
  const crumbs = Array.from({ length: 4 }, (_, index) =>
    `<rect x="${460 + index * 150}" y="96" width="${96 + ((index * 23) % 40)}" height="14" rx="7" fill="#9aa0a8"/>`,
  ).join("");
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
    `<rect width="${w}" height="${h}" fill="#f5f3ee"/>` +
    `<rect width="420" height="${h}" fill="#eae7e0"/>` +
    `<rect width="${w}" height="64" fill="#fbfaf7"/>` +
    `<rect x="0" y="63" width="${w}" height="2" fill="#dcd8cf"/>` +
    `<rect x="40" y="24" width="120" height="18" rx="9" fill="#3c424c"/>` +
    crumbs +
    sidebar +
    `<rect x="460" y="148" width="980" height="28" rx="14" fill="#1f242b"/>` +
    gutter +
    body +
    `<rect x="460" y="952" width="1240" height="16" rx="8" fill="#8d9199"/>` +
    `<rect x="460" y="988" width="860" height="16" rx="8" fill="#8d9199"/>` +
    /* Outside the selection the stored mark dims the frame… */
    `<rect width="${mark.x}" height="${h}" fill="#000" opacity="0.32"/>` +
    `<rect x="${mark.x + mark.w}" width="${w - mark.x - mark.w}" height="${h}" fill="#000" opacity="0.32"/>` +
    `<rect x="${mark.x}" width="${mark.w}" height="${mark.y}" fill="#000" opacity="0.32"/>` +
    `<rect x="${mark.x}" y="${mark.y + mark.h}" width="${mark.w}" height="${h - mark.y - mark.h}" fill="#000" opacity="0.32"/>` +
    /* …and outlines it, so the region is what the model was handed. */
    `<rect x="${mark.x}" y="${mark.y}" width="${mark.w}" height="${mark.h}" fill="none" stroke="#3b82f6" stroke-width="6"/>` +
    `</svg>`;
  const png = new Resvg(svg, { fitTo: { mode: "original" } }).render().asPng();
  return `data:image/png;base64,${base64(png)}`;
}

/** The Timeline with one stored row, and the viewer it opens. */
async function openViewer(browser, { baseUrl, row, frame }) {
  const page = await browser.newPage({
    viewport: VIEWER_SIZE,
    deviceScaleFactor: 2,
    colorScheme: "light",
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ seededRow, seededFrame }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "timeline_list") return [seededRow];
          if (cmd === "capture_original") return seededFrame;
          return null;
        },
        transformCallback: () => 1,
      };
    },
    { seededRow: row, seededFrame: frame },
  );
  const response = await page.goto(url(baseUrl, { view: "timeline" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  return page;
}

/** Settings → Voice and answers with the saved `answer_length`, in the theme the
 *  page's own `prefers-color-scheme` branch picks. In the app the shell answers
 *  `get_settings`; in the browser there is no shell, so the group seeds that one
 *  saved value through the same `__TAURI_INTERNALS__.invoke` boundary the e2e
 *  harness stubs. The section, the segmented control and the help line beside it
 *  are the shipping `SettingsWindow`.
 */
async function openVoice(browser, { baseUrl, answerLength, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ answerLength }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "get_settings") {
            return {
              offline: true,
              answer_length: answerLength,
              stt: { language: "auto" },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "stt_catalog") return [];
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { answerLength },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#voice");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}

/** Settings → Models' Brain section with the saved `sidecar_command` and
 *  `sidecar_args` drawn (`docs/prd/configure-the-brain-sidecar.md`, R4). In the
 *  app the shell answers `get_settings`; in the browser there is no shell, so
 *  the group seeds that saved sidecar config through the same
 *  `__TAURI_INTERNALS__.invoke` boundary the e2e harness stubs. The Brain rows,
 *  their help text and the Save control are the shipping `SettingsWindow`. */
async function openBrain(browser, { baseUrl, command, args, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ command, args, theme }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "get_settings") {
            return {
              offline: true,
              theme,
              answer_length: "short",
              sidecar_command: command,
              sidecar_args: args,
              stt: { language: "auto" },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "stt_catalog") return [];
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { command, args, theme: colorScheme === "dark" ? "night" : "dawn" },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const brain = page.getByRole("group", { name: "Brain" });
  await brain.waitFor({ state: "visible", timeout: 15_000 });
  await page.getByLabel("Sidecar command").waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    return await brain.screenshot();
  } finally {
    await page.close();
  }
}

/** Settings → Startup with the saved `launch_at_login` switch drawn
 *  (`docs/prd/launch-at-login.md`, the Settings gap the refinement pass closes).
 *  In the app the shell answers `get_settings` and applies `set_settings`
 *  through the login-item sync; in the browser there is no shell, so the group
 *  seeds that one saved value through the same `__TAURI_INTERNALS__.invoke`
 *  boundary the e2e harness stubs. The section and its switch are the shipping
 *  `SettingsWindow`. */
async function openStartup(browser, { baseUrl, enabled, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ enabled, theme }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "get_settings") {
            return {
              offline: true,
              launch_at_login: enabled,
              theme,
              answer_length: "short",
              stt: { language: "auto" },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "stt_catalog") return [];
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { enabled, theme: colorScheme === "dark" ? "night" : "dawn" },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#startup");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}

/** Settings → Privacy with the saved cap and `Keep captures` window the row
 *  must show. In the app the shell answers `get_settings` and
 *  `capture_store_stats`; in the browser there is no shell, so the group seeds
 *  those two commands through the same `__TAURI_INTERNALS__.invoke` boundary
 *  the e2e harness stubs (`shell/ui/e2e/store-policy.spec.ts`). The cap and the
 *  window are the only supplied values — the sentence R1 extends, the two
 *  controls and the `Delete all…` button are the shipping `SettingsWindow`.
 */
async function openPrivacy(browser, { baseUrl, quotaGb, retentionDays, stats, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ quotaGb, retentionDays, stats }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "get_settings") {
            return {
              offline: true,
              quota_gb: quotaGb,
              retention_days: retentionDays,
              stt: { language: "auto" },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "capture_store_stats") return stats;
          if (cmd === "stt_catalog") return [];
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { quotaGb, retentionDays, stats },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#privacy");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  /* The store summary is read from the stats the shell answers, so the row is
     only showing the seeded store once the size line has left its placeholder. */
  await page.getByText(/across 4210 captures/).waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}


/** Settings → Annotations with a saved non-default style — the three controls
 *  R5's `AnnotationSettings` round-trips, drawn from `get_settings`. */
async function openAnnotations(browser, { baseUrl, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      invoke: async (cmd) => {
        if (cmd === "get_settings") {
          return {
            offline: true,
            annotation: { color: "blue", width: "thin", ttl_ms: 15000 },
            quota_gb: 5,
            retention_days: null,
            stt: { language: "auto" },
            tts: { voice: "", rate: 1 },
            llm: null,
          };
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "stt_catalog") return [];
        if (cmd === "tts_model_catalog") return [];
        if (cmd === "tts_kokoro_voices") return [];
        if (cmd === "tts_bundle_bytes") return 0;
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#annotations");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}

/**
 * Settings → Meetings with the saved `meeting_context_summary` value, beside
 * the Obsidian vault row it writes notes through (`docs/prd/offer-the-meeting-summary-switch.md`, R3).
 * The browser has no shell, so the group seeds `get_settings` (vault path,
 * switch value and the matching theme); the row, the switch and its copy are
 * the shipping `SettingsWindow`.
 */
async function openMeetingSummary(browser, { baseUrl, enabled, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    ({ enabled, theme }) => {
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd) => {
          if (cmd === "get_settings") {
            return {
              offline: true,
              theme,
              vault_path: "/Users/maxxoto/Documents/Obsidian/Notes",
              meeting_context_summary: enabled,
              quota_gb: 5,
              retention_days: null,
              stt: { language: "auto" },
              tts: { voice: "", rate: 1 },
              llm: null,
            };
          }
          if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
          if (cmd === "stt_catalog") return [];
          if (cmd === "tts_model_catalog") return [];
          if (cmd === "tts_kokoro_voices") return [];
          if (cmd === "tts_bundle_bytes") return 0;
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { enabled, theme: colorScheme === "dark" ? "night" : "dawn" },
  );
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#notes");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  const toggle = page.getByRole("switch", { name: "Meeting context summary" });
  await toggle.waitFor({ state: "visible", timeout: 15_000 });
  const expected = enabled ? "true" : "false";
  const actual = await toggle.getAttribute("aria-checked");
  if (actual !== expected) {
    throw new Error(`capture: Meeting context summary expected aria-checked=${expected}, got ${actual}`);
  }
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}

/** Settings → Models with the voice catalogue the app now offers
 *  (`docs/prd/kokoro-one-voice.md`, R7): the *Text to speech* row whose picker
 *  holds the ten voices under `Female English · 5` / `Male English · 5` with a
 *  line each, then the *Voice language*, *Voice device* and *Flash attention*
 *  rows the same PRD's decisions are undone from (RFC-0014 §4.4–§4.6).
 *
 *  In the app the shell answers `tts_kokoro_voices`, `tts_model_catalog`,
 *  `tts_flash` and `get_settings`; in the browser there is no shell, so the
 *  group seeds those four through the same `__TAURI_INTERNALS__.invoke`
 *  boundary the e2e harness stubs. The catalogue rows, the group headings and
 *  the words are the shipping `TtsRow`/`TtsEngineRows`; the picker is expanded
 *  the way a person opening it would see it, because a collapsed `<select>`
 *  shows one voice and this image has to show ten described ones.
 */
async function openVoiceCatalogue(browser, { baseUrl, colorScheme }) {
  const page = await browser.newPage({
    viewport: SETTINGS_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(() => {
    const voices = [
      ["af_heart", "Heart", "Female English", "Warm and natural — the default narration voice."],
      ["af_bella", "Bella", "Female English", "Energetic and expressive delivery."],
      ["af_nova", "Nova", "Female English", "Crisp and clear, for product voiceovers."],
      ["af_sky", "Sky", "Female English", "Bright and conversational."],
      ["bf_emma", "Emma", "Female English", "Polished British narration."],
      ["am_adam", "Adam", "Male English", "Steady, general-purpose narration."],
      ["am_michael", "Michael", "Male English", "Clear and restrained delivery."],
      ["am_onyx", "Onyx", "Male English", "Deep vocal timbre."],
      ["am_puck", "Puck", "Male English", "Casual and lighter — vlog style."],
      ["bm_fable", "Fable", "Male English", "Storytelling and audiobook narration."],
    ].map(([id, label, group, description]) => ({ id, label, group, description }));
    const model = (id, kind, name, file, size, note) => ({
      id,
      kind,
      family: "kokoro",
      name,
      file,
      size_bytes: size,
      zh: "",
      note,
      languages: [],
      downloaded: true,
      selected: true,
    });
    window.__TAURI_INTERNALS__ = {
      invoke: async (cmd) => {
        if (cmd === "get_settings") {
          return {
            offline: true,
            read_aloud: true,
            answer_length: "normal",
            stt: { language: "auto", model: "" },
            tts: {
              voice: "af_heart",
              rate: 1,
              model: "",
              language: "en",
              backend: "metal",
              flash_attn: "on",
            },
            llm: null,
          };
        }
        if (cmd === "tts_kokoro_voices") return voices;
        if (cmd === "tts_flash") {
          return {
            nodes: 0,
            not_used: "flash attention is not used by this model (0 fused attention nodes)",
          };
        }
        if (cmd === "tts_model_catalog") {
          return [
            model("kokoro-onnx-fp32", "tts_model", "Kokoro 82M", "kokoro-tiny.onnx", 325_532_387, "neural TTS"),
            model("kokoro-voices", "tts_voices", "Kokoro voices v1.0", "voices-v1.0.bin", 28_200_000, "54 voices"),
          ];
        }
        if (cmd === "stt_catalog") return [];
        if (cmd === "tts_bundle_bytes") return 353_732_387;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  const response = await page.goto(url(baseUrl, { view: "settings" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  const section = page.locator("#models");
  await section.waitFor({ state: "visible", timeout: 15_000 });
  const picker = page.locator('select[aria-label="Text to speech voice"]');
  await picker.waitFor({ state: "visible", timeout: 15_000 });
  await picker.evaluate((select) => {
    const inGroups = select.querySelectorAll("optgroup").length;
    // Every option plus the two headings, so both groups and all ten
    // descriptions are in the image instead of scrolled out of the control.
    select.size = select.options.length + inGroups;
    select.style.maxWidth = "none";
    select.style.width = "auto";
    select.style.height = "auto";
    select.style.padding = "4px 8px";
  });
  await page.waitForTimeout(400);
  try {
    return await section.screenshot();
  } finally {
    await page.close();
  }
}

/** The shell's own sentence for a refused `TextUnchanged` write
 *  (`InsertRefusal::message` in `shell/src-tauri/src/insert.rs`). */
const SAFE_INSERT_REFUSAL_TAIL =
  "Nothing was recorded — copy the answer and paste it yourself.";
const SAFE_INSERT_REFUSAL =
  `Ruoxi could not confirm the accessibility write into the app that was captured (pid 44098): its text did not change. ${SAFE_INSERT_REFUSAL_TAIL}`;

/** Fail the capture if the hard-coded fixture sentence drifts from the
 *  shell's own refusal template. */
function assertRefusalMatchesShell() {
  const source = readFileSync(
    new URL("../../src-tauri/src/insert.rs", import.meta.url),
    "utf8",
  );
  for (const phrase of [
    "Ruoxi could not confirm the {} write into the app that was captured (pid {pid}): its text did not change.",
    SAFE_INSERT_REFUSAL_TAIL,
  ]) {
    if (!source.includes(phrase)) {
      throw new Error(`capture: insert.rs refusal wording drifted from '${phrase}'`);
    }
  }
}

/** The result panel after clicking Insert when the shell refuses the write as
 *  `TextUnchanged` (`docs/prd/write-the-answer-safely.md`, R4). A browser has
 *  no shell, so the group stands in at the same invoke/event boundary the e2e
 *  harness stubs: the shipping `App` listens for `panel:capture`/`panel:complete`,
 *  the shipping `ResultPanel` asks for its write affordance and clicks Insert,
 *  and `insert_answer` rejects with the shell's refusal sentence. */
async function openSafeInsert(browser, { baseUrl, colorScheme }) {
  assertRefusalMatchesShell();
  const page = await browser.newPage({
    viewport: PANEL_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(
    (refusal) => {
      const scope = window;
      const callbacks = new Map();
      const listeners = new Map();
      let nextCallback = 1;
      scope.__LISTENERS__ = listeners;
      scope.__EMIT__ = (event, payload) => {
        for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, payload });
      };
      scope.__TAURI_INTERNALS__ = {
        transformCallback: (cb) => {
          const id = nextCallback;
          nextCallback += 1;
          callbacks.set(id, cb);
          return id;
        },
        invoke: async (cmd, args) => {
          if (cmd === "plugin:event|listen") {
            const event = String(args?.event ?? "");
            const handler = Number(args?.handler ?? 0);
            listeners.set(event, [...(listeners.get(event) ?? []), handler]);
            return handler;
          }
          if (cmd === "plugin:event|unlisten") return null;
          if (cmd === "get_settings") {
            return { offline: false, ptt_hotkey: "Alt+Shift+V", pause_captures: false };
          }
          if (cmd === "meeting_indicator") return null;
          if (cmd === "panel_write_affordance") {
            return {
              primary: "insert",
              label: "Insert",
              trust: "Accessibility ready",
              missing_permission: null,
            };
          }
          if (cmd === "insert_answer") {
            throw { reason: "text_unchanged", message: refusal };
          }
          return null;
        },
      };
    },
    SAFE_INSERT_REFUSAL,
  );
  const response = await page.goto(url(baseUrl, { view: "panel" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  await page.waitForFunction(() => {
    const listeners = window.__LISTENERS__;
    return listeners instanceof Map && (listeners.get("panel:complete") ?? []).length > 0;
  });
  await page.evaluate(() => {
    const emit = window.__EMIT__;
    emit("panel:capture", {
      id: "cap_20251224085500",
      time: "08:55",
      scope: "window",
      width: 800,
      height: 600,
      at_ms: 1766547300000,
    });
    emit("panel:complete", {
      answer:
        "Here's what the capture shows: the text field still reads NOPASTE-BEFORE. Ruoxi's rewrite was refused, so the line you were editing is untouched.",
    });
  });
  const surface = page.locator(".panel-surface").first();
  await surface.waitFor({ state: "visible", timeout: 15_000 });
  const insert = surface.getByRole("button", { name: "Insert" });
  await insert.waitFor({ state: "visible", timeout: 15_000 });
  await insert.click();
  const notice = surface.locator(".panel-write-notice");
  await notice.waitFor({ state: "visible", timeout: 15_000 });
  const words = (await notice.textContent()) ?? "";
  if (!words.includes("could not confirm the accessibility write")) {
    throw new Error(`capture: refusal notice did not render (got '${words}')`);
  }
  await page.waitForTimeout(400);
  try {
    return await surface.screenshot();
  } finally {
    await page.close();
  }
}

/** The panel error banner showing the shell's own refusal sentence
 *  (`docs/prd/show-the-panel-refusal.md`, R4). The browser has no shell, so the
 *  shipping `App` is driven through the same event/invoke boundary the e2e
 *  harness stubs: `panel:capture` sets the capture line and `panel:error`
 *  carries the refusal `voice.rs`/`ask.rs` emit for a corrupt or missing model. */
const PANEL_REFUSAL_SENTENCE = "no voice model downloaded — Settings → Models";

async function openPanelError(browser, { baseUrl, colorScheme }) {
  const page = await browser.newPage({
    viewport: PANEL_SIZE,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  await page.addInitScript(() => {
    const callbacks = new Map();
    const listeners = new Map();
    let nextCallback = 1;
    window.__LISTENERS__ = listeners;
    window.__EMIT__ = (event, payload) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, payload });
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd, args) => {
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return handler;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "get_settings") {
          return { offline: false, ptt_hotkey: "Alt+Shift+V", pause_captures: false };
        }
        return null;
      },
    };
  });
  const response = await page.goto(url(baseUrl, { view: "panel" }), { waitUntil: "networkidle" });
  if (!response || !response.ok()) {
    throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
  }
  await page.waitForFunction(() => {
    const listeners = window.__LISTENERS__;
    return (
      listeners instanceof Map &&
      (listeners.get("panel:capture") ?? []).length > 0 &&
      (listeners.get("panel:error") ?? []).length > 0
    );
  });
  await page.evaluate((sentence) => {
    window.__EMIT__("panel:capture", {
      id: "cap-refuse",
      time: "09:41",
      scope: "window",
      width: 1440,
      height: 900,
    });
    window.__EMIT__("panel:error", { message: sentence });
  }, PANEL_REFUSAL_SENTENCE);
  const surface = page.locator(".panel-surface").first();
  await surface.waitFor({ state: "visible", timeout: 15_000 });
  const banner = surface.locator(".panel-error-banner");
  await banner.waitFor({ state: "visible", timeout: 15_000 });
  const headline = (await banner.locator('[role="status"] span.flex-1').textContent()) ?? "";
  if (headline !== PANEL_REFUSAL_SENTENCE) {
    throw new Error(`capture: refusal sentence did not paint verbatim (got '${headline}')`);
  }
  if (!(await banner.getByRole("button", { name: "Retry" }).isVisible())) {
    throw new Error("capture: error banner has no Retry control");
  }
  await page.waitForTimeout(400);
  try {
    return await surface.screenshot();
  } finally {
    await page.close();
  }
}

const GROUPS = {
  async meeting(browser, baseUrl) {
    /* The theme is the page's own `prefers-color-scheme` branch — the same one
       a person's Mac drives — so the night tile needs no query parameter. */
    const panelQuery = {
      view: "panel",
      state: "idle",
      meeting: "Meet with Andi",
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    };

    const dawn = await shot(browser, {
      baseUrl,
      query: panelQuery,
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    const night = await shot(browser, {
      baseUrl,
      query: panelQuery,
      selector: ".panel-surface",
      colorScheme: "dark",
      size: PANEL_SIZE,
    });
    const vault = await shot(browser, {
      baseUrl,
      query: {
        view: "settings",
        vault: "/Users/maxxoto/Documents/Obsidian/Notes",
      },
      selector: "#notes",
      colorScheme: "light",
      size: SETTINGS_SIZE,
    });

    return [{ name: "ui-meeting-indicator.png", png: compose({ top: [dawn, night], bottom: vault }) }];
  },

  /** The band's sources (R5 of `docs/prd/capture-system-audio.md`): the meeting
   *  that hears both sides of the call, and the same meeting with the tap
   *  refused — no Screen Recording grant, so only the microphone is heard. */
  async "system-audio"(browser, baseUrl) {
    const panel = (sources) => ({
      view: "panel",
      state: "idle",
      meeting: "Meet with Andi",
      meeting_sources: sources,
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    });

    const both = await shot(browser, {
      baseUrl,
      query: panel("both"),
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    const microphoneOnly = await shot(browser, {
      baseUrl,
      query: panel("mic"),
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    return [
      { name: "ui-meeting-system-audio.png", png: compose({ top: [both] }) },
      { name: "ui-meeting-microphone-only.png", png: compose({ top: [microphoneOnly] }) },
    ];
  },

  /** The timeline after typing `verification`: one metadata match and one
   *  older capture matched only by its recognized screen text, with the
   *  excerpt under the title, in both themes
   *  (`docs/prd/find-a-capture-by-its-text.md`, R5). */
  async "capture-text"(browser, baseUrl) {
    const [dawn, night] = await Promise.all([
      captureTimelineText(browser, { baseUrl, colorScheme: "light" }),
      captureTimelineText(browser, { baseUrl, colorScheme: "dark" }),
    ]);
    return [{ name: "ui-capture-text.png", png: composeRows([[dawn], [night]]) }];
  },

  /** The timeline after a capture arrives while the window is open and the
   *  window regains focus (`docs/prd/keep-the-store-views-current.md`, R3):
   *  the STORE card, scope caption and cards agree on the new store, in the
   *  dawn and night themes. */
  async "store-views"(browser, baseUrl) {
    const [dawn, night] = await Promise.all([
      captureStoreViews(browser, { baseUrl, colorScheme: "light" }),
      captureStoreViews(browser, { baseUrl, colorScheme: "dark" }),
    ]);
    return [{ name: "ui-store-views.png", png: composeRows([[dawn], [night]]) }];
  },

  /** The timeline card for a capture whose answer was inserted, in the dawn
   *  and night themes: the one card carries the recorded target and path from
   *  `inserted`, and the untouched capture beside it carries no such line
   *  (`docs/prd/write-the-answer-in-place.md`, R8 refinement). The browser has
   *  no Rust store, so the rows come through the same invoke boundary the e2e
   *  harness stubs; the timeline and its card are the shipping components. */
  async "timeline-insertion"(browser, baseUrl) {
    const rows = [
      {
        capture_id: "cap-inserted-answer",
        ts_ms: new Date(2026, 11, 24, 12, 0, 0).getTime(),
        scope: "window",
        app: "Google Chrome",
        window_title: "Weekly review",
        w_px: 1440,
        h_px: 900,
        scale: 2,
        bytes: 284_620,
        inserted: { target_app: "Google Chrome", method: "accessibility" },
      },
      {
        capture_id: "cap-untouched-note",
        ts_ms: new Date(2026, 11, 24, 11, 40, 0).getTime(),
        scope: "window",
        app: "Notes",
        window_title: "Meeting notes",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 188_410,
      },
    ];
    const capture = async (colorScheme) => {
      const page = await openTimeline(browser, { baseUrl, rows, colorScheme });
      try {
        await page.locator("[data-inserted]").waitFor({ state: "visible", timeout: 15_000 });
        await page.getByText("Weekly review", { exact: true }).waitFor({
          state: "visible",
          timeout: 15_000,
        });
        await page.mouse.move(1, 1);
        await page.waitForTimeout(400);
        return await page.screenshot();
      } finally {
        await page.close();
      }
    };
    const [dawn, night] = await Promise.all([capture("light"), capture("dark")]);
    return [{ name: "ui-timeline-insertion.png", png: composeRows([[dawn], [night]]) }];
  },

  /** The timeline holding captures older than its first page
   *  (`docs/prd/reach-the-older-captures.md`, R4). The render window mounts
   *  sixty cards at a time by design, so the group walks it to the end of the
   *  loaded page first — that is where the control that reads the older rows
   *  lives, and it is what a person scrolling the list would do. */
  async timeline(browser, baseUrl) {
    const page = await openTimeline(browser, { baseUrl, rows: timelineStore(TIMELINE_TOTAL) });
    try {
      await page.getByText("cap-0", { exact: true }).waitFor({ state: "visible", timeout: 15_000 });
      const counts = page.locator("section", { hasText: "Captures by scope" }).first();

      const more = page.getByRole("button", { name: /^Show \d+ more of \d+$/ });
      for (let click = 0; click < 40; click += 1) {
        if ((await more.count()) === 0) break;
        await more.click();
      }

      /* Before: the line names the rows still on disk and the control that
         reads them. After: the same line says the count covers every capture. */
      const before = await counts.screenshot();
      await page
        .getByRole("button", { name: `Load ${TIMELINE_TOTAL - TIMELINE_PAGE} older captures` })
        .click();
      await page
        .getByText(`Counts cover every one of your ${TIMELINE_TOTAL} captures.`)
        .waitFor({ state: "visible", timeout: 15_000 });
      const after = await counts.screenshot();

      /* Scrolled past the first page: a day header older than the newest
         thousand, with the rows the second page brought in under it. */
      const oldest = page.locator("section", { hasText: `cap-${TIMELINE_TOTAL - 1}` }).first();
      await oldest.locator("h2").first().evaluate((element) => element.scrollIntoView({ block: "start" }));
      /* Park the pointer off the list: a card left under the last click keeps
         its hover ring and reads as a selection the shot is making. */
      await page.mouse.move(1, 1);
      await page.waitForTimeout(300);
      const older = await page.screenshot();

      return [{ name: "ui-timeline.png", png: composeRows([[before, after], [older]]) }];
    } finally {
      await page.close();
    }
  },

  async notice(browser, baseUrl) {
    /* The prompt the shell raises on a match, and the pill a running meeting
       keeps on screen. Both come from the shell in the app; the query only
       supplies what the window would read, through `App.tsx`'s own dev-QA
       parameters, so the shot is the shipping component and not a mock. */
    const promptQuery = { view: "meeting-prompt", title: PROMPT_TITLE, rule: PROMPT_RULE };
    const pillQuery = {
      view: "meeting-indicator",
      title: PROMPT_TITLE,
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    };

    const prompt = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query: promptQuery,
        selector: ".meeting-prompt-shell",
        colorScheme,
        size: PROMPT_SIZE,
        transparent: true,
      });
    const pill = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query: pillQuery,
        selector: ".meeting-indicator-shell",
        colorScheme,
        size: PILL_SIZE,
        transparent: true,
      });

    const [promptDawn, pillDawn, promptNight, pillNight] = await Promise.all([
      prompt("light"),
      pill("light"),
      prompt("dark"),
      pill("dark"),
    ]);

    /* The dawn row above the night row: the same two windows, so a reviewer
       reads the offer and the running state in the theme their Mac picks. */
    return [
      { name: "ui-meeting-notice.png", png: composeRows([[promptDawn, pillDawn], [promptNight, pillNight]]) },
    ];
  },

  /** The running meeting pill as it ships (R3 of `docs/prd/read-the-meeting-pill.md`):
   *  a real 29-character Google Meet title, elapsed clock and the glyph Stop
   *  control at the shell's indicator window width, in the dawn and night
   *  themes. The shortcut query carries the shell's accelerator so the shipping
   *  `MeetingPill` formats it to `⌥⇧D`; the query only supplies what the window
   *  would read. */
  async "meeting-pill"(browser, baseUrl) {
    const query = {
      view: "meeting-indicator",
      title: "Meet - r3b-new - Google Chrome",
      shortcut: "Alt+Shift+D",
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    };

    const pill = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query,
        selector: ".meeting-indicator-shell",
        colorScheme,
        size: PILL_SIZE,
        transparent: true,
      });

    const [dawn, night] = await Promise.all([pill("light"), pill("dark")]);

    return [{ name: "ui-meeting-pill.png", png: composeRows([[dawn], [night]]) }];
  },

  /** The paused state as it ships (R7 of `docs/prd/honour-the-pause-switch.md`):
   *  the panel's persistent `captures paused` chip and the skipped-context line
   *  of an ask sent without a capture, beside the one-line refusal note a
   *  refused gesture raises. The dev-QA `?pause=1` query seeds the paused state
   *  and drops the demo capture, so the shipping `ResultPanel` draws the words
   *  instead of a context row; the note is the shipping `CaptureNote` with the
   *  shell's own reason. */
  async pause(browser, baseUrl) {
    const [panel, note] = await Promise.all([
      shot(browser, {
        baseUrl,
        query: { view: "panel", state: "complete", pause: "1" },
        selector: ".panel-surface",
        colorScheme: "light",
        size: PANEL_SIZE,
      }),
      shot(browser, {
        baseUrl,
        query: { view: "capture-note", words: "captures are paused" },
        selector: ".capture-note-shell",
        colorScheme: "light",
        size: PILL_SIZE,
        transparent: true,
      }),
    ]);

    return [{ name: "ui-captures-paused.png", png: compose({ top: [panel, note] }) }];
  },

  /** A research job in the panel (R8 of `docs/prd/research-assistant.md`): the
   *  plan it wrote before its first search with the step in flight, then the
   *  brief with its Sources list — each in the dawn and the night theme. The
   *  shell owns the job and reports every step; the dev-QA query supplies only
   *  what it would report, and the panel is the shipping `ResultPanel`. */
  async research(browser, baseUrl) {
    const panel = ({ colorScheme, ...query }) =>
      shot(browser, {
        baseUrl,
        query: { view: "panel", ...query },
        selector: ".panel-surface",
        colorScheme,
        size: PANEL_SIZE,
      });

    const step = { research_step: "5", research_of: "12", research_tool: "web_fetch" };
    const [runningDawn, runningNight, briefDawn, briefNight] = await Promise.all([
      panel({ state: "thinking", research: "plan", ...step, colorScheme: "light" }),
      panel({ state: "thinking", research: "plan", ...step, colorScheme: "dark" }),
      panel({ state: "complete", research: "brief", colorScheme: "light" }),
      panel({ state: "complete", research: "brief", colorScheme: "dark" }),
    ]);

    return [
      {
        name: "ui-research-brief.png",
        png: composeRows([[runningDawn, runningNight], [briefDawn, briefNight]]),
      },
    ];
  },

  /** The brain link's resting banner (R5 of `docs/prd/bring-the-brain-back.md`):
   *  `panel:resting` says the core is down, and the panel carries it in both
   *  phases — `restarting` while a retry is scheduled, `stopped` once the
   *  budget is spent — above the answer that stays readable. The browser has
   *  no child process to kill, so the dev-QA `?resting=` query seeds the link;
   *  the banner, its words and its action are the shipping `PanelBanner`. */
  async resting(browser, baseUrl) {
    const panel = ({ colorScheme, phase }) =>
      shot(browser, {
        baseUrl,
        query: { view: "panel", state: "complete", resting: phase },
        selector: ".panel-surface",
        colorScheme,
        size: PANEL_SIZE,
      });

    const [comingDawn, stoppedDawn, comingNight, stoppedNight] = await Promise.all([
      panel({ phase: "restarting", colorScheme: "light" }),
      panel({ phase: "stopped", colorScheme: "light" }),
      panel({ phase: "restarting", colorScheme: "dark" }),
      panel({ phase: "stopped", colorScheme: "dark" }),
    ]);

    return [
      {
        name: "ui-resting-banner.png",
        png: composeRows([[comingDawn, stoppedDawn], [comingNight, stoppedNight]]),
      },
    ];
  },

  /** The language a transcript is taken in (R6 of `docs/prd/transcribe-my-language.md`):
   *  a Whisper model pinned to Indonesian, then Parakeet pinned to the same language —
   *  English only, and refused in the shell's own words — then that same refusal in
   *  the night theme. Beside the Whisper row, the picker it opens, which is where
   *  every speech row lives: four of them, the large multilingual row included
   *  (`docs/prd/offer-whisper-large-v3-turbo.md`, R6). */
  async language(browser, baseUrl) {
    const [whisper, rows, parakeet, parakeetNight] = await Promise.all([
      openModels(browser, {
        baseUrl,
        language: "id",
        selected: "whisper-base-q5",
        colorScheme: "light",
      }),
      openModels(browser, {
        baseUrl,
        language: "id",
        selected: "whisper-large-v3-turbo-q5",
        colorScheme: "light",
        expandPicker: true,
      }),
      openModels(browser, {
        baseUrl,
        language: "id",
        selected: "parakeet-tdt-0.6b",
        colorScheme: "light",
      }),
      openModels(browser, {
        baseUrl,
        language: "id",
        selected: "parakeet-tdt-0.6b",
        colorScheme: "dark",
      }),
    ]);

    return [
      { name: "ui-language-row.png", png: composeRows([[whisper, rows], [parakeet], [parakeetNight]]) },
    ];
  },

  /** The Answer length switch on `Normal` and the help line R3 writes, in the
   *  dawn theme — the state the person sees after moving the switch
   *  (`docs/prd/make-the-answer-length-count.md`, R4). */
  async "answer-length"(browser, baseUrl) {
    const voice = await openVoice(browser, {
      baseUrl,
      answerLength: "normal",
      colorScheme: "light",
    });

    return [{ name: "ui-answer-length.png", png: compose({ top: [voice] }) }];
  },

  /** Settings → Models' Brain section with the saved sidecar command and
   *  arguments, in the dawn theme (`docs/prd/configure-the-brain-sidecar.md`,
   *  R4). The browser has no shell behind the window, so the save profile is
   *  seeded through the invoke boundary; the Brain rows and Save control are
   *  the shipping `SettingsWindow`. */
  async "brain-settings"(browser, baseUrl) {
    const brain = await openBrain(browser, {
      baseUrl,
      command: "/Users/maxxoto/.venv/bin/python",
      args: ["-m", "app.interfaces.sidecar"],
      colorScheme: "light",
    });

    return [{ name: "ui-brain-settings.png", png: compose({ top: [brain] }) }];
  },

  /** The result panel keeping its answer with no resting banner beside the
   *  Answer length control set to `Normal` (`docs/prd/keep-the-brain-running-on-setting-changes.md`,
   *  R3), in the dawn and night themes. The browser has no shell listener to
   *  toggle, so the panel's dev-QA `?state=complete` query holds the running
   *  link and the Settings section comes from `openVoice`; the
   *  panel, its answer and the switch are the shipping components. */
  async "brain-running"(browser, baseUrl) {
    const [panelDawn, panelNight, voiceDawn, voiceNight] = await Promise.all([
      shot(browser, {
        baseUrl,
        query: { view: "panel", state: "complete" },
        selector: ".panel-surface",
        colorScheme: "light",
        size: PANEL_SIZE,
      }),
      shot(browser, {
        baseUrl,
        query: { view: "panel", state: "complete" },
        selector: ".panel-surface",
        colorScheme: "dark",
        size: PANEL_SIZE,
      }),
      openVoice(browser, { baseUrl, answerLength: "normal", colorScheme: "light" }),
      openVoice(browser, { baseUrl, answerLength: "normal", colorScheme: "dark" }),
    ]);

    return [
      {
        name: "ui-panel.png",
        png: composeRows([
          [panelDawn, voiceDawn],
          [panelNight, voiceNight],
        ]),
      },
    ];
  },

  /** The result panel answering from live context (`docs/prd/live-companion.md`,
   *  R7): the context row says which window and how many seconds the answer
   *  used — `Terminal — last 40 s` — instead of the capture row and chip, in
   *  the dawn theme above its night-theme twin. `?live_context=` is the panel's
   *  dev-QA seeding; in the app the row comes from `panel:complete`'s
   *  live_source and a browser has no live buffer. */
  async "live-context"(browser, baseUrl) {
    const panel = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query: { view: "panel", state: "complete", live_context: "Terminal — last 40 s" },
        selector: ".panel-surface",
        colorScheme,
        size: PANEL_SIZE,
      });

    const [dawn, night] = await Promise.all([panel("light"), panel("dark")]);

    return [{ name: "ui-live-context.png", png: compose({ top: [dawn, night] }) }];
  },

  /** The panel error banner carrying the shell's corrupt-model refusal sentence,
   *  with the capture-safe detail line and Retry
   *  (`docs/prd/show-the-panel-refusal.md`, R4). The browser has no shell, so
   *  `openPanelError` drives the shipping panel through the Tauri event/invoke
   *  boundary. */
  async "panel-error"(browser, baseUrl) {
    const png = await openPanelError(browser, { baseUrl, colorScheme: "light" });
    return [{ name: "ui-panel-error.png", png }];
  },

  /** The result panel after clicking Insert when the shell refuses the write
   *  as `TextUnchanged`, beside a real screenshot of the captured app's
   *  untouched target text (`docs/prd/write-the-answer-safely.md`, R4). The
   *  browser has no shell, so `openSafeInsert` drives the shipping panel
   *  through the Tauri event/invoke boundary; `--target-shot` is the real
   *  window capture of the captured app left unchanged. */
  async "safe-insert"(browser, baseUrl, args) {
    if (!args.targetShot) {
      process.stderr.write(
        "capture: --only safe-insert needs --target-shot <png> (the captured app's untouched window)\n",
      );
      process.exit(2);
    }
    const targetShot = readFileSync(resolve(args.targetShot));
    const [dawn, night] = await Promise.all([
      openSafeInsert(browser, { baseUrl, colorScheme: "light" }),
      openSafeInsert(browser, { baseUrl, colorScheme: "dark" }),
    ]);
    return [
      { name: "ui-safe-insert.png", png: composeRows([[targetShot, dawn], [night]]) },
    ];
  },

  /** The result panel's context row for both values of the Default capture
   *  scope switch (`docs/prd/honour-the-default-scope.md`, R6): the active
   *  window, then the whole screen. `?scope=` is the panel's dev-QA seeding —
   *  in the app the row is filled from the `panel:capture` an unboxed ask
   *  emitted, and a browser has no screen to capture. */
  async "default-scope"(browser, baseUrl) {
    const panel = (scope) => ({
      view: "panel",
      state: "complete",
      scope,
    });

    const [window, fullscreen] = await Promise.all([
      shot(browser, {
        baseUrl,
        query: panel("window"),
        selector: ".panel-surface",
        colorScheme: "light",
        size: PANEL_SIZE,
      }),
      shot(browser, {
        baseUrl,
        query: panel("fullscreen"),
        selector: ".panel-surface",
        colorScheme: "light",
        size: PANEL_SIZE,
      }),
    ]);

    return [{ name: "ui-default-scope.png", png: compose({ top: [window, fullscreen] }) }];
  },

  /** Settings → Privacy with both store controls off their defaults — a cap
   *  that is not the 5 GiB default and a finite `Keep captures` window — beside
   *  the size line R1 extends and the `Delete all…` button that stays
   *  (`docs/prd/set-the-store-policy.md`, R4), in the dawn theme. */
  /** Settings → Models with the ten described English voices under their two
   *  headings, the *Voice language* row, the *Voice device* picker and the
   *  flash-attention row reporting the loaded graph
   *  (`docs/prd/kokoro-one-voice.md`, R7), in the dawn theme and in the night
   *  theme — the surface has both. */
  async "voice-row"(browser, baseUrl) {
    const dawn = await openVoiceCatalogue(browser, { baseUrl, colorScheme: "light" });
    const night = await openVoiceCatalogue(browser, { baseUrl, colorScheme: "dark" });
    return [{ name: "ui-voice-row.png", png: compose({ top: [dawn], bottom: night }) }];
  },

  async "store-policy"(browser, baseUrl) {
    const privacy = await openPrivacy(browser, {
      baseUrl,
      quotaGb: 12,
      retentionDays: 30,
      stats: { count: 4210, bytes: 3_435_973_837, oldest_ms: null },
      colorScheme: "light",
    });

    return [{ name: "ui-store-policy.png", png: compose({ top: [privacy] }) }];
  },

  /** Settings → Annotations with the saved colour, width and lifetime pickers
   *  (`docs/prd/annotate-the-screen.md`, R5), in the dawn theme. */
  async annotations(browser, baseUrl) {
    const section = await openAnnotations(browser, { baseUrl, colorScheme: "light" });
    return [{ name: "ui-annotations-row.png", png: compose({ top: [section] }) }];
  },

  /** Settings → Meetings with the `Meeting context summary` switch on and off
   *  in both themes (`docs/prd/offer-the-meeting-summary-switch.md`, R3). */
  async "meeting-summary"(browser, baseUrl) {
    const [dawnOn, dawnOff, nightOn, nightOff] = await Promise.all([
      openMeetingSummary(browser, { baseUrl, enabled: true, colorScheme: "light" }),
      openMeetingSummary(browser, { baseUrl, enabled: false, colorScheme: "light" }),
      openMeetingSummary(browser, { baseUrl, enabled: true, colorScheme: "dark" }),
      openMeetingSummary(browser, { baseUrl, enabled: false, colorScheme: "dark" }),
    ]);
    return [
      {
        name: "ui-meeting-summary.png",
        png: composeRows([
          [dawnOn, dawnOff],
          [nightOn, nightOff],
        ]),
      },
    ];
  },

  /** The viewer open on a region capture, fitted to the window and then at 4×
   *  (`docs/prd/zoom-a-capture.md`, R6). The frame is seeded through the invoke
   *  boundary because a browser has no capture store; the viewer, its fit and
   *  its zoom are the shipping `CaptureViewer`. */
  async viewer(browser, baseUrl) {
    const page = await openViewer(browser, { baseUrl, row: VIEWER_ROW, frame: viewerFrame() });
    try {
      const card = page.locator(`[data-capture-id="${VIEWER_ROW.capture_id}"]`).first();
      await card.waitFor({ state: "visible", timeout: 15_000 });
      await card.click();

      const dialog = page.getByRole("dialog", { name: VIEWER_ROW.window_title });
      await dialog.waitFor({ state: "visible", timeout: 15_000 });
      await page.locator('[aria-label="Zoom 1 of 8"]').waitFor({ state: "visible", timeout: 15_000 });
      /* The frame is decoded and fitted a beat after the dialog paints. */
      await page.waitForTimeout(400);
      const fitted = await dialog.screenshot();

      /* Fit (1×) → 2× → 4×, the scale the PRD's image names. */
      const modifier = process.platform === "darwin" ? "Meta" : "Control";
      await page.keyboard.press(`${modifier}+=`);
      await page.keyboard.press(`${modifier}+=`);
      await page.locator('[aria-label="Zoom 4 of 8"]').waitFor({ state: "visible", timeout: 5_000 });
      await page.waitForTimeout(250);
      const zoomed = await dialog.screenshot();

      return [{ name: "ui-viewer.png", png: compose({ top: [fitted], bottom: zoomed }) }];
    } finally {
      await page.close();
    }
  },
  /** The viewer at 4× panned by a primary-button drag to the lower-right of
   *  the overflowing stored frame (`docs/prd/pan-a-zoomed-capture.md`, R3).
   *  The frame is seeded through the invoke boundary because a browser has no
   *  capture store; the viewer, its drag-pan and its scroll offsets are the
   *  shipping `CaptureViewer`. */
  async "zoom-pan"(browser, baseUrl) {
    const page = await openViewer(browser, { baseUrl, row: VIEWER_ROW, frame: viewerFrame() });
    try {
      const card = page.locator(`[data-capture-id="${VIEWER_ROW.capture_id}"]`).first();
      await card.waitFor({ state: "visible", timeout: 15_000 });
      await card.click();

      const dialog = page.getByRole("dialog", { name: VIEWER_ROW.window_title });
      await dialog.waitFor({ state: "visible", timeout: 15_000 });
      await page.locator('[aria-label="Zoom 1 of 8"]').waitFor({ state: "visible", timeout: 15_000 });
      await page.waitForTimeout(400);

      /* Fit (1×) → 2× → 4×, the scale the PRD's image names. */
      const modifier = process.platform === "darwin" ? "Meta" : "Control";
      await page.keyboard.press(`${modifier}+=`);
      await page.keyboard.press(`${modifier}+=`);
      await page.locator('[aria-label="Zoom 4 of 8"]').waitFor({ state: "visible", timeout: 5_000 });
      await page.waitForTimeout(250);

      /* The 4× frame overflows the stage in both axes: drag from the
         lower-right toward the upper-left, the gesture QA #256 reported,
         until the frame scrolls to its lower-right corner. */
      const stage = dialog.locator("[data-zoom-stage]");
      const box = await stage.boundingBox();
      if (!box) throw new Error("capture: the viewer stage has no box to drag");
      let panned = { left: 0, top: 0, maxLeft: 1, maxTop: 1 };
      for (let drag = 0; drag < 12; drag += 1) {
        await page.mouse.move(box.x + box.width - 30, box.y + box.height - 30);
        await page.mouse.down({ button: "left" });
        await page.mouse.move(box.x + 2, box.y + 2, { steps: 8 });
        await page.mouse.up({ button: "left" });
        const next = await stage.evaluate((node) => ({
          left: node.scrollLeft,
          top: node.scrollTop,
          maxLeft: node.scrollWidth - node.clientWidth,
          maxTop: node.scrollHeight - node.clientHeight,
        }));
        const moved = next.left > panned.left || next.top > panned.top;
        panned = next;
        if ((panned.left >= panned.maxLeft && panned.top >= panned.maxTop) || !moved) break;
      }
      if (panned.maxLeft <= 0 || panned.maxTop <= 0 || panned.left < panned.maxLeft || panned.top < panned.maxTop) {
        throw new Error(`capture: the viewer did not pan to its lower-right (${JSON.stringify(panned)})`);
      }
      await page.waitForTimeout(150);
      const pannedShot = await dialog.screenshot();
      return [{ name: "ui-zoom-pan.png", png: compose({ top: [pannedShot] }) }];
    } finally {
      await page.close();
    }
  },
  /** Settings → Startup: the Launch at login switch on in the dawn theme above
   *  its off night-theme twin (`docs/prd/launch-at-login.md`, the Settings
   *  control the onboarding caption promises). The shell's `set_settings` is
   *  what installs/removes the login agent; this image proves the switch is
   *  drawn with both saved states. */
  async "launch-at-login"(browser, baseUrl) {
    const [dawn, night] = await Promise.all([
      openStartup(browser, { baseUrl, enabled: true, colorScheme: "light" }),
      openStartup(browser, { baseUrl, enabled: false, colorScheme: "dark" }),
    ]);

    return [{ name: "ui-launch-at-login.png", png: composeRows([[dawn], [night]]) }];
  },
};

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const group = GROUPS[args.only];
  if (!group) {
    process.stderr.write(`capture: no group named '${args.only}' (have: ${Object.keys(GROUPS).join(", ")})\n`);
    process.exit(2);
  }

  const out = resolve(args.out);
  mkdirSync(out, { recursive: true });

  const browser = await chromium.launch();
  try {
    const files = await group(browser, args.baseUrl, args);
    for (const file of files) {
      const path = resolve(out, file.name);
      writeFileSync(path, file.png);
      process.stdout.write(`${path} (${readWidth(file.png)}x${readHeight(file.png)})\n`);
    }
  } finally {
    await browser.close();
  }
}

await main();
