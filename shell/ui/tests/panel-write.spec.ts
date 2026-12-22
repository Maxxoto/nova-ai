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
    const flags = { insertRefusal: "", undoRefusal: "", copyAffordance: false, copyRefusal: "" };
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__FLAGS__ = flags;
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
        if (cmd === "panel_write_affordance") {
          if (flags.copyAffordance) {
            return {
              primary: "copy",
              label: "Copy",
              trust: "Accessibility is not granted — Copy puts the answer on the clipboard.",
              missing_permission: "accessibility",
              settings_pane: "Privacy_Accessibility",
            };
          }
          return {
            primary: "insert",
            label: "Insert",
            trust: "Accessibility granted — ⌘⏎ writes into the app you captured.",
            missing_permission: null,
            settings_pane: null,
          };
        }
        if (cmd === "copy_answer" && flags.copyRefusal) {
          throw flags.copyRefusal;
        }
        if (cmd === "copy_answer") {
          return null;
        }
        if (cmd === "insert_answer" && flags.insertRefusal) {
          throw { reason: "secure_input", message: flags.insertRefusal };
        }
        if (cmd === "insert_answer") {
          return { capture_id: "cap-write", target_pid: 4242, method: "accessibility" };
        }
        if (cmd === "undo_insertion" && flags.undoRefusal) {
          throw { reason: "nothing_to_undo", message: flags.undoRefusal };
        }
        if (cmd === "undo_insertion") {
          return { capture_id: "cap-write", target_pid: 4242, method: "accessibility" };
        }
        return null;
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

test("a refused insertion says why in the panel instead of failing silently", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:complete", { answer: ANSWER });

  const insert = page.getByRole("button", { name: "Insert" });
  await expect(insert).toBeVisible();
  const refusal =
    "A password field has the keyboard in the app that was captured (pid 4242), so Ruoxi did not write there.";
  await page.evaluate((text) => {
    ((window as unknown as Record<string, unknown>).__FLAGS__ as { insertRefusal: string }).insertRefusal =
      text;
  }, refusal);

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
  await page.evaluate((text) => {
    ((window as unknown as Record<string, unknown>).__FLAGS__ as { undoRefusal: string }).undoRefusal =
      text;
  }, refusal);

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
  await page.evaluate((text) => {
    ((window as unknown as Record<string, unknown>).__FLAGS__ as { insertRefusal: string }).insertRefusal =
      text;
  }, refusal);
  await page.getByRole("button", { name: "Insert" }).click();
  await expect(page.getByRole("alert")).toContainText(refusal);

  await page.evaluate(() => {
    ((window as unknown as Record<string, unknown>).__FLAGS__ as { insertRefusal: string }).insertRefusal =
      "";
  });
  await emit(page, "panel:complete", { answer: "a different answer" });
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.getByRole("button", { name: "Insert" }).click();
  await expect(page.getByRole("button", { name: "Undo" })).toBeVisible();
  await emit(page, "panel:complete", { answer: "a third answer" });
  await expect(page.getByRole("button", { name: "Undo" })).toHaveCount(0);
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
  await emit(page, "panel:complete", { answer: ANSWER });

  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByRole("button", { name: "Copied", exact: true })).toBeVisible();
  const copyCall = (await shellCalls(page)).find((call) => call.cmd === "copy_answer");
  expect(copyCall?.args?.text).toBe(ANSWER);
});
