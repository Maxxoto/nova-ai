import { expect, test, type Page } from "@playwright/test";

/**
 * R2 of `docs/prd/live-conversation.md`: starting a live conversation asks the
 * Tauri shell to join the configured LiveKit room, the shell's `live:state`
 * event drives the panel, and collapsing the panel to its mini mark never
 * stops the shell session — only an explicit Stop does.
 */
type StubCall = { cmd: string; args?: Record<string, unknown> };

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    const live: { state: string; room: string; error: string } = {
      state: "idle",
      room: "ruoxi-live",
      error: "",
    };
    let settings: { offline: boolean; ptt_hotkey: string; pause_captures: boolean } = {
      offline: false,
      ptt_hotkey: "Alt+Shift+V",
      pause_captures: false,
    };
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__LISTENERS__ = listeners;
    scope.__SET_SETTINGS__ = (next: { offline?: boolean; pause_captures?: boolean }) => {
      settings = { ...settings, ...next };
      scope.__EMIT__("settings:changed", settings);
    };
    scope.__EMIT__ = (event: string, payload: unknown) => {
      if (event === "live:state" && payload && typeof payload === "object") {
        const next = payload as { state?: string; room?: string; error?: string };
        if (typeof next.state === "string") live.state = next.state;
        if (typeof next.room === "string") live.room = next.room;
        if (typeof next.error === "string") live.error = next.error;
      }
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
        if (cmd === "live_conversation_state") {
          return Promise.resolve({ ...live });
        }
        if (cmd === "live_conversation_start") {
          live.state = "connecting";
          live.error = "";
          return Promise.resolve({ ...live });
        }
        if (cmd === "live_conversation_stop") {
          live.state = "stopped";
          live.error = "";
          return Promise.resolve({ ...live });
        }
        if (cmd === "live_conversation_set_mute") {
          return Promise.resolve({ ...live, muted: Boolean(args?.muted) });
        }
        if (cmd === "get_settings") {
          return Promise.resolve({ ...settings });
        }
        return Promise.resolve(null);
      },
    };
  });
  await page.goto("/?view=panel");
}

async function callsOf(page: Page, cmd: string): Promise<StubCall[]> {
  return page.evaluate(
    (name) =>
      (((window as unknown as Record<string, unknown>).__CALLS__ as StubCall[]) ?? []).filter(
        (call) => call.cmd === name,
      ),
    cmd,
  );
}

async function emitLiveState(page: Page, state: string): Promise<void> {
  await page.evaluate((next) => {
    const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
      event: string,
      payload: unknown,
    ) => void;
    emit("live:state", { state: next, room: "ruoxi-live", error: "" });
  }, state);
}

async function emitLiveLevel(page: Page, mic: number): Promise<void> {
  await page.evaluate((value) => {
    const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
      event: string,
      payload: unknown,
    ) => void;
    emit("live:level", { mic: value });
  }, mic);
}

test("starting a live conversation reaches the shell and survives collapsing the panel", async ({ page }) => {
  await openPanelAsShell(page);
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    return (listeners?.get("live:state") ?? []).length > 0;
  });

  await expect(page.getByRole("button", { name: "Start live conversation" })).toBeVisible();
  await page.getByRole("button", { name: "Start live conversation" }).click();

  await expect.poll(async () => (await callsOf(page, "live_conversation_start")).length).toBe(1);
  const liveStatus = page.locator('[data-live-state]').getByRole("status");
  await expect(liveStatus).toContainText("Connecting.");
  await expect(page.getByRole("button", { name: "Cancel live conversation" })).toBeVisible();

  await emitLiveState(page, "live");
  await expect(liveStatus).toContainText("Listening.");
  const stop = page.getByRole("button", { name: "End live conversation" });
  await expect(stop).toBeVisible();

  // The live stage waveform grows with the shell's live:level mic input, so
  // the person sees their voice reaching Ruoxi before any transcript arrives.
  const wave = page.locator("[data-live-wave]");
  await expect(wave).toBeVisible();
  await expect(wave).toHaveAttribute("data-active", "true");
  await expect(wave).toHaveAttribute("data-mic-level", "0.00");
  const bars = wave.locator(".live-wave-bar");
  await expect(bars).toHaveCount(9);
  await emitLiveLevel(page, 0.8);
  await expect(wave).toHaveAttribute("data-mic-level", "0.80");
  const heights = await bars.evaluateAll((els) =>
    els.map((el) => parseFloat((el as HTMLElement).style.height)),
  );
  expect(Math.max(...heights)).toBeGreaterThan(10);

  // Transcript and phase: agent turn events fill the thread and the state
  // word follows thinking/speaking without ending the session.
  await page.evaluate(() => {
    const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
      event: string,
      payload: unknown,
    ) => void;
    emit("live:phase", { phase: "thinking" });
    emit("live:turn", { role: "user", text: "What changed in the spacing?", at: 1700 });
  });
  await expect(liveStatus).toContainText("Thinking.");
  const thread = page.locator(".live-thread");
  await expect(thread).toContainText("What changed in the spacing?");
  await expect(thread).toContainText("You");
  await page.evaluate(() => {
    const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
      event: string,
      payload: unknown,
    ) => void;
    emit("live:phase", { phase: "speaking" });
    emit("live:turn", { role: "assistant", text: "The gap is 8px [cap_1]", at: 1701, citations: ["cap_1"] });
  });
  await expect(liveStatus).toContainText("Speaking.");
  await expect(thread).toContainText("The gap is 8px");
  await expect(thread.locator(".live-turn-dot.agent")).toHaveCount(1);

  // Mute is a toggle that limits the mic without ending the session.
  await page.getByRole("button", { name: "Mute microphone" }).click();
  await expect.poll(async () => (await callsOf(page, "live_conversation_set_mute")).length).toBe(1);
  await expect(page.getByRole("button", { name: "Unmute microphone" })).toBeVisible();
  await page.getByRole("button", { name: "Unmute microphone" }).click();
  await expect.poll(async () => (await callsOf(page, "live_conversation_set_mute")).length).toBe(2);

  // Collapse to the 44px mini mark: the shell session stays alive and the
  // panel sends no stop command while the panel is out of the way.
  await page.getByRole("button", { name: "Collapse to mini" }).click();
  const mini = page.locator('[data-live="true"]');
  await expect(mini).toBeVisible();
  await expect(mini.locator(".mini-live-ring")).toBeVisible();
  expect((await callsOf(page, "live_conversation_stop")).length).toBe(0);

  // Reopen: the live state came from the shell and the end control is back.
  await mini.dblclick();
  await expect(page.getByRole("button", { name: "End live conversation" })).toBeVisible();
  expect((await callsOf(page, "live_conversation_stop")).length).toBe(0);

  await page.getByRole("button", { name: "End live conversation" }).click();
  await expect.poll(async () => (await callsOf(page, "live_conversation_stop")).length).toBe(1);
  await expect(page.locator("[data-live-ended]")).toContainText("Live ended");
  await expect(page.locator("[data-live-ended]")).toContainText("2 turns");
  await expect(page.getByRole("button", { name: "Last capture answer" })).toBeVisible();
  await page.getByRole("button", { name: "Last capture answer" }).click();
  await expect(page.locator("[data-live-ended]")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Start live conversation" })).toBeVisible();
  await expect(page.locator("[data-live-wave]")).toHaveCount(0);

  // R6: switching offline mode on refuses Start before any shell command can
  // open a LiveKit or Resemble connection, and the panel says why.
  await page.evaluate(() => {
    const setSettings = (window as unknown as Record<string, unknown>).__SET_SETTINGS__ as (
      next: { offline?: boolean },
    ) => void;
    setSettings({ offline: true });
  });
  await page.getByRole("button", { name: "Start live conversation" }).click();
  await expect(page.locator('[data-live-state="error"]')).toContainText(
    "live conversation is disabled in offline mode",
  );
  expect((await callsOf(page, "live_conversation_start")).length).toBe(1);
});

test("a repeated stopped state does not resurrect the dismissed ended summary", async ({ page }) => {
  await openPanelAsShell(page);
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    return (listeners?.get("live:state") ?? []).length > 0;
  });
  await page.getByRole("button", { name: "Start live conversation" }).click();
  await emitLiveState(page, "live");
  await emitLiveState(page, "stopped");
  await expect(page.locator("[data-live-ended]")).toBeVisible();
  await page.getByRole("button", { name: "Last capture answer" }).click();
  await expect(page.locator("[data-live-ended]")).toHaveCount(0);
  await emitLiveState(page, "stopped");
  await expect(page.locator("[data-live-ended]")).toHaveCount(0);
});

test("the live transcript keeps only the most recent 200 turns", async ({ page }) => {
  await openPanelAsShell(page);
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    return (listeners?.get("live:state") ?? []).length > 0;
  });
  await page.getByRole("button", { name: "Start live conversation" }).click();
  await emitLiveState(page, "live");
  await page.evaluate(() => {
    const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
      event: string,
      payload: unknown,
    ) => void;
    for (let index = 1; index <= 205; index += 1) {
      emit("live:turn", { role: "user", text: `turn ${index}`, at: index });
    }
  });
  const turns = page.locator("[data-live-turn]");
  await expect(turns).toHaveCount(200);
  await expect(page.locator(".live-turn-text").first()).toHaveText("turn 6");
  await expect(page.locator(".live-turn-text").last()).toHaveText("turn 205");
});
