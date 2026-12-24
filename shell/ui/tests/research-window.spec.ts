import { expect, test, type Page } from "@playwright/test";

/**
 * R3 of `docs/prd/start-a-research-job.md`: the research question window
 * (`?view=research`) focuses its field, trims and submits `research_start`,
 * refuses blank input in place, keeps the typed question with the shell's
 * refusal sentence verbatim, and closes on Esc or Cancel without starting a
 * job. The browser has no shell, so a stub at the invoke boundary records the
 * commands and answers like `brain.rs` does; the window is the shipping
 * `ResearchWindow` in the production build `vite preview` serves.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

type StubState = {
  calls: StubCall[];
  mode: "pending" | "accept" | "refuse";
  resolve: (() => void) | null;
};

async function installStub(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const state: StubState = { calls: [], mode: "pending", resolve: null };
    const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextId = 1;
    (window as unknown as Record<string, unknown>).__RESEARCH_STUB__ = state;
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
        state.calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          const list = listeners.get(event) ?? [];
          list.push(handler);
          listeners.set(event, list);
          return nextId++;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "research_start") {
          if (state.mode === "refuse") throw "brain offline";
          if (state.mode === "pending") {
            return new Promise((resolve) => {
              state.resolve = () => resolve(null);
            });
          }
          return null;
        }
        if (cmd === "hide_research") return null;
        return null;
      },
    };
  });
}

const callsOf = (page: Page): Promise<StubCall[]> =>
  page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__RESEARCH_STUB__ as StubState).calls,
  );

const researchStarts = async (page: Page): Promise<StubCall[]> =>
  (await callsOf(page)).filter((call) => call.cmd === "research_start");

const hides = async (page: Page): Promise<StubCall[]> =>
  (await callsOf(page)).filter((call) => call.cmd === "hide_research");

test("submits a typed question, shows the panel and keeps the text on shell refusal", async ({
  page,
}) => {
  await installStub(page);
  await page.goto("/?view=research");

  const field = page.getByLabel("Question");
  const submit = page.getByRole("button", { name: "Start research" });
  await expect(field).toBeFocused();

  await field.fill("  what changed in the latest release?  ");
  await submit.click();

  await expect
    .poll(async () => (await researchStarts(page)).length)
    .toBe(1);
  expect((await researchStarts(page))[0].args).toEqual({
    question: "what changed in the latest release?",
  });
  await expect(submit).toBeDisabled();

  /* Enter while the request is in flight must not queue a second job. */
  await field.focus();
  await field.press("Enter");
  expect(await researchStarts(page)).toHaveLength(1);

  /* An accepted start clears the draft; the shell hides the window and shows
     the result panel (R2). */
  await page.evaluate(() => {
    const state = (window as unknown as Record<string, unknown>).__RESEARCH_STUB__ as StubState;
    state.resolve?.();
  });
  await expect(field).toHaveValue("");

  await page.evaluate(() => {
    const state = (window as unknown as Record<string, unknown>).__RESEARCH_STUB__ as StubState;
    state.mode = "refuse";
  });
  await field.fill("  why did the build fail?  ");
  await field.press("Enter");

  await expect
    .poll(async () => (await researchStarts(page)).length)
    .toBe(2);
  expect((await researchStarts(page))[1].args).toEqual({ question: "why did the build fail?" });
  await expect(page.getByRole("alert")).toHaveText("brain offline");
  await expect(field).toHaveValue("  why did the build fail?  ");
});

test("refocuses the question field when the window regains focus", async ({ page }) => {
  await installStub(page);
  await page.goto("/?view=research");

  const field = page.getByLabel("Question");
  await expect(field).toBeFocused();
  await expect
    .poll(async () =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__RESEARCH_STUB__ as StubState).calls.some(
          (call) => call.cmd === "plugin:event|listen" && call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("button", { name: "Start research" }).focus();
  await expect(field).not.toBeFocused();

  await page.evaluate(() => {
    ((window as unknown as Record<string, unknown>).__emitTauri as (event: string) => void)(
      "tauri://focus",
    );
  });
  await expect(field).toBeFocused();
});

test("refuses blank input and closes on Esc without starting a job", async ({ page }) => {
  await installStub(page);
  await page.goto("/?view=research");

  const field = page.getByLabel("Question");
  await expect(field).toBeFocused();

  await field.fill("   ");
  await page.getByRole("button", { name: "Start research" }).click();
  await expect(page.getByRole("alert")).toHaveText("Type a question to research.");
  expect(await researchStarts(page)).toHaveLength(0);

  await page.keyboard.press("Escape");
  await expect.poll(async () => (await hides(page)).length).toBe(1);
  await expect(field).toHaveValue("");
  await expect(page.getByRole("alert")).toHaveCount(0);

  await field.fill("a second draft");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(async () => (await hides(page)).length).toBe(2);
  await expect(field).toHaveValue("");
  expect(await researchStarts(page)).toHaveLength(0);
});
