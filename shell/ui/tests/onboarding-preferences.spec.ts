import { expect, test } from "@playwright/test";

/**
 * The onboarding preferences step saves its switches through `set_settings`
 * just like Settings. A rejected launch-at-login apply must put the switch back
 * and show the shell's reason instead of silently leaving the toggle on.
 */
test("a rejected Launch at login toggle in onboarding rolls back and shows the reason", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      read_aloud: false,
      theme: "dawn",
      ptt_hotkey: "Alt+Shift+V",
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (next.launch_at_login === true) {
            throw new Error("com.ruoxi.shell: cannot write LaunchAgents");
          }
          return null;
        }
        if (cmd === "permissions_status") {
          return { screen_recording: false, microphone: "unknown", accessibility: false };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=onboarding&step=preferences");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();

  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await expect(page.getByRole("alert")).toContainText("com.ruoxi.shell");
});

/**
 * Two rejected Launch at login writes in a row: the final rollback must put
 * the switch back on the value the shell actually persisted (off), not on the
 * first click's optimistic "on" that never reached disk.
 */
test("two rejected Launch at login toggles in onboarding restore the persisted value", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      read_aloud: false,
      theme: "dawn",
      ptt_hotkey: "Alt+Shift+V",
    };
    const pending: { reject: (message: string) => void }[] = [];
    (window as unknown as Record<string, unknown>).__pendingPreferences = pending;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          return new Promise((_resolve, reject) => {
            pending.push({ reject: (message: string) => reject(new Error(message)) });
          });
        }
        if (cmd === "permissions_status") {
          return { screen_recording: false, microphone: "unknown", accessibility: false };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=onboarding&step=preferences");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await toggle.click();
  await expect
    .poll(() =>
      page.evaluate(
        () => ((window as unknown as Record<string, unknown>).__pendingPreferences as unknown[]).length,
      ),
    )
    .toBe(2);

  await page.evaluate(() => {
    const pending = (window as unknown as Record<string, unknown>).__pendingPreferences as {
      reject: (message: string) => void;
    }[];
    pending[0].reject("com.ruoxi.shell: cannot install");
    pending[1].reject("com.ruoxi.shell: cannot install");
  });

  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await expect(page.getByRole("alert")).toContainText("com.ruoxi.shell");
});

/**
 * A superseded write that succeeded still changed disk, so a later rejection
 * must restore that persisted value rather than the state from before it.
 */
test("a successful Launch at login toggle survives a later rejected toggle in onboarding", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      read_aloud: false,
      theme: "dawn",
      ptt_hotkey: "Alt+Shift+V",
    };
    let writes = 0;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          writes += 1;
          if (writes === 1) return null;
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (next.launch_at_login === false) {
            return new Promise((_resolve, reject) => {
              (window as unknown as Record<string, unknown>).__rejectSecondPreference = () =>
                reject(new Error("com.ruoxi.shell: cannot remove login agent"));
            });
          }
          return null;
        }
        if (cmd === "permissions_status") {
          return { screen_recording: false, microphone: "unknown", accessibility: false };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=onboarding&step=preferences");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await toggle.click();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as Record<string, unknown>).__rejectSecondPreference === "function",
  );

  await page.evaluate(() => {
    const reject = (window as unknown as Record<string, unknown>).__rejectSecondPreference as () => void;
    reject();
  });

  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("alert")).toContainText("com.ruoxi.shell");
});
