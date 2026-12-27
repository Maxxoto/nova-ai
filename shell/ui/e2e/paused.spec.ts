import { expect, test, type Page } from "@playwright/test";
import { PAUSED_WORDS } from "../src/components/panel/paused";

/**
 * The paused state in the window (R6 of `docs/prd/honour-the-pause-switch.md`).
 *
 * The shell owns `pause_captures`: the panel reads it from `get_settings` on
 * first paint and follows the tray's own `settings:changed` event, without a
 * restart. A browser has neither the tray nor the saved profile, so this spec
 * stands in at the two boundaries the shell owns — the invoke command and the
 * event callbacks — the same way the resting spec does.
 */

type Call = { cmd: string; args?: Record<string, unknown> };

async function openPanelAsShell(page: Page, pauseCaptures: boolean): Promise<void> {
  await page.addInitScript(
    (initial: { pauseCaptures: boolean }) => {
      const scope = window as unknown as Record<string, unknown>;
      const calls: Call[] = [];
      const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
      const listeners = new Map<string, number[]>();
      const settings = {
        offline: false,
        ptt_hotkey: "Alt+Shift+V",
        pause_captures: initial.pauseCaptures,
      };
      let nextCallback = 1;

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
    },
    { pauseCaptures },
  );
}

/** The panel registers its listeners in sequence; wait until ours is live. */
async function waitForSettingsListener(page: Page): Promise<void> {
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    if (!listeners) return false;
    return (listeners.get("settings:changed") ?? []).length > 0;
  });
}

async function emit(page: Page, event: string, payload: unknown): Promise<void> {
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

test("the panel header shows the saved pause on first paint and follows the tray toggle", async ({
  page,
}) => {
  await openPanelAsShell(page, true);
  await page.goto("/?view=panel&state=complete");

  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  const chip = surface.locator("header .panel-paused-chip");
  await expect(chip).toBeVisible();
  await expect(chip).toHaveText("captures paused");

  await waitForSettingsListener(page);

  // The tray flips the switch off: the chip clears without a restart.
  await emit(page, "settings:changed", { offline: false, pause_captures: false });
  await expect(chip).toHaveCount(0);

  // And on again: the chip returns in the same window.
  await emit(page, "settings:changed", { offline: false, pause_captures: true });
  await expect(chip).toBeVisible();
  await expect(chip).toHaveText("captures paused");
});

test("the mini mark names the pause in its state line and tooltip and clears it on the toggle", async ({
  page,
}) => {
  await openPanelAsShell(page, true);
  await page.goto("/?view=panel&mode=mini");

  const mark = page.locator(".mini");
  await expect(mark).toBeVisible();
  await expect(mark).toHaveAttribute("data-state-line", "captures paused");
  await expect(mark).toHaveAttribute("title", "Ruoxi · captures paused");
  await expect(mark).toHaveAttribute("aria-label", "Ruoxi — captures paused. Open the panel.");

  await waitForSettingsListener(page);

  await emit(page, "settings:changed", { offline: false, pause_captures: false });
  await expect(mark).toHaveAttribute("data-state-line", "ready");
  await expect(mark).toHaveAttribute("title", "Ruoxi · ready");
  await expect(mark).toHaveAttribute("aria-label", "Ruoxi — ready. Open the panel.");

  await emit(page, "settings:changed", { offline: false, pause_captures: true });
  await expect(mark).toHaveAttribute("data-state-line", "captures paused");
});

test("a new ask clears the skipped-capture line left by an earlier paused ask", async ({ page }) => {
  await openPanelAsShell(page, false);
  await page.goto("/?view=panel");
  await waitForSettingsListener(page);

  await emit(page, "panel:capture_skipped", { reason: PAUSED_WORDS });
  const skipped = page.locator(".panel-surface .ctx-skipped");
  await expect(skipped).toContainText(`no capture — ${PAUSED_WORDS}`);

  // A new push-to-talk ask starts listening: the stale line must go before any
  // new capture or skip arrives, so a failed grab cannot keep painting it.
  await emit(page, "panel:listening", {});
  await expect(skipped).toHaveCount(0);

  await emit(page, "panel:capture_skipped", { reason: PAUSED_WORDS });
  await expect(skipped).toContainText(`no capture — ${PAUSED_WORDS}`);
  await emit(page, "panel:transcribing", {});
  await expect(skipped).toHaveCount(0);
});

test("the onboarding Ready step shows a real start failure but stays quiet on a pause refusal", async ({
  page,
}) => {
  await page.addInitScript((pausedWords: string) => {
    const scope = window as unknown as Record<string, unknown>;
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const settings = { offline: true, ptt_hotkey: "Alt+Shift+V", pause_captures: false };
    let nextCallback = 1;
    let starts = 0;
    scope.__START_CALLS__ = () => starts;
    scope.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { event: string; payload: unknown }) => void) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return settings;
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        if (cmd === "start_region_capture") {
          starts += 1;
          throw starts === 1 ? pausedWords : "display unavailable";
        }
        return null;
      },
    };
  }, PAUSED_WORDS);
  await page.goto("/?view=onboarding&step=ready");

  const button = page.getByRole("button", { name: "Open capture" });
  await button.click();
  await page.waitForFunction(
    () => ((window as unknown as Record<string, unknown>).__START_CALLS__ as () => number)() === 1,
  );
  await expect(page.getByRole("alert")).toHaveCount(0);

  await button.click();
  await page.waitForFunction(
    () => ((window as unknown as Record<string, unknown>).__START_CALLS__ as () => number)() === 2,
  );
  await expect(page.getByRole("alert")).toHaveText("display unavailable");
});
