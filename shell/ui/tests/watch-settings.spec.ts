import { expect, test } from "@playwright/test";

type Call = { cmd: string; args?: Record<string, unknown> };

/**
 * Refinement of `coach-the-game` (R4, R1): the person's watch settings — the
 * answer mode and the frame budget — are stored in `Settings::watch`, but the
 * Settings window drew no control for either, so changing them meant
 * hand-editing `settings.json`. These tests drive the real Settings window
 * through a mocked shell and hold it to the same round-trip the shell honours.
 */
test("Settings draws the saved watch answer mode and frame budget", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      theme: "dawn",
      quota_gb: 5,
      retention_days: null,
      watch: { interval_ms: 5000, answer: "voice" },
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const modes = page.getByRole("group", { name: "Watch answer mode" });
  await expect(modes).toBeVisible();
  await expect(modes.getByRole("button", { name: "Voice" })).toHaveAttribute("aria-pressed", "true");
  await expect(modes.getByRole("button", { name: "HUD" })).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByLabel("Watch frame budget")).toHaveValue("5000");
});

test("changing the watch settings persists through set_settings and restores on reload", async ({ page }) => {
  await page.addInitScript(() => {
    type State = Record<string, unknown>;
    const stored = window.localStorage.getItem("watch-settings-state");
    let state: State = stored
      ? (JSON.parse(stored) as State)
      : {
          offline: true,
          launch_at_login: false,
          theme: "dawn",
          quota_gb: 5,
          retention_days: null,
          watch: { interval_ms: 2000, answer: "hud" },
        };
    const calls: Call[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return JSON.parse(JSON.stringify(state)) as State;
        if (cmd === "set_settings") {
          state = { ...state, ...((args?.settings ?? {}) as State) };
          window.localStorage.setItem("watch-settings-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const modes = page.getByRole("group", { name: "Watch answer mode" });
  await modes.getByRole("button", { name: "Voice" }).click();
  await expect(modes.getByRole("button", { name: "Voice" })).toHaveAttribute("aria-pressed", "true");

  await page.getByLabel("Watch frame budget").selectOption("5000");
  await expect(page.getByLabel("Watch frame budget")).toHaveValue("5000");

  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as Call[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings as Record<string, unknown>),
  );
  expect(writes.length).toBeGreaterThanOrEqual(2);
  expect(writes[writes.length - 1].watch).toEqual({ interval_ms: 5000, answer: "voice" });

  await page.reload();
  await expect(
    page.getByRole("group", { name: "Watch answer mode" }).getByRole("button", { name: "Voice" }),
  ).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByLabel("Watch frame budget")).toHaveValue("5000");
});

test("a profile without watch shows the defaults and sends complete watch settings", async ({ page }) => {
  await page.addInitScript(() => {
    const state: Record<string, unknown> = {
      offline: true,
      launch_at_login: false,
      theme: "dawn",
      quota_gb: 5,
      retention_days: null,
    };
    const calls: Call[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const modes = page.getByRole("group", { name: "Watch answer mode" });
  await expect(modes.getByRole("button", { name: "HUD" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByLabel("Watch frame budget")).toHaveValue("2000");

  await modes.getByRole("button", { name: "Voice" }).click();
  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as Call[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings as Record<string, unknown>),
  );
  expect(writes.length).toBe(1);
  expect(writes[0].watch).toEqual({ interval_ms: 2000, answer: "voice" });
});

test("a stored frame budget outside the shell range is shown clamped", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      theme: "dawn",
      quota_gb: 5,
      retention_days: null,
      watch: { interval_ms: 100, answer: "hud" },
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  await expect(page.getByLabel("Watch frame budget")).toHaveValue("250");
});
