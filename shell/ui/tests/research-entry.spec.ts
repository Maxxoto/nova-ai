import { expect, test, type Page } from "@playwright/test";

/**
 * Requirement gate for `docs/prd/research-entry-point.md` R2 (and later R3/R4).
 * The browser has no shell: this spec stands in at the two boundaries the shell
 * owns — the invoke command boundary and the event callbacks — and reads what
 * the shipping `ResultPanel` does with them.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const pending: Array<{
      resolve: (value: unknown) => void;
      reject: (reason?: unknown) => void;
    }> = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__RESEARCH_PENDING__ = pending;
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
        if (cmd === "research_start") {
          return new Promise((resolve, reject) => {
            pending.push({ resolve, reject });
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
    return ["panel:research_plan", "panel:research_compose"].every(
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

async function settleResearch(
  page: Page,
  mode: "resolve" | "reject",
  value?: unknown,
): Promise<void> {
  await page.evaluate(
    ({ mode, value }) => {
      const pending = (window as unknown as Record<string, unknown>).__RESEARCH_PENDING__ as Array<{
        resolve: (value: unknown) => void;
        reject: (reason?: unknown) => void;
      }>;
      const entry = pending.shift();
      if (!entry) throw new Error("no pending research_start call");
      if (mode === "resolve") entry.resolve(value);
      else entry.reject(value);
    },
    { mode, value },
  );
}

async function shellCalls(page: Page): Promise<StubCall[]> {
  return page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__CALLS__ as StubCall[]) ?? [],
  );
}

test("opens the composer and refuses an empty question", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);

  const research = page.getByRole("button", { name: "Research…" });
  await expect(research).toBeVisible();
  await expect(research).toBeEnabled();
  await research.click();

  const composer = page.getByRole("region", { name: "Start a research job" });
  await expect(composer).toBeVisible();
  const field = page.getByLabel("Research question");
  await expect(field).toBeVisible();
  await expect(field).toBeFocused();
  await expect(page.getByRole("button", { name: "Start research" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Cancel" })).toBeVisible();

  await field.fill("   ");
  await page.getByRole("button", { name: "Start research" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  expect((await shellCalls(page)).filter((call) => call.cmd === "research_start")).toHaveLength(0);

  await field.fill("Does Esc start this?");
  await page.keyboard.press("Escape");
  await expect(composer).toHaveCount(0);
  expect((await shellCalls(page)).filter((call) => call.cmd === "research_start")).toHaveLength(0);

  await expect(research).toBeEnabled();
  await emit(page, "panel:research_plan", { questions: ["What is the cap?"] });
  await expect(page.getByText("What is the cap?")).toBeVisible();
  await expect(research).toBeDisabled();
});

test("submits the trimmed question and enters the job", async ({ page }) => {
  await openPanelAsShell(page);
  await waitForListeners(page);

  await emit(page, "panel:research_plan", { questions: ["Earlier question"] });
  await emit(page, "panel:tool_step", { step: 2, of: 12, tool: "web_search" });
  await emit(page, "panel:complete", { answer: "Prior answer from the last ask." });
  await expect(page.getByText("Prior answer from the last ask.")).toBeVisible();

  const research = page.getByRole("button", { name: "Research…" });
  // The seeded prior turn was a finished research job, so R4's New research
  // control is what reopens the composer before this job starts.
  await page.getByRole("button", { name: "New research" }).click();
  const composer = page.getByRole("region", { name: "Start a research job" });
  await expect(composer).toBeVisible();
  const field = page.getByLabel("Research question");
  await field.fill("  What is the cap?  ");
  const submit = page.getByRole("button", { name: "Start research" });
  await submit.click();

  await expect(submit).toBeDisabled();
  await expect(field).toBeDisabled();
  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "research_start").length)
    .toBe(1);
  const calls = (await shellCalls(page)).filter((call) => call.cmd === "research_start");
  expect(calls[0].args).toEqual({ question: "What is the cap?" });
  await expect(page.getByText("Prior answer from the last ask.")).toBeVisible();

  await settleResearch(page, "resolve", null);
  await expect(composer).toHaveCount(0);
  await expect(page.getByText("Prior answer from the last ask.")).toHaveCount(0);
  // The accepted start disables the control before the first research event
  // arrives, so a second job cannot fire in the gap before the plan.
  await expect(research).toBeDisabled();

  await emit(page, "panel:research_plan", { questions: ["What is the cap?"] });
  await emit(page, "panel:tool_step", { step: 3, of: 12, tool: "web_fetch" });
  await expect(page.getByText("What is the cap?")).toBeVisible();
  await expect(page.getByText("Step 3 of 12")).toBeVisible();
  await expect(research).toBeDisabled();
});

test("keeps the question on refusal and offers New research", async ({ page }) => {
  await openPanelAsShell(page);
  await waitForListeners(page);

  await emit(page, "panel:complete", { answer: "Prior answer from the last ask." });
  await expect(page.getByText("Prior answer from the last ask.")).toBeVisible();

  const research = page.getByRole("button", { name: "Research…" });
  await research.click();
  const composer = page.getByRole("region", { name: "Start a research job" });
  const field = page.getByLabel("Research question");
  await expect(composer).toBeVisible();
  await field.fill("  Does offline still cite?  ");
  await page.getByRole("button", { name: "Start research" }).click();

  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "research_start").length)
    .toBe(1);
  const refused = (await shellCalls(page)).filter((call) => call.cmd === "research_start");
  expect(refused[0].args).toEqual({ question: "Does offline still cite?" });

  await settleResearch(page, "reject", "brain offline");

  await expect(composer).toBeVisible();
  await expect(field).toHaveValue("  Does offline still cite?  ");
  await expect(page.getByRole("alert")).toHaveText("brain offline");
  await expect(page.getByText("Prior answer from the last ask.")).toBeVisible();
  await expect(page.getByText(/Step \d+ of/)).toHaveCount(0);

  await page.getByRole("button", { name: "Start research" }).click();
  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "research_start").length)
    .toBe(2);
  await settleResearch(page, "resolve", null);
  await expect(composer).toHaveCount(0);
  await expect(page.getByText("Prior answer from the last ask.")).toHaveCount(0);

  await emit(page, "panel:research_plan", { questions: ["Does offline still cite?"] });
  await emit(page, "panel:tool_step", { step: 1, of: 12, tool: "web_search" });
  await emit(page, "panel:complete", {
    answer: "Offline mode is on, so no web sources were consulted and this brief is unsourced.",
  });
  await expect(
    page.getByText("Offline mode is on, so no web sources were consulted and this brief is unsourced."),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /·/ })).toHaveCount(0);

  const newAfterComplete = page.getByRole("button", { name: "New research" });
  await expect(newAfterComplete).toBeVisible();
  await newAfterComplete.click();
  await expect(composer).toBeVisible();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(composer).toHaveCount(0);

  const newAfterAbort = page.getByRole("button", { name: "New research" });
  await newAfterAbort.click();
  await field.fill("What stopped?");
  await page.getByRole("button", { name: "Start research" }).click();
  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "research_start").length)
    .toBe(3);
  await settleResearch(page, "resolve", null);

  await emit(page, "panel:research_plan", { questions: ["What stopped?"] });
  await emit(page, "panel:tool_step", { step: 2, of: 12, tool: "web_fetch" });
  await emit(page, "panel:aborted", { answer: "Partial finding from the stopped job." });
  await expect(page.getByText("Partial finding from the stopped job.")).toBeVisible();

  const newAfterAborted = page.getByRole("button", { name: "New research" });
  await expect(newAfterAborted).toBeVisible();
  await newAfterAborted.click();
  await expect(composer).toBeVisible();
  await expect(field).toBeFocused();
});

test("clears a finished research plan when an ordinary retry starts", async ({ page }) => {
  await openPanelAsShell(page);
  await waitForListeners(page);

  await emit(page, "panel:research_plan", { questions: ["Earlier question"] });
  await emit(page, "panel:tool_step", { step: 2, of: 12, tool: "web_search" });
  await emit(page, "panel:complete", { answer: "Finished research brief." });
  await expect(page.getByText("Finished research brief.")).toBeVisible();
  await expect(page.getByRole("button", { name: "New research" })).toBeVisible();

  await emit(page, "panel:error", { message: "model failed" });
  await page.getByRole("button", { name: "Retry" }).click();

  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "session_ask").length)
    .toBe(1);
  const research = page.getByRole("button", { name: "Research…" });
  await expect(research).toBeEnabled();
  await expect(research).toHaveAttribute("title", "Start a research job");
});
