import { expect, test, type Page } from "@playwright/test";

/**
 * Timeline paging harness (PRD `reach-the-older-captures`).
 *
 * The timeline window is a browser surface with no Rust behind it in this
 * harness, so the store is stubbed where the shell answers it:
 * `window.__TAURI_INTERNALS__.invoke` but for the commands the view uses. The
 * stub honours `limit`/`offset` over one fixed newest-first store, which is what
 * `capture_store.rs` does with `LIMIT ?4 OFFSET ?5`, and the page under test is
 * the production build `vite preview` serves — so the assertions read what ships.
 */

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
};

/** `LOAD_LIMIT` in `TimelineView.tsx`: the page size the window asks for. */
const PAGE = 1000;

/** Fixed clock, so a day header never depends on the day the suite runs. */
const ANCHOR = Date.UTC(2026, 11, 9, 12, 0, 0);

type StubCall = { cmd: string; args?: Record<string, unknown> };

/** A store of `count` rows, newest first, one capture every ten minutes. */
function store(count: number): StubRow[] {
  return Array.from({ length: count }, (_, index) => ({
    capture_id: `cap-${index}`,
    ts_ms: ANCHOR - index * 600_000,
    scope: "region",
    app: "Safari",
    window_title: `Capture ${index}`,
    w_px: 800,
    h_px: 600,
    scale: 2,
    bytes: 120_000,
  }));
}

/** Serve `rows` through the shell's invoke boundary and open the timeline. */
async function openTimeline(
  page: Page,
  rows: StubRow[],
  { failListAfter = 0, deferListCall = 0 }: { failListAfter?: number; deferListCall?: number } = {},
): Promise<void> {
  await page.addInitScript(
    ({
      rows,
      failListAfter,
      deferListCall,
    }: {
      rows: StubRow[];
      failListAfter: number;
      deferListCall: number;
    }) => {
      const calls: StubCall[] = [];
      let listCalls = 0;
      (window as unknown as Record<string, unknown>).__STORE_CALLS__ = calls;
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          calls.push({ cmd, args });
          if (cmd === "timeline_list") {
            listCalls += 1;
            if (failListAfter > 0 && listCalls > failListAfter) throw new Error("store unavailable");
            const filter = (args?.filter ?? {}) as { limit?: number; offset?: number; text?: string };
            const limit = typeof filter.limit === "number" ? filter.limit : rows.length;
            const offset = typeof filter.offset === "number" ? filter.offset : 0;
            const needle = (filter.text ?? "").trim().toLowerCase();
            const matched = needle
              ? rows.filter((row) =>
                  [row.capture_id, row.app, row.window_title].join(" ").toLowerCase().includes(needle),
                )
              : rows;
            if (deferListCall > 0 && listCalls === deferListCall) {
              const deferred = matched.slice(offset, offset + limit);
              return new Promise((resolve) => {
                (window as unknown as Record<string, unknown>).__RESOLVE_DEFERRED_LIST__ = () =>
                  resolve(deferred);
              });
            }
            return matched.slice(offset, offset + limit);
          }
          if (cmd === "capture_store_stats") {
            return {
              count: rows.length,
              bytes: rows.reduce((sum, row) => sum + row.bytes, 0),
              oldest_ms: rows.length > 0 ? rows[rows.length - 1].ts_ms : null,
            };
          }
          if (cmd === "capture_delete_all") {
            const removed = rows.length;
            rows.length = 0;
            return { captures: { removed }, marked_memory: 0 };
          }
          if (cmd === "capture_delete") {
            const captureId = (args as { captureId?: string } | undefined)?.captureId;
            const index = rows.findIndex((row) => row.capture_id === captureId);
            if (index >= 0) rows.splice(index, 1);
            return null;
          }
          if (cmd === "capture_original") {
            return "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
          }
          return null;
        },
      };
    },
    { rows, failListAfter, deferListCall },
  );
  await page.goto("/?view=timeline");
}

/** The timeline calls the window made, in order. */
async function timelineCalls(page: Page): Promise<StubCall[]> {
  const calls = await page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__STORE_CALLS__ as StubCall[]) ?? [],
  );
  return calls.filter((call) => call.cmd === "timeline_list");
}

/**
 * Walk the render window to the end of the loaded rows. Cards mount sixty at a
 * time by design; the end of them is where older captures are offered.
 */
async function renderEverythingLoaded(page: Page): Promise<void> {
  const more = page.getByRole("button", { name: /^Show \d+ more of \d+$/ });
  for (let click = 0; click < 60; click += 1) {
    if ((await more.count()) === 0) return;
    await more.click();
  }
}

test("loads the next page of captures older than the newest page", async ({ page }) => {
  const rows = store(PAGE + 10);
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  // One page is loaded, and the window says nothing about the ten rows older
  // than it: no control, no second request.
  expect((await timelineCalls(page)).length).toBe(1);

  await renderEverythingLoaded(page);

  const older = page.getByRole("button", { name: "Load older captures" });
  await expect(older).toBeVisible();
  await older.click();

  // The ask carries the offset the window has already loaded...
  const lists = await timelineCalls(page);
  expect(lists.length).toBe(2);
  expect((lists[1].args?.filter as Record<string, unknown>).offset).toBe(PAGE);

  // ...and the older rows are on screen, appended under their own day header.
  await expect(page.getByText("cap-1000", { exact: true })).toBeVisible();
  await expect(page.getByText("cap-1009", { exact: true })).toBeVisible();

  // The second page came back shorter than it asked for, so that was the end of
  // the store: the control is gone and no third page was asked for.
  await expect(older).toHaveCount(0);
  expect((await timelineCalls(page)).length).toBe(2);
});

test("says how many are left and loads them without walking the list", async ({ page }) => {
  const rows = store(PAGE + 10);
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  // One page of two is loaded, and the count line is where the gap is named:
  // how many the window holds, how many are still on disk, and the control
  // that closes it — not a thousand cards later.
  await expect(
    page.getByText("Counts cover the newest 1000 of 1010 captures — 10 older captures are still on disk."),
  ).toBeVisible();
  const load = page.getByRole("button", { name: "Load 10 older captures" });
  await expect(load).toBeVisible();

  await load.click();

  // Every row the press just read is revealed, without walking "Show more"
  // through the first page to reach it.
  await expect(page.getByText("cap-1000", { exact: true })).toBeVisible();
  await expect(page.getByText("cap-1009", { exact: true })).toBeVisible();

  // Every row is loaded now: the line says the count covers all of them, and
  // nothing is left to offer.
  await expect(page.getByText("Counts cover every one of your 1010 captures.")).toBeVisible();
  await expect(load).toHaveCount(0);
  expect((await timelineCalls(page)).length).toBe(2);
});

test("caps the count-row control at one page when more than a page is left", async ({ page }) => {
  const rows = store(PAGE * 2 + 10);
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  // Two pages are left, but a press reads one page, so the label asks for one
  // page instead of promising the whole remainder.
  const load = page.getByRole("button", { name: "Load 1000 older captures (next page)" });
  await expect(load).toBeVisible();
  await load.click();

  await expect(
    page.getByText("Counts cover the newest 2000 of 2010 captures — 10 older captures are still on disk."),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Load 10 older captures" })).toBeVisible();
  const lists = await timelineCalls(page);
  expect(lists.length).toBe(2);
  expect((lists[1].args?.filter as Record<string, unknown>).offset).toBe(PAGE);
});

test("does not offer a load control when one full page is the whole store", async ({ page }) => {
  const rows = store(PAGE);
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  // The count line already says every capture is loaded, and the first page
  // came back full so `exhausted` is still false — no control may offer to read
  // rows the count line says do not exist.
  await expect(page.getByText("Counts cover every one of your 1000 captures.")).toBeVisible();
  await renderEverythingLoaded(page);

  await expect(page.getByRole("button", { name: /^Load .*older/ })).toHaveCount(0);
  expect((await timelineCalls(page)).length).toBe(1);
});

test("keeps the older control usable when a page cannot be read", async ({ page }) => {
  const rows = store(PAGE + 10);
  await openTimeline(page, rows, { failListAfter: 1 });
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  const load = page.getByRole("button", { name: "Load 10 older captures" });
  await load.click();

  await expect(page.getByRole("status")).toHaveText("Could not read older captures. Nothing was changed.");
  await expect(load).toBeEnabled();
  await expect(load).toHaveText("Load 10 older captures");
  expect((await timelineCalls(page)).length).toBe(2);
});

test("ignores an older page that lands after the store was cleared", async ({ page }) => {
  const rows = store(PAGE + 10);
  await openTimeline(page, rows, { deferListCall: 2 });
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Load 10 older captures" }).click();
  await expect(page.getByRole("button", { name: "Reading older captures…" })).toBeVisible();

  await page.getByRole("button", { name: "Delete all captures…" }).click();
  const confirm = page.locator('[data-confirm-delete="true"]');
  await confirm.getByRole("textbox").fill("DELETE");
  await confirm.getByRole("button", { name: "Delete all" }).click();

  await expect(page.getByText("Nothing captured yet.")).toBeVisible();

  // The page read before the clear resolves now; it must not refill the store
  // that the user just emptied.
  await page.evaluate(() => {
    (
      window as unknown as Record<string, unknown> & { __RESOLVE_DEFERRED_LIST__?: () => void }
    ).__RESOLVE_DEFERRED_LIST__?.();
  });
  await expect(page.getByText("Nothing captured yet.")).toBeVisible();
  await expect(page.getByText("cap-1000", { exact: true })).toHaveCount(0);
});

test("keeps the count line honest after deleting a capture in the viewer", async ({ page }) => {
  const rows = store(PAGE + 10);
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  // Bring the whole store in so the count line reads "every", then delete one
  // loaded capture through the viewer the Timeline opens.
  await page.getByRole("button", { name: "Load 10 older captures" }).click();
  await expect(page.getByText("Counts cover every one of your 1010 captures.")).toBeVisible();

  await page.locator('[data-capture-id="cap-0"]').click();
  const viewer = page.getByRole("dialog", { name: "Capture 0" });
  await expect(viewer).toBeVisible();
  await viewer.getByRole("button", { name: "Delete capture" }).click();
  const confirm = page.locator('[data-confirm-delete="true"]');
  await confirm.getByRole("textbox").fill("DELETE");
  await confirm.getByRole("button", { name: "Delete capture" }).click();

  // The row is gone from the list, so the line that counts what is loaded must
  // follow the store instead of claiming a capture that was just deleted.
  await expect(page.getByText("Counts cover every one of your 1009 captures.")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Load \d+ older/ })).toHaveCount(0);
});

test("pages filtered matches without counting them against the whole store", async ({ page }) => {
  const rows = store(PAGE * 2 + 10).map((row, index) => ({
    ...row,
    app: index % 2 === 0 ? "Chrome" : "Safari",
  }));
  await openTimeline(page, rows);
  await expect(page.getByText("cap-0", { exact: true })).toBeVisible();

  await page.getByRole("textbox", { name: "Filter captures" }).fill("Safari");
  // The filtered page has replaced the unfiltered one: odd-indexed Safari rows now lead.
  await expect(page.getByText("cap-1", { exact: true })).toBeVisible();
  await expect(page.getByText("cap-0", { exact: true })).toHaveCount(0);

  // 1005 Safari captures match out of 2010 in the store: one full filtered page
  // of 1000 is loaded, so the line names the newest matches instead of claiming
  // that 1010 store rows are still on disk behind them.
  await expect(page.getByText("Counts cover the newest 1000 captures matching this filter.")).toBeVisible();
  const load = page.getByRole("button", { name: "Load 1000 older matches (next page)" });
  await expect(load).toBeVisible();
  await expect(page.getByText(/of 2010 captures/)).toHaveCount(0);

  await load.click();

  await expect(page.getByText("Counts cover every capture matching this filter — 1005 in total.")).toBeVisible();
  await expect(page.getByRole("button", { name: /older matches/ })).toHaveCount(0);
  const filteredCalls = (await timelineCalls(page)).filter(
    (call) => (call.args?.filter as Record<string, unknown>)?.text === "Safari",
  );
  expect(filteredCalls.length).toBe(2);
  expect((filteredCalls[1].args?.filter as Record<string, unknown>).offset).toBe(PAGE);
});
