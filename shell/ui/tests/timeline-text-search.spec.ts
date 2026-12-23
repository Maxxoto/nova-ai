import { expect, test, type Page } from "@playwright/test";

/**
 * R4 of `docs/prd/find-a-capture-by-its-text.md`: search the whole store by
 * recognized screen text.
 *
 * The timeline window is driven through the shell's invoke boundary, where a
 * store stub honours the `text` filter over every row — not just the newest
 * page — and returns the `text_match` excerpt the Rust store computes. The
 * page under test is the production build `vite preview` serves.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

type StubRow = {
  capture_id: string;
  ts_ms: number;
  scope: string;
  app: string;
  window_title: string;
  w_px: number;
  h_px: number;
  scale: number;
  bytes: number;
  ocr_text?: string;
};

/** `LOAD_LIMIT` in `TimelineView.tsx`: the page the window asks for. */
const PAGE = 1000;
const ANCHOR = Date.UTC(2026, 11, 9, 12, 0, 0);

/** A newest page of 1000 metadata rows plus one older OCR-only capture. */
function store(): StubRow[] {
  const rows: StubRow[] = Array.from({ length: PAGE }, (_, index) => ({
    capture_id: `cap-${index}`,
    ts_ms: ANCHOR - index * 60_000,
    scope: "window",
    app: index === 0 ? "Notes" : "Safari",
    window_title: index === 0 ? "Verification checklist" : `Capture ${index}`,
    w_px: 800,
    h_px: 600,
    scale: 2,
    bytes: 120_000,
    ocr_text: index === 0 ? "Review the checklist before release" : undefined,
  }));
  rows.push({
    capture_id: "cap-ocr-old",
    ts_ms: ANCHOR - PAGE * 60_000,
    scope: "window",
    app: "Terminal",
    window_title: "Build log",
    w_px: 1200,
    h_px: 800,
    scale: 2,
    bytes: 180_000,
    ocr_text: "ERROR: verification token expired while refreshing session",
  });
  return rows;
}

async function openTimeline(page: Page, rows: StubRow[]): Promise<void> {
  await page.addInitScript(
    (initialRows: StubRow[]) => {
      const calls: StubCall[] = [];
      (window as unknown as Record<string, unknown>).__STORE_CALLS__ = calls;

      const answer = (filter: Record<string, unknown>) => {
        const text = typeof filter.text === "string" ? filter.text.trim().toLowerCase() : "";
        const matching = text
          ? initialRows.filter((row) =>
              [row.capture_id, row.app, row.window_title, row.ocr_text ?? ""].some((value) =>
                value.toLowerCase().includes(text),
              ),
            )
          : initialRows;
        const offset = typeof filter.offset === "number" ? filter.offset : 0;
        const limit = typeof filter.limit === "number" ? filter.limit : matching.length;
        return matching.slice(offset, offset + limit).map((row) => {
          const ocr = row.ocr_text;
          const text_match = text && ocr && ocr.toLowerCase().includes(text) ? ocr : undefined;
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
          };
          return text_match ? { ...base, text_match } : base;
        });
      };

      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          calls.push({ cmd, args });
          if (cmd === "timeline_list") {
            const filter = ((args?.filter ?? {}) as Record<string, unknown>) ?? {};
            const text = typeof filter.text === "string" ? filter.text.trim() : "";
            if (text === "stale") {
              return new Promise((resolve) => {
                (window as unknown as Record<string, unknown>).__RESOLVE_STALE__ = () =>
                  resolve([
                    {
                      capture_id: "cap-stale-result",
                      ts_ms: 1_767_000_000_000,
                      scope: "window",
                      app: "Safari",
                      window_title: "Stale response",
                      w_px: 800,
                      h_px: 600,
                      scale: 2,
                      bytes: 100_000,
                    },
                  ]);
              });
            }
            return answer(filter);
          }
          if (cmd === "capture_store_stats") {
            return {
              count: initialRows.length,
              bytes: initialRows.reduce((sum, row) => sum + row.bytes, 0),
              oldest_ms: initialRows[initialRows.length - 1].ts_ms,
            };
          }
          return null;
        },
      };
    },
    rows,
  );
  await page.goto("/?view=timeline");
}

async function timelineCalls(page: Page): Promise<StubCall[]> {
  const calls = await page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__STORE_CALLS__ as StubCall[]) ?? [],
  );
  return calls.filter((call) => call.cmd === "timeline_list");
}

test("searches the whole store and explains a screen text match", async ({ page }) => {
  const rows = store();
  await openTimeline(page, rows);
  await expect(page.locator('[data-capture-id="cap-0"]')).toBeVisible();
  expect((await timelineCalls(page)).length).toBe(1);

  const filter = page.getByLabel("Filter captures");
  await filter.fill("verification");

  // The query left the window: it asks the shell for text matches across the
  // whole store, on the first page size the timeline already uses.
  await expect(page.locator('[data-capture-id="cap-ocr-old"]')).toBeVisible({ timeout: 15_000 });
  const searchCalls = await timelineCalls(page);
  const search = searchCalls.find(
    (call) => ((call.args?.filter ?? {}) as Record<string, unknown>).text === "verification",
  );
  expect(search).toBeTruthy();
  const searchFilter = (search?.args?.filter ?? {}) as Record<string, unknown>;
  expect(searchFilter.limit).toBe(PAGE);
  expect(searchFilter.offset ?? 0).toBe(0);

  // The older capture matched only through recognized screen text, and its card
  // shows the excerpt so the person sees why it matched.
  const ocrCard = page.locator('[data-capture-id="cap-ocr-old"]');
  await expect(ocrCard).toContainText("ERROR: verification token expired while refreshing session");
  // The metadata match has no screen-text excerpt.
  const metadataCard = page.locator('[data-capture-id="cap-0"]');
  await expect(metadataCard).toContainText("Verification checklist");
  await expect(metadataCard.locator("[data-text-match]")).toHaveCount(0);

  // A slower earlier query cannot overwrite a newer one.
  await filter.fill("stale");
  await page.waitForFunction(() => {
    const calls = ((window as unknown as Record<string, unknown>).__STORE_CALLS__ as StubCall[]) ?? [];
    return calls.some(
      (call) =>
        call.cmd === "timeline_list" &&
        ((call.args?.filter ?? {}) as Record<string, unknown>).text === "stale",
    );
  });
  await filter.fill("verification");
  await expect(page.locator('[data-capture-id="cap-ocr-old"]')).toBeVisible({ timeout: 15_000 });
  await page.evaluate(() => {
    ((window as unknown as Record<string, unknown>).__RESOLVE_STALE__ as (() => void) | undefined)?.();
  });
  await page.waitForTimeout(200);
  await expect(page.locator('[data-capture-id="cap-stale-result"]')).toHaveCount(0);
  await expect(page.locator('[data-capture-id="cap-ocr-old"]')).toBeVisible();

  // Clearing restores the unfiltered newest-first first page.
  await page.getByRole("button", { name: "Clear filter" }).click();
  await expect
    .poll(async () => (await timelineCalls(page)).some((call) => {
      const filterArg = (call.args?.filter ?? {}) as Record<string, unknown>;
      return filterArg.text === undefined && (filterArg.offset ?? 0) === 0;
    }))
    .toBe(true);
  await expect(page.locator('[data-capture-id="cap-ocr-old"]')).toHaveCount(0);
  await expect(page.locator('[data-capture-id="cap-0"]')).toBeVisible();
});
