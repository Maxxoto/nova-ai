import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement gate for the panel's Ask/Research choice (`docs/prd/research-from-the-panel.md`
 * R1). The browser has no shell, so this spec stands in at the two boundaries the shell owns —
 * the invoke command boundary and the event callbacks — and reads what the production build
 * does with them.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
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
        if (cmd === "get_settings") {
          return { offline: false, ptt_hotkey: "Alt+Shift+V", pause_captures: false };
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
    return [
      "panel:complete",
      "panel:error",
      "panel:resting",
      "panel:ready",
      "panel:token",
      "panel:ask_cancelled",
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

async function shellCalls(page: Page): Promise<StubCall[]> {
  return page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__CALLS__ as StubCall[]) ?? [],
  );
}

test("choosing Research labels the take and tells the shell", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:ask_cancelled");

  const ask = page.getByRole("button", { name: "Ask", exact: true });
  const research = page.getByRole("button", { name: "Research", exact: true });
  await expect(ask).toBeVisible();
  await expect(research).toBeVisible();
  await expect(ask).toHaveAttribute("aria-pressed", "true");
  await expect(research).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".ptt-label")).toHaveText("Hold ⌥⇧V to ask");

  await research.click();
  await expect(research).toHaveAttribute("aria-pressed", "true");
  await expect(ask).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".ptt-label")).toHaveText("Hold ⌥⇧V to research");
  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "set_ask_mode"))
    .toEqual([{ cmd: "set_ask_mode", args: { mode: "research" } }]);

  await ask.click();
  await expect(ask).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".ptt-label")).toHaveText("Hold ⌥⇧V to ask");
  await expect
    .poll(async () => (await shellCalls(page)).filter((call) => call.cmd === "set_ask_mode"))
    .toEqual([
      { cmd: "set_ask_mode", args: { mode: "research" } },
      { cmd: "set_ask_mode", args: { mode: "ask" } },
    ]);
});

test("a refused or empty research take leaves the panel ready", async ({ page }) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await waitForListeners(page);
  await emit(page, "panel:ask_cancelled");

  const research = page.getByRole("button", { name: "Research", exact: true });
  await research.click();
  await expect(research).toHaveAttribute("aria-pressed", "true");

  /* A cancelled or empty take: the shell announces transcribing and then the
     existing ask-cancelled event, so the panel must return to the same
     research-ready state with the choice, pill label and no job started. */
  await emit(page, "panel:transcribing");
  await expect(page.locator(".panel-surface")).toHaveAttribute("data-phase", "transcribing");
  await emit(page, "panel:ask_cancelled");
  await expect(page.locator(".panel-surface")).toHaveAttribute("data-phase", "ask");
  await expect(research).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".ptt-label")).toHaveText("Hold ⌥⇧V to research");

  /* A take whose brain link refuses the job (`brain offline`) shows the
     existing resting banner over the research-ready panel, never the model
     error banner, a spinner or a stale research plan from an earlier job. */
  await emit(page, "panel:research_plan", { questions: ["stale earlier question"] });
  await emit(page, "panel:tool_step", { step: 5, of: 12, tool: "web_fetch" });
  await expect(page.locator(".panel-surface")).toHaveAttribute("data-phase", "thinking");
  await emit(page, "panel:transcribing");
  await expect(page.locator(".panel-surface")).toHaveAttribute("data-phase", "transcribing");
  await expect(page.getByText("stale earlier question")).toHaveCount(0);
  await emit(page, "panel:transcript", { text: "what changed in the release?" });
  await emit(page, "panel:error", { message: "brain offline" });
  await expect(page.locator(".panel-surface")).toHaveAttribute("data-phase", "ask");
  const resting = page.getByRole("status").filter({ hasText: "Ruoxi is resting" });
  await expect(resting).toBeVisible();
  await expect(resting).toHaveAttribute("data-resting-phase", "stopped");
  await expect(page.getByText("stale earlier question")).toHaveCount(0);
  await expect(page.getByText("Step 5 of 12")).toHaveCount(0);
  await expect(research).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".ptt-label")).toHaveText("Hold ⌥⇧V to research");

  const calls = await shellCalls(page);
  expect(
    calls.filter((call) =>
      ["research_start", "session_ask", "voice_ask_stop", "voice_ask_start"].includes(call.cmd),
    ),
  ).toEqual([]);
});
