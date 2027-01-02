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

test("clears a stale refusal and keeps abort and link refusals out", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);

  const surface = page.locator(".panel-surface");
  const banner = page.locator(".panel-error-banner");
  await emit(page, "panel:capture", {
    id: "cap-stale",
    time: "09:41",
    scope: "window",
    width: 1440,
    height: 900,
  });

  await emit(page, "panel:error", { message: "first refusal — Settings → Models" });
  await expect(surface).toHaveAttribute("data-error-message", "first refusal — Settings → Models");
  await expect(banner).toContainText("first refusal — Settings → Models");

  /* A later ask starts and the stale refusal must not survive it. */
  await emit(page, "panel:listening", {});
  await expect(surface).toHaveAttribute("data-phase", "listening");
  await expect(surface).not.toHaveAttribute("data-error-message");
  await expect(banner).toHaveCount(0);

  /* A terminal event clears the previous refusal too. */
  await emit(page, "panel:error", { message: "second refusal" });
  await expect(surface).toHaveAttribute("data-error-message", "second refusal");
  await emit(page, "panel:complete", { answer: "done" });
  await expect(surface).toHaveAttribute("data-phase", "complete");
  await expect(surface).not.toHaveAttribute("data-error-message");
  await expect(banner).toHaveCount(0);

  /* `aborted by user` takes the ask path and stores nothing. */
  await emit(page, "panel:error", { message: "third refusal" });
  await expect(surface).toHaveAttribute("data-error-message", "third refusal");
  await emit(page, "panel:error", { message: "aborted by user" });
  await expect(surface).toHaveAttribute("data-phase", "ask");
  await expect(surface).not.toHaveAttribute("data-error-message");
  await expect(banner).toHaveCount(0);

  /* Retry leaves the error state and drops the refusal sentence. */
  await emit(page, "panel:error", { message: "fourth refusal" });
  await expect(surface).toHaveAttribute("data-error-message", "fourth refusal");
  await banner.getByRole("button", { name: "Retry" }).click();
  await expect(surface).toHaveAttribute("data-phase", "thinking");
  await expect(surface).not.toHaveAttribute("data-error-message");
  await expect(banner).toHaveCount(0);

  /* A link refusal keeps an existing answer and the resting banner, never the error banner. */
  await emit(page, "panel:complete", { answer: "kept answer" });
  await emit(page, "panel:error", { message: "fifth refusal" });
  await expect(surface).toHaveAttribute("data-error-message", "fifth refusal");
  await emit(page, "panel:error", { message: "brain offline" });
  await expect(surface).toHaveAttribute("data-phase", "complete");
  await expect(surface).not.toHaveAttribute("data-error-message");
  await expect(banner).toHaveCount(0);
  await expect(page.locator(".panel-surface")).toContainText("kept answer");
});

test("falls back to the generic sentence", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);

  const surface = page.locator(".panel-surface");
  const banner = page.locator(".panel-error-banner");
  const generic = "Couldn’t reach the model. Your capture is safe locally.";

  await emit(page, "panel:capture", {
    id: "cap-blank",
    time: "09:42",
    scope: "window",
    width: 1440,
    height: 900,
  });
  await expect(surface).toContainText("Context · Window");

  const payloads: unknown[] = [null, {}, { message: "" }, { message: "  \t\n  " }];
  for (const payload of payloads) {
    await emit(page, "panel:listening", {});
    await expect(surface).toHaveAttribute("data-phase", "listening");

    await emit(page, "panel:error", payload);

    await expect(banner).toBeVisible();
    const headline = banner.locator('[role="status"] span.flex-1');
    await expect(headline).toHaveText(generic);
    await expect(headline).not.toBeEmpty();
    await expect(surface).not.toHaveAttribute("data-error-message");
    await expect(banner.getByRole("button", { name: "Retry" })).toBeVisible();
    await expect(banner).toContainText("Last attempt 09:42 · capture cap-blank kept on disk");
  }
});

test("disables Retry when the panel has no shell handler", async ({ page }) => {
  await page.goto("/?view=panel&state=error");
  const banner = page.locator(".panel-error-banner");
  await expect(banner).toBeVisible();
  await expect(banner.getByRole("button", { name: "Retry" })).toBeDisabled();
});
