import { expect, test, type Page } from "@playwright/test";

/**
 * The result panel's answer action is Copy: the finished answer goes to the
 * pasteboard, never into another app. A refusal is a sentence the panel shows,
 * never a silent no-op, and the confirmation waits for the shell's promise.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

const ANSWER = "the test suite is failing on the sidecar handshake";

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    const flags = {
      copyRefusal: "",
      holdCopy: false,
    };
    const pending: Record<string, (() => void)[]> = { copy: [] };
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__FLAGS__ = flags;
    scope.__PENDING__ = pending;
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
        calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return Promise.resolve(handler);
        }
        if (cmd === "copy_answer" && flags.copyRefusal) {
          return Promise.reject(flags.copyRefusal);
        }
        if (cmd === "copy_answer") {
          if (flags.holdCopy) {
            return new Promise((resolve) => pending.copy.push(() => resolve(null)));
          }
          return Promise.resolve(null);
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
    return ["panel:complete", "panel:error", "panel:resting", "panel:ready"].every(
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

async function shellCalls(page: Page): Promise<StubCall[]> {
  return page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__CALLS__ as StubCall[]) ?? [],
  );
}

async function setFlag(page: Page, key: string, value: unknown): Promise<void> {
  await page.evaluate(
    ({ key, value }) => {
      ((window as unknown as Record<string, unknown>).__FLAGS__ as Record<string, unknown>)[key] =
        value;
    },
    { key, value },
  );
}

async function releasePending(page: Page, key: "copy"): Promise<void> {
  await page.evaluate((key) => {
    const pending = (window as unknown as Record<string, unknown>).__PENDING__ as Record<
      string,
      (() => void)[]
    >;
    for (const resolve of pending[key].splice(0)) resolve();
  }, key);
}

test("the finished answer offers a compact Copy icon and no Insert action", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await expect(copy).toBeVisible();
  await expect(copy.locator("svg")).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Insert" })).toHaveCount(0);

  await copy.click();
  await expect
    .poll(async () => (await shellCalls(page)).some((call) => call.cmd === "copy_answer"))
    .toBe(true);
  const copyCall = (await shellCalls(page)).find((call) => call.cmd === "copy_answer");
  expect(copyCall?.args?.text).toBe(ANSWER);
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
});

test("a refused copy says why in the panel instead of claiming Copied", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  const refusal = "The pasteboard could not be written.";
  await setFlag(page, "copyRefusal", refusal);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await copy.click();
  await expect(page.getByRole("alert")).toContainText(refusal);
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toHaveCount(0);
  expect((await shellCalls(page)).map((call) => call.cmd)).toContain("copy_answer");
});

test("a successful copy confirms with Copied only after the shell writes it", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "holdCopy", true);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await copy.click();
  await expect
    .poll(async () => (await shellCalls(page)).some((call) => call.cmd === "copy_answer"))
    .toBe(true);
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toHaveCount(0);
  await expect(copy).toBeDisabled();

  await releasePending(page, "copy");
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
});

test("a pending copy sends one request even on a double-click", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "holdCopy", true);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await page.evaluate(() => {
    const button = [...document.querySelectorAll("button")].find(
      (el) => el.getAttribute("aria-label") === "Copy",
    ) as HTMLButtonElement | undefined;
    button?.click();
    button?.click();
  });
  await expect(copy).toBeDisabled();
  await expect
    .poll(
      async () =>
        (await shellCalls(page)).filter((call) => call.cmd === "copy_answer").length,
    )
    .toBe(1);
  await releasePending(page, "copy");
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
});

test("a new answer clears the previous refusal and Copied state", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  const refusal = "The pasteboard could not be written.";
  await setFlag(page, "copyRefusal", refusal);
  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText(refusal);

  await setFlag(page, "copyRefusal", "");
  await emit(page, "panel:complete", { answer: "a different answer" });
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
  await emit(page, "panel:complete", { answer: "a third answer" });
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toHaveCount(0);
});
