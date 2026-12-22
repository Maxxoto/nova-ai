import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement gate for the panel's write path (`docs/prd/write-the-answer-in-place.md`
 * R5/R6). A refusal is a sentence the panel shows, never a silent no-op, and the
 * undo R6 built needs a control a person can click — the panel floats without
 * taking keyboard focus, so a webview ⌘Z keydown never fires in the app.
 *
 * The browser has no shell: this spec stands in at the two boundaries the
 * shell owns — the invoke command boundary and the event callbacks — and reads
 * what the production build does with them.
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
      insertRefusal: "",
      undoRefusal: "",
      copyAffordance: false,
      copyRefusal: "",
      insertThrows: "",
      holdInsert: false,
      holdCopy: false,
    };
    const pending: Record<string, (() => void)[]> = { insert: [], copy: [] };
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
        if (cmd === "panel_write_affordance") {
          if (flags.copyAffordance) {
            return Promise.resolve({
              primary: "copy",
              label: "Copy",
              trust: "Accessibility is not granted — Copy puts the answer on the clipboard.",
              missing_permission: "accessibility",
              settings_pane: "Privacy_Accessibility",
            });
          }
          return Promise.resolve({
            primary: "insert",
            label: "Insert",
            trust: "Accessibility granted — ⌘⏎ writes into the app you captured.",
            missing_permission: null,
            settings_pane: null,
          });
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
        if (cmd === "insert_answer" && flags.insertThrows) {
          /* A synchronous throw from the invoke boundary, not a rejected
             promise: the panel must still turn it into a shown refusal. */
          throw { reason: "secure_input", message: flags.insertThrows };
        }
        if (cmd === "insert_answer" && flags.insertRefusal) {
          return Promise.reject({ reason: "secure_input", message: flags.insertRefusal });
        }
        if (cmd === "insert_answer") {
          const result = { capture_id: "cap-write", target_pid: 4242, method: "accessibility" };
          if (flags.holdInsert) {
            return new Promise((resolve) => pending.insert.push(() => resolve(result)));
          }
          return Promise.resolve(result);
        }
        if (cmd === "undo_insertion" && flags.undoRefusal) {
          return Promise.reject({ reason: "nothing_to_undo", message: flags.undoRefusal });
        }
        if (cmd === "undo_insertion") {
          return Promise.resolve({
            capture_id: "cap-write",
            target_pid: 4242,
            method: "accessibility",
          });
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

async function releasePending(page: Page, key: "insert" | "copy"): Promise<void> {
  await page.evaluate((key) => {
    const pending = (window as unknown as Record<string, unknown>).__PENDING__ as Record<
      string,
      (() => void)[]
    >;
    for (const resolve of pending[key].splice(0)) resolve();
  }, key);
}

test("a refused insertion says why in the panel instead of failing silently", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  const insert = page.getByRole("button", { name: "Insert" });
  await expect(insert).toBeVisible();
  const refusal =
    "A password field has the keyboard in the app that was captured (pid 4242), so Ruoxi did not write there.";
  await setFlag(page, "insertRefusal", refusal);

  await insert.click();
  await expect(page.getByRole("alert")).toContainText(refusal);
  expect((await shellCalls(page)).map((call) => call.cmd)).toContain("insert_answer");
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
});

test("a successful insertion offers Undo, which calls the shell and reports a refusal", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  await page.getByRole("button", { name: "Insert" }).click();
  const undo = page.getByRole("button", { name: "Undo" });
  await expect(undo).toBeVisible();
  const insertCall = (await shellCalls(page)).find((call) => call.cmd === "insert_answer");
  expect(insertCall?.args?.text).toBe(ANSWER);

  const refusal =
    "There is nothing to undo — Ruoxi has not written into that app since it answered.";
  await setFlag(page, "undoRefusal", refusal);

  await undo.click();
  await expect(page.getByRole("alert")).toContainText(refusal);
  expect((await shellCalls(page)).map((call) => call.cmd)).toContain("undo_insertion");
});

test("a second answer clears the previous refusal and hides Undo", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  const refusal =
    "There is nothing to undo — Ruoxi has not written into that app since it answered.";
  await setFlag(page, "insertRefusal", refusal);
  await page.getByRole("button", { name: "Insert" }).click();
  await expect(page.getByRole("alert")).toContainText(refusal);

  await setFlag(page, "insertRefusal", "");
  await emit(page, "panel:complete", { answer: "a different answer" });
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.getByRole("button", { name: "Insert" }).click();
  await expect(page.getByRole("button", { name: "Undo" })).toBeVisible();
  await emit(page, "panel:complete", { answer: "a third answer" });
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
});

test("a synchronous throw from the insert callback shows a refusal, not an uncaught error", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  const refusal = "Insertion threw before it could start.";
  await setFlag(page, "insertThrows", refusal);
  await emit(page, "panel:complete", { answer: ANSWER });

  const uncaught: string[] = [];
  page.on("pageerror", (error) => uncaught.push(String(error)));
  await page.getByRole("button", { name: "Insert" }).click();
  await expect(page.getByRole("alert")).toContainText(refusal);
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
  expect(uncaught).toEqual([]);
});

test("a stale insertion that resolves after a new answer does not mark the new answer inserted", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "holdInsert", true);
  await emit(page, "panel:complete", { answer: ANSWER });

  const insert = page.getByRole("button", { name: "Insert" });
  await insert.click();
  await expect(insert).toBeDisabled();
  await expect
    .poll(async () => (await shellCalls(page)).some((call) => call.cmd === "insert_answer"))
    .toBe(true);

  await emit(page, "panel:complete", { answer: "a newer answer" });
  await expect(page.getByRole("button", { name: "Insert" })).toBeEnabled();
  await releasePending(page, "insert");
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
});

test("the primary action disables while its write is pending, so a double-click writes once", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "holdInsert", true);
  await emit(page, "panel:complete", { answer: ANSWER });

  const insert = page.getByRole("button", { name: "Insert" });
  await insert.click();
  await expect(insert).toBeDisabled();
  await page.evaluate(() => {
    const button = [...document.querySelectorAll("button")].find((el) =>
      el.textContent?.includes("Insert"),
    );
    (button as HTMLButtonElement | undefined)?.click();
  });
  await expect
    .poll(
      async () =>
        (await shellCalls(page)).filter((call) => call.cmd === "insert_answer").length,
    )
    .toBe(1);
  await releasePending(page, "insert");
  await expect(page.getByRole("button", { name: "Undo" })).toBeVisible();
});

test("a refused copy says why in the panel instead of claiming Copied", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "copyAffordance", true);
  const refusal = "The pasteboard could not be written.";
  await setFlag(page, "copyRefusal", refusal);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await expect(copy).toBeVisible();
  await copy.click();
  await expect(page.getByRole("alert")).toContainText(refusal);
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toHaveCount(0);
  expect((await shellCalls(page)).map((call) => call.cmd)).toContain("copy_answer");
});

test("a successful copy confirms with Copied only after the shell writes it", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await setFlag(page, "copyAffordance", true);
  await setFlag(page, "holdCopy", true);
  await emit(page, "panel:complete", { answer: ANSWER });

  const copy = page.getByRole("button", { name: "Copy", exact: true });
  await copy.click();
  await expect
    .poll(async () => (await shellCalls(page)).some((call) => call.cmd === "copy_answer"))
    .toBe(true);
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toHaveCount(0);
  await expect(copy).toBeDisabled();
  const copyCall = (await shellCalls(page)).find((call) => call.cmd === "copy_answer");
  expect(copyCall?.args?.text).toBe(ANSWER);

  await releasePending(page, "copy");
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
});
