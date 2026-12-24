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
};

async function openSettingsWithStub(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const stub: StoreViewsStub = { calls: [], cleared: false };
    const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextId = 1;
    (window as unknown as Record<string, unknown>).__STORE_VIEWS_STUB__ = stub;
    (window as unknown as Record<string, unknown>).__emitTauri = (
      event: string,
      payload?: unknown,
    ) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ payload });
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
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
          return [
            {
              id: "mem_deleted_ref",
              kind: "semantic",
              created: "2026-12-15T00:00:00.000Z",
              source_refs: [stub.cleared ? "[deleted-capture]" : "cap_del_01"],
              snippet: "A fact learned from a capture.",
            },
          ];
        }
        if (cmd === "memory_archived_list") return [];
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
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
        (
          (window as unknown as Record<string, unknown>).__STORE_VIEWS_STUB__ as StoreViewsStub
        ).calls.some(
          (call) => call.cmd === "plugin:event|listen" && call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // Another window clears the store while Settings sits in the background.
  await page.evaluate(() => {
    const stub = (window as unknown as Record<string, unknown>)
      .__STORE_VIEWS_STUB__ as StoreViewsStub;
    stub.cleared = true;
    ((window as unknown as Record<string, unknown>).__emitTauri as (event: string) => void)(
      "tauri://focus",
    );
  });

  await expect(memory).toContainText("[deleted-capture]");
  await expect(memory).not.toContainText("cap_del_01");
  await expect(privacy).toContainText("No captures yet.");
});
