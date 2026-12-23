import { expect, test, type Page } from "@playwright/test";

/**
 * R5 follow-up of `docs/prd/honour-the-default-scope.md` (QA bug #258): a
 * refused capture sends an anti-scoped ask (`capture_ids: []`) and emits no
 * `panel:capture`, so the panel used to keep the previous ask's context row and
 * citation chip on the new answer. The shell now emits `panel:capture_cleared`
 * when an ask carries no capture; the panel must drop the stale capture without
 * touching the unscoped answer.
 */

type Call = { cmd: string; args?: Record<string, unknown> };

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: Call[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextCallback = 1;
    const settings = { offline: false, ptt_hotkey: "Alt+Shift+V", pause_captures: false };

    scope.__CALLS__ = calls;
    scope.__LISTENERS__ = listeners;
    scope.__EMIT__ = (event: string, payload: unknown) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, payload });
    };
    scope.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { event: string; payload: unknown }) => void) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return handler;
        }
        if (cmd === "get_settings") return settings;
        return null;
      },
    };
  });
}

async function waitForPanelListeners(page: Page): Promise<void> {
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    if (!listeners) return false;
    return [
      "panel:capture",
      "panel:capture_cleared",
      "panel:capture_skipped",
      "panel:listening",
      "panel:complete",
    ].every((event) => (listeners.get(event) ?? []).length > 0);
  });
}

async function emit(page: Page, event: string, payload: unknown = {}): Promise<void> {
  await page.evaluate(
    ({ event, payload }) => {
      const emitEvent = (window as unknown as Record<string, unknown>).__EMIT__ as (
        event: string,
        payload: unknown,
      ) => void;
      emitEvent(event, payload);
    },
    { event, payload },
  );
}

test("a refused capture clears the previous context row and citation from the answer", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await page.goto("/?view=panel&state=ask");
  await waitForPanelListeners(page);

  const surface = page.locator(".panel-surface");

  // The first ask took a capture: the panel draws its row and citation.
  await emit(page, "panel:capture", {
    id: "cap_old",
    time: "14:02",
    scope: "window",
    width: 1440,
    height: 900,
  });
  await expect(surface.locator(".ctx")).toContainText("Context · Window");
  await emit(page, "panel:complete", { answer: "scoped answer", live_source: { refs: [] } });
  await expect(surface).toContainText("cap_old");

  // The next unboxed ask's refresh is refused: the shell drops the old capture
  // and says so; the unscoped answer must carry neither row nor chip.
  await emit(page, "panel:listening");
  await emit(page, "panel:transcribing");
  await emit(page, "panel:capture_cleared");
  await emit(page, "panel:complete", { answer: "unscoped answer", live_source: { refs: [] } });

  const ctxRow = surface.locator(".ctx");
  await expect(ctxRow).toHaveCount(0);
  await expect(surface.getByRole("button", { name: /cap_old/ })).toHaveCount(0);
  await expect(surface).toContainText("unscoped answer");
});

test("a paused capture clears the previous context row and citation from the answer", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await page.goto("/?view=panel&state=ask");
  await waitForPanelListeners(page);

  const surface = page.locator(".panel-surface");

  await emit(page, "panel:capture", {
    id: "cap_old",
    time: "14:02",
    scope: "window",
    width: 1440,
    height: 900,
  });
  await expect(surface.locator(".ctx")).toContainText("Context · Window");
  await emit(page, "panel:complete", { answer: "scoped answer", live_source: { refs: [] } });
  await expect(surface).toContainText("cap_old");

  // Captures are paused for the next ask: the shell reports the refusal instead
  // of a capture, and the panel must drop the old row and chip and name the
  // pause.
  await emit(page, "panel:listening");
  await emit(page, "panel:transcribing");
  await emit(page, "panel:capture_skipped", { reason: "captures are paused" });
  await emit(page, "panel:complete", { answer: "unscoped answer", live_source: { refs: [] } });

  const ctxRow = surface.locator(".ctx");
  await expect(ctxRow).toHaveCount(1);
  await expect(ctxRow).toContainText("no capture — captures are paused");
  await expect(surface.getByRole("button", { name: /cap_old/ })).toHaveCount(0);
  await expect(surface).toContainText("unscoped answer");
});
