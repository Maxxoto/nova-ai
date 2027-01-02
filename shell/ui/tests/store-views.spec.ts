import { expect, test, type Page } from "@playwright/test";

/**
 * `docs/prd/keep-the-store-views-current.md` (RFC-0027): Settings and Timeline
 * show the local capture store, so a window that regains focus must re-read it
 * instead of keeping the snapshot from when it opened. The browser has no
 * shell, so the invoke boundary and `listenTauri`'s event plugin are stubbed
 * here; the views are the shipping `SettingsWindow` / `MemorySection` /
 * `TimelineView` in the production build `vite preview` serves.
 */

type Call = { cmd: string; args?: Record<string, unknown> };

type StoreViewsStub = {
  calls: Call[];
  cleared: boolean;
  snippet: string;
  holdMemory: boolean;
  heldCompleted: number;
  releaseRefresh: () => void;
};

type TimelineRow = {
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

type TimelineStub = {
  calls: Call[];
  rows: TimelineRow[];
  holdCount: number;
  heldCompleted: number;
  releaseRefresh: () => void;
};

declare global {
  interface Window {
    __STORE_VIEWS_STUB__: StoreViewsStub;
    __STORE_VIEWS_TIMELINE_STUB__: TimelineStub;
    __emitTauri: (event: string, payload?: unknown) => void;
  }
}

async function openSettingsWithStub(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const stub: StoreViewsStub = {
      calls: [],
      cleared: false,
      snippet: "A fact learned from a capture.",
      holdMemory: false,
      heldCompleted: 0,
      releaseRefresh: () => {},
    };
    let holdPromise: Promise<void> | null = null;
    let holdResolve: (() => void) | null = null;
    const holdMemory = async (): Promise<boolean> => {
      if (!stub.holdMemory) return false;
      stub.holdMemory = false;
      if (!holdPromise) {
        holdPromise = new Promise<void>((resolve) => {
          holdResolve = resolve;
        });
      }
      await holdPromise;
      return true;
    };
    stub.releaseRefresh = () => {
      holdResolve?.();
      holdPromise = null;
      holdResolve = null;
    };
    const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextId = 1;
    window.__STORE_VIEWS_STUB__ = stub;
    window.__emitTauri = (event: string, payload?: unknown) => {
      for (const id of listeners.get(event) ?? [])
        callbacks.get(id)?.({ payload });
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { payload: unknown }) => void) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        stub.calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const list = listeners.get(event) ?? [];
          list.push(Number(args?.handler ?? 0));
          listeners.set(event, list);
          return nextId++;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "get_settings") {
          return {
            offline: true,
            pause_captures: false,
            default_scope: "window",
            panel_placement: "near",
            panel_open_as: "mini",
            fullscreen_display_id: null,
            ptt_hotkey: "F8",
            dismiss_hotkey: "Alt+Shift+D",
            quota_gb: 5,
            retention_days: null,
          };
        }
        if (cmd === "capture_store_stats") {
          return stub.cleared
            ? { count: 0, bytes: 0, oldest_ms: null }
            : { count: 1, bytes: 120_000, oldest_ms: 1_758_211_353_000 };
        }
        if (cmd === "memory_list") {
          const result = [
            {
              id: "mem_deleted_ref",
              kind: "semantic",
              created: "2026-12-15T00:00:00.000Z",
              source_refs: [stub.cleared ? "[deleted-capture]" : "cap_del_01"],
              snippet: stub.snippet,
            },
          ];
          if (await holdMemory()) stub.heldCompleted += 1;
          return result;
        }
        if (cmd === "memory_archived_list") return [];
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return {
            screen_recording: true,
            microphone: "granted",
            accessibility: true,
          };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");
}

test("Settings memory re-reads the swept refs when the window regains focus", async ({
  page,
}) => {
  await openSettingsWithStub(page);

  const memory = page.locator("#memory");
  const privacy = page.locator("#privacy");
  await expect(memory).toContainText("cap_del_01");
  await expect(privacy).toContainText("1 capture");

  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_STUB__.calls.some(
          (call) =>
            call.cmd === "plugin:event|listen" &&
            call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // Another window clears the store while Settings sits in the background.
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_STUB__;
    stub.cleared = true;
    window.__emitTauri("tauri://focus");
  });

  await expect(memory).toContainText("[deleted-capture]");
  await expect(memory).not.toContainText("cap_del_01");
  await expect(privacy).toContainText("No captures yet.");

  // A second focus refresh proves the Settings listener stays live after the
  // first: restoring the store in another window re-reads the original refs.
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_STUB__;
    stub.cleared = false;
    window.__emitTauri("tauri://focus");
  });
  await expect(memory).toContainText("cap_del_01");
  await expect(memory).not.toContainText("[deleted-capture]");
  await expect(privacy).toContainText("1 capture");
});

test("Settings memory keeps the newer focus refresh when an older in-flight answer lands last", async ({
  page,
}) => {
  await openSettingsWithStub(page);
  const memory = page.locator("#memory");
  await expect(memory).toContainText("A fact learned from a capture.");

  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_STUB__.calls.some(
          (call) =>
            call.cmd === "plugin:event|listen" &&
            call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // The first focus refresh reads the stale label and is held in flight.
  const beforeHeldCalls = await page.evaluate(
    () => window.__STORE_VIEWS_STUB__.calls.length,
  );
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_STUB__;
    stub.snippet = "stale-answer";
    stub.holdMemory = true;
    window.__emitTauri("tauri://focus");
  });
  await expect
    .poll(async () =>
      page.evaluate(
        (since) =>
          window.__STORE_VIEWS_STUB__.calls
            .slice(since)
            .some((call) => call.cmd === "memory_list"),
        beforeHeldCalls,
      ),
    )
    .toBe(true);

  // A newer focus refresh answers fresh-answer before the held one lands.
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_STUB__;
    stub.snippet = "fresh-answer";
    window.__emitTauri("tauri://focus");
  });
  await expect(memory).toContainText("fresh-answer");

  // Release the older answer last; the generation guard keeps fresh-answer.
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_STUB__;
    stub.releaseRefresh();
  });
  await expect
    .poll(async () =>
      page.evaluate(() => window.__STORE_VIEWS_STUB__.heldCompleted),
    )
    .toBe(1);
  await settleUi(page);
  await expect(memory).toContainText("fresh-answer");
  await expect(memory).not.toContainText("stale-answer");
});

/** Let any pending result delivery and React commit finish before asserting. */
async function settleUi(page: Page): Promise<void> {
  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
      }),
  );
}

async function openTimelineWithStub(page: Page, count: number): Promise<void> {
  await page.addInitScript((initialCount: number) => {
    const anchor = Date.UTC(2026, 11, 24, 12, 0, 0);
    const rows = Array.from({ length: initialCount }, (_, index) => ({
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
    const stub = {
      calls: [] as Call[],
      rows,
      holdCount: 0,
      heldCompleted: 0,
      releaseRefresh: () => {},
    };
    let holdPromise: Promise<void> | null = null;
    let holdResolve: (() => void) | null = null;
    const holdRefresh = async (): Promise<boolean> => {
      if (stub.holdCount <= 0) return false;
      stub.holdCount -= 1;
      if (!holdPromise) {
        holdPromise = new Promise<void>((resolve) => {
          holdResolve = resolve;
        });
      }
      await holdPromise;
      return true;
    };
    stub.releaseRefresh = () => {
      stub.holdCount = 0;
      holdResolve?.();
      holdPromise = null;
      holdResolve = null;
    };
    const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextId = 1;
    window.__STORE_VIEWS_TIMELINE_STUB__ = stub;
    window.__emitTauri = (event: string, payload?: unknown) => {
      for (const id of listeners.get(event) ?? [])
        callbacks.get(id)?.({ payload });
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { payload: unknown }) => void) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        stub.calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const list = listeners.get(event) ?? [];
          list.push(Number(args?.handler ?? 0));
          listeners.set(event, list);
          return nextId++;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "timeline_list") {
          const filter =
            ((args?.filter ?? {}) as Record<string, unknown>) ?? {};
          const text =
            typeof filter.text === "string"
              ? filter.text.trim().toLowerCase()
              : "";
          const matching = text
            ? rows.filter((row) =>
                [row.capture_id, row.app, row.window_title].some((value) =>
                  value.toLowerCase().includes(text),
                ),
              )
            : rows;
          const offset = typeof filter.offset === "number" ? filter.offset : 0;
          const limit =
            typeof filter.limit === "number" ? filter.limit : matching.length;
          const result = matching
            .slice(offset, offset + limit)
            .map((row) => ({ ...row }));
          if (await holdRefresh()) stub.heldCompleted += 1;
          return result;
        }
        if (cmd === "capture_store_stats") {
          const result = {
            count: rows.length,
            bytes: rows.reduce((sum, row) => sum + row.bytes, 0),
            oldest_ms: rows[rows.length - 1]?.ts_ms ?? null,
          };
          if (await holdRefresh()) stub.heldCompleted += 1;
          return result;
        }
        if (cmd === "capture_delete") {
          const id = String(args?.captureId ?? "");
          const index = rows.findIndex((row) => row.capture_id === id);
          if (index >= 0) rows.splice(index, 1);
          return null;
        }
        if (cmd === "capture_thumbnail") return null;
        return null;
      },
    };
  }, count);
  await page.goto("/?view=timeline");
}

test("Timeline store views: keeps its store count and cards in step on focus and filter change", async ({
  page,
}) => {
  await openTimelineWithStub(page, 26);
  const storeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Store" }),
  });
  const scopeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Captures by scope" }),
  });

  await expect(page.locator("[data-capture-id]")).toHaveCount(26);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 26 captures.",
  );

  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_TIMELINE_STUB__.calls.some(
          (call) =>
            call.cmd === "plugin:event|listen" &&
            call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // A capture saved elsewhere arrives while Timeline stays open. Until the
  // window is focused again it still shows the snapshot it loaded.
  const beforeFocusCalls = await page.evaluate(
    () => window.__STORE_VIEWS_TIMELINE_STUB__.calls.length,
  );
  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "window",
        app: "Terminal",
        window_title: "New capture",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 140_000,
      });
    },
    { captureId: "cap_27", tsMs: Date.UTC(2026, 11, 24, 12, 1, 0) },
  );
  await expect(page.locator('[data-capture-id="cap_27"]')).toHaveCount(0);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();

  // Focusing the window re-reads the rows and the store stats together.
  await page.evaluate(() => window.__emitTauri("tauri://focus"));
  await expect(page.locator('[data-capture-id="cap_27"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(27);
  await expect(storeCard.getByText("27", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 27 captures.",
  );

  const focusCalls = await page.evaluate(
    (since) => window.__STORE_VIEWS_TIMELINE_STUB__.calls.slice(since),
    beforeFocusCalls,
  );
  expect(
    focusCalls.some(
      (call) =>
        call.cmd === "timeline_list" &&
        ((call.args?.filter ?? {}) as Record<string, unknown>).text ===
          undefined,
    ),
  ).toBe(true);
  expect(focusCalls.some((call) => call.cmd === "capture_store_stats")).toBe(
    true,
  );

  // A second capture arrives, then the text filter changes: the stats must be
  // re-read in the same pass as the rows instead of keeping the older count.
  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "region",
        app: "Notes",
        window_title: "Capture 28",
        w_px: 900,
        h_px: 700,
        scale: 2,
        bytes: 110_000,
      });
    },
    { captureId: "cap_28", tsMs: Date.UTC(2026, 11, 24, 12, 2, 0) },
  );
  const beforeFilterCalls = await page.evaluate(
    () => window.__STORE_VIEWS_TIMELINE_STUB__.calls.length,
  );
  const filter = page.getByLabel("Filter captures");
  await filter.fill("Capture");
  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_TIMELINE_STUB__.calls.some(
          (call) =>
            call.cmd === "timeline_list" &&
            ((call.args?.filter ?? {}) as Record<string, unknown>).text ===
              "Capture",
        ),
      ),
    )
    .toBe(true);
  await expect(storeCard.getByText("28", { exact: true })).toBeVisible();
  const filterCalls = await page.evaluate(
    (since) => window.__STORE_VIEWS_TIMELINE_STUB__.calls.slice(since),
    beforeFilterCalls,
  );
  expect(filterCalls.some((call) => call.cmd === "capture_store_stats")).toBe(
    true,
  );

  await filter.fill("");
  await expect(page.locator('[data-capture-id="cap_28"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(28);
  await expect(storeCard.getByText("28", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 28 captures.",
  );

  // A second focus refresh proves the listener stays live after the first: the
  // handler bumps the reload key with the functional update form.
  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "window",
        app: "Safari",
        window_title: "Capture 29",
        w_px: 1000,
        h_px: 700,
        scale: 2,
        bytes: 105_000,
      });
      window.__emitTauri("tauri://focus");
    },
    { captureId: "cap_29", tsMs: Date.UTC(2026, 11, 24, 12, 3, 0) },
  );
  await expect(page.locator('[data-capture-id="cap_29"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(29);
  await expect(storeCard.getByText("29", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 29 captures.",
  );
});

test("Timeline store views: keeps the newer refresh when an older in-flight refresh answers last", async ({
  page,
}) => {
  await openTimelineWithStub(page, 26);
  const storeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Store" }),
  });
  const scopeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Captures by scope" }),
  });
  await expect(page.locator("[data-capture-id]")).toHaveCount(26);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 26 captures.",
  );
  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_TIMELINE_STUB__.calls.some(
          (call) =>
            call.cmd === "plugin:event|listen" &&
            call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // The first focus refresh is in flight while a second capture arrives; its
  // rows and stats answers are computed now (27) and held until released.
  const beforeHeldCalls = await page.evaluate(
    () => window.__STORE_VIEWS_TIMELINE_STUB__.calls.length,
  );
  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "window",
        app: "Terminal",
        window_title: "Capture 27",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 140_000,
      });
      stub.holdCount = 2;
      window.__emitTauri("tauri://focus");
    },
    { captureId: "cap_27", tsMs: Date.UTC(2026, 11, 24, 12, 1, 0) },
  );
  await expect
    .poll(async () =>
      page.evaluate((since) => {
        const calls = window.__STORE_VIEWS_TIMELINE_STUB__.calls.slice(since);
        return (
          calls.some((call) => call.cmd === "timeline_list") &&
          calls.some((call) => call.cmd === "capture_store_stats")
        );
      }, beforeHeldCalls),
    )
    .toBe(true);

  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "region",
        app: "Notes",
        window_title: "Capture 28",
        w_px: 900,
        h_px: 700,
        scale: 2,
        bytes: 110_000,
      });
      window.__emitTauri("tauri://focus");
    },
    { captureId: "cap_28", tsMs: Date.UTC(2026, 11, 24, 12, 2, 0) },
  );
  await expect(page.locator('[data-capture-id="cap_28"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(28);
  await expect(storeCard.getByText("28", { exact: true })).toBeVisible();

  // Release the older answers (27 rows and count) last; the generation guard
  // must keep the newer 28-row state instead of letting them overwrite it.
  await page.evaluate(() => {
    const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
    stub.releaseRefresh();
  });
  await expect
    .poll(async () =>
      page.evaluate(() => window.__STORE_VIEWS_TIMELINE_STUB__.heldCompleted),
    )
    .toBe(2);
  await settleUi(page);
  await expect(page.locator('[data-capture-id="cap_28"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(28);
  await expect(storeCard.getByText("28", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 28 captures.",
  );
});

test("Timeline single-capture delete keeps a newer focus refresh when its older stats answer lands last", async ({
  page,
}) => {
  await openTimelineWithStub(page, 26);
  const storeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Store" }),
  });
  const scopeCard = page.locator("section", {
    has: page.getByRole("heading", { name: "Captures by scope" }),
  });
  await expect(page.locator("[data-capture-id]")).toHaveCount(26);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();
  await expect
    .poll(async () =>
      page.evaluate(() =>
        window.__STORE_VIEWS_TIMELINE_STUB__.calls.some(
          (call) =>
            call.cmd === "plugin:event|listen" &&
            call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // Delete one card from the viewer; hold the store-stats confirmation it
  // issues after the optimistic decrement so it can land late.
  await page.locator('[data-capture-id="cap_01"]').first().click();
  const viewer = page.getByRole("dialog", { name: "Capture 1" });
  await expect(viewer).toBeVisible();
  await viewer.getByRole("button", { name: "Delete capture" }).click();
  const beforeDeleteStats = await page.evaluate(
    () => window.__STORE_VIEWS_TIMELINE_STUB__.calls.length,
  );
  await page.evaluate(() => {
    window.__STORE_VIEWS_TIMELINE_STUB__.holdCount = 1;
  });
  const confirm = page.getByRole("dialog", { name: "Delete this capture?" });
  await confirm.getByLabel("Confirmation").fill("DELETE");
  await confirm.getByRole("button", { name: "Delete capture" }).click();
  await expect
    .poll(async () =>
      page.evaluate(
        (since) =>
          window.__STORE_VIEWS_TIMELINE_STUB__.calls
            .slice(since)
            .some((call) => call.cmd === "capture_store_stats"),
        beforeDeleteStats,
      ),
    )
    .toBe(true);
  await expect(page.locator("[data-capture-id]")).toHaveCount(25);

  // A new capture arrives and the window regains focus: the fresh pass sees
  // 26 captures before the held delete confirmation (25) is released.
  await page.evaluate(
    ({ captureId, tsMs }) => {
      const stub = window.__STORE_VIEWS_TIMELINE_STUB__;
      stub.rows.unshift({
        capture_id: captureId,
        ts_ms: tsMs,
        scope: "window",
        app: "Terminal",
        window_title: "Capture 27",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 140_000,
      });
      window.__emitTauri("tauri://focus");
    },
    { captureId: "cap_27", tsMs: Date.UTC(2026, 11, 24, 12, 1, 0) },
  );
  await expect(page.locator('[data-capture-id="cap_27"]')).toBeVisible();
  await expect(page.locator("[data-capture-id]")).toHaveCount(26);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();

  // Release the older delete confirmation last; it must not overwrite the
  // newer 26-capture store count beside the 26 cards.
  await page.evaluate(() => {
    window.__STORE_VIEWS_TIMELINE_STUB__.releaseRefresh();
  });
  await expect
    .poll(async () =>
      page.evaluate(() => window.__STORE_VIEWS_TIMELINE_STUB__.heldCompleted),
    )
    .toBe(1);
  await settleUi(page);
  await expect(page.locator("[data-capture-id]")).toHaveCount(26);
  await expect(storeCard.getByText("26", { exact: true })).toBeVisible();
  await expect(scopeCard).toContainText(
    "Counts cover every one of your 26 captures.",
  );
});
