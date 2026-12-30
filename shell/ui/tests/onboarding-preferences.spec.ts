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
