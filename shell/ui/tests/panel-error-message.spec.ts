import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement gate for the panel error banner (`docs/prd/show-the-panel-refusal.md`).
 * The shell sends the reason a refusal happened on `panel:error`; the banner
 * must show that sentence instead of the generic "Couldn't reach the model"
 * copy. The browser has no shell, so this spec stubs the invoke/event boundary
 * and drives the production build through it.
 */

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextCallback = 1;
    const scope = window as unknown as Record<string, unknown>;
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
      invoke: (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return Promise.resolve(handler);
        }
        return Promise.resolve(null);
      },
    };
  });
  await page.goto("/?view=panel");
}

async function waitForListeners(page: Page): Promise<void> {
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    if (!listeners) return false;
    return ["panel:complete", "panel:error", "panel:capture", "panel:resting"].every(
      (event) => (listeners.get(event) ?? []).length > 0,
    );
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

test("shows the shell's refusal sentence", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);

  await emit(page, "panel:capture", {
    id: "cap-refuse",
    time: "09:41",
    scope: "window",
    width: 1440,
    height: 900,
  });
  await expect(page.locator(".panel-surface")).toContainText("Context · Window");

  const sentence = "no voice model downloaded — Settings → Models";
  await emit(page, "panel:error", { message: `  ${sentence}  ` });

  const banner = page.locator(".panel-error-banner");
  await expect(banner).toBeVisible();
  const headline = banner.locator('[role="status"] span.flex-1');
  await expect(headline).toHaveText(sentence);
  await expect(banner).not.toContainText("Couldn’t reach the model");
  await expect(banner.getByRole("button", { name: "Retry" })).toBeVisible();
  await expect(banner).toContainText("Last attempt 09:41 · capture cap-refuse kept on disk");
});
