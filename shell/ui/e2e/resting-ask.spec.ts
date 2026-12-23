import { expect, test, type Page } from "@playwright/test";

/**
 * A refused ask, and the Retry that answers it (R4 of
 * `docs/prd/bring-the-brain-back.md`).
 *
 * The shell refuses an ask while the link is down with `Err("brain offline")`
 * before it queues anything (`shell/src-tauri/src/brain.rs:52-58`), and it is
 * what tells the panel the link is resting (`panel:resting` / `panel:ready`,
 * R1 of the same PRD). A browser has neither the process nor the error, so
 * this spec stands in at the two boundaries the shell owns — the invoke
 * command boundary and the event callbacks — and reads what the production
 * build does with them. No timers, no network: what the panel shows is the
 * last thing the shell said.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

/** The answer a finished ask paints, the same text the other panel specs use. */
const ANSWER = "the test suite is failing on the sidecar handshake";

/**
 * Boot the panel as a shell would: commands recorded and answered, events
 * delivered to the callbacks the app registered, and one switch that makes the
 * link refuse an ask the way `BrainLink::send` does.
 */
async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    const flags = { linkDown: false, refusalText: "brain offline" };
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
        if (cmd === "session_ask" && flags.linkDown) {
          /* Tauri rejects with the string the command returned, and the
             command returns `Err("brain offline")` while the link is down.
             `refusalText` lets a test send prose that only contains those
             words, which is a model error and not the link's refusal. */
          throw flags.refusalText;
        }
        return null;
      },
    };
  });
  await page.goto("/?view=panel");
}

/** The panel listens at mount; an event emitted before that goes nowhere. */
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

async function shellCalls(page: Page): Promise<string[]> {
  const calls = await page.evaluate(
    () => ((window as unknown as Record<string, unknown>).__CALLS__ as StubCall[]) ?? [],
  );
  return calls.map((call) => call.cmd);
}

test("a refused ask rests the panel, and Retry asks for a restart", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  /* A finished answer, then the model failure the error banner exists for. */
  await emit(page, "panel:complete", { answer: ANSWER });
  await emit(page, "panel:error", { message: "brain timed out" });
  await expect(page.locator(".panel-error-banner")).toBeVisible();

  /* The core dies while that banner is up. R2 shows the link's own banner over
     whatever is on screen, so both are up: the error is the model's, the
     resting banner is the link's. */
  await emit(page, "panel:resting", { phase: "stopped" });
  await expect(page.locator('[data-resting-phase="stopped"]')).toBeVisible();

  /* Retry here asks the shell for a fresh budget. An ask into a dead link can
     only be refused again, so nothing may be queued. */
  await page.getByRole("button", { name: "Retry" }).click();
  await expect.poll(() => shellCalls(page)).toContain("brain_restart");
  expect(await shellCalls(page)).not.toContain("session_ask");

  /* The core comes back, then is refused again while the panel is asking: the
     orbit has to end in the resting banner, not in the model's error. */
  await emit(page, "panel:ready");
  await expect(page.locator("[data-resting-phase]")).toHaveCount(0);
  await page.evaluate(() => {
    ((window as unknown as Record<string, unknown>).__FLAGS__ as { linkDown: boolean }).linkDown = true;
  });
  await page.getByRole("button", { name: "Retry" }).click();

  /* Retry left the error banner for the thinking state and asked; the shell's
     refusal is the link's own, so the panel lands back on the answer with the
     link's banner over it — and the first Retry asked for a restart, so this
     is the only `session_ask` the shell heard. */
  await expect(surface).toHaveAttribute("data-phase", "complete");
  await expect(page.locator('[data-resting-phase="stopped"]')).toBeVisible();
  await expect(page.locator(".panel-error-banner")).toHaveCount(0);
  await expect(surface).toContainText(ANSWER);
  expect((await shellCalls(page)).filter((cmd) => cmd === "session_ask")).toHaveLength(1);
});

test("a Retry while a restart is already scheduled sends nothing", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  /* A model failure and a core that is already coming back: both banners are
     up, and the error's Retry is in reach. */
  await emit(page, "panel:complete", { answer: ANSWER });
  await emit(page, "panel:error", { message: "brain timed out" });
  await emit(page, "panel:resting", { phase: "restarting" });
  await expect(page.locator('[data-resting-phase="restarting"]')).toBeVisible();

  await page.getByRole("button", { name: "Retry" }).click();

  /* A restart is already scheduled, and the shell refuses a second ask
     (`brain_restart` answers `brain is running`), so the click must not be
     sent at all: a refused invoke is a silent no-op a person cannot see, and
     the banner above already says the retry is coming. */
  await expect(page.locator('[data-resting-phase="restarting"]')).toBeVisible();
  expect(await shellCalls(page)).not.toContain("brain_restart");
  expect(await shellCalls(page)).not.toContain("session_ask");
});

test("an error that only contains the refusal keeps the model's banner", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  await emit(page, "panel:complete", { answer: ANSWER });
  await emit(page, "panel:error", { message: "brain timed out" });
  await expect(page.locator(".panel-error-banner")).toBeVisible();

  /* Only the exact string `BrainLink::send` returns means a dead child
     process (`shell/src-tauri/src/brain.rs:53`). Prose that merely contains
     the words is some other failure, and it must not put the link's banner up
     or a future message would hide a real one. */
  await page.evaluate(() => {
    const flags = (window as unknown as Record<string, unknown>).__FLAGS__ as {
      linkDown: boolean;
      refusalText: string;
    };
    flags.linkDown = true;
    flags.refusalText = "brain offline, but the request was never queued";
  });
  await page.getByRole("button", { name: "Retry" }).click();

  /* The ask was refused with something that is not the link's refusal, so the
     panel leaves the error banner for the orbit it asked for and no resting
     banner is invented. */
  await expect(surface).toHaveAttribute("data-phase", "thinking");
  await expect(page.locator("[data-resting-phase]")).toHaveCount(0);
});

test("an aborted ask returns the panel to ready, not the model-error banner", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  /* A turn is streaming when the user presses Esc. */
  await emit(page, "panel:token", { delta: "half an answer" });
  await expect(surface).toHaveAttribute("data-phase", "streaming");

  /* The shell's abort reply used to arrive as a model error; a stopped ask
     must return to the ready-to-ask state instead of claiming the model could
     not be reached and offering Retry. */
  await emit(page, "panel:error", { message: "aborted by user" });
  await expect(surface).toHaveAttribute("data-phase", "ask");
  await expect(page.locator(".panel-error-banner")).toHaveCount(0);
  await expect(surface).not.toContainText("Couldn’t reach the model");

  /* The dedicated cancel event the supervisor now emits does the same. */
  await emit(page, "panel:token", { delta: "another half" });
  await expect(surface).toHaveAttribute("data-phase", "streaming");
  await emit(page, "panel:ask_cancelled");
  await expect(surface).toHaveAttribute("data-phase", "ask");
  await expect(page.locator(".panel-error-banner")).toHaveCount(0);
});

test("a refused voice ask leaves transcribing for the resting banner", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  /* The shell speaks a PTT ask through its own events: listening, transcribing,
     the transcript, then the link refuses `session.ask` with `brain offline`.
     The refusal must end the transcribing state instead of leaving
     “Transcribing…” on screen forever, and it must not blame the model. */
  await emit(page, "panel:listening");
  await emit(page, "panel:transcribing");
  await emit(page, "panel:transcript", { text: "why did the build fail" });
  await expect(surface).toHaveAttribute("data-phase", "transcribing");

  await emit(page, "panel:error", { message: "brain offline" });
  await expect(surface).toHaveAttribute("data-phase", "ask");
  await expect(page.locator('[data-resting-phase="stopped"]')).toBeVisible();
  await expect(page.locator(".panel-error-banner")).toHaveCount(0);
  await expect(surface).not.toContainText("Couldn’t reach the model");
});

test("a voice failure that only contains the refusal keeps the model's banner", async ({ page }) => {
  await openPanelAsShell(page);
  const surface = page.locator(".panel-surface");
  await expect(surface).toBeVisible();
  await waitForListeners(page);

  await emit(page, "panel:transcribing");
  await expect(surface).toHaveAttribute("data-phase", "transcribing");

  /* Only the exact refusal string is the link's; prose that merely contains
     the words is some other failure and keeps the model's banner. */
  await emit(page, "panel:error", { message: "brain offline, but the request was never queued" });
  await expect(surface).toHaveAttribute("data-phase", "error");
  await expect(page.locator(".panel-error-banner")).toBeVisible();
  await expect(page.locator("[data-resting-phase]")).toHaveCount(0);
});
