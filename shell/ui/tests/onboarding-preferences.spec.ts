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
 * R5 — the setup ritual must describe the capture shortcuts the shell will
 * actually register, not the compile-time defaults. A person who rebound the
 * region, window and full-screen chords in Settings should see those saved
 * chords on the Ready step and in the Accessibility permission reason.
 */
test("Onboarding shows the saved capture hotkeys", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      read_aloud: false,
      ptt_hotkey: "Alt+Shift+V",
      dismiss_hotkey: "Ctrl+Alt+D",
      capture_region_hotkey: "Ctrl+Alt+R",
      capture_window_hotkey: "Ctrl+Alt+W",
      capture_fullscreen_hotkey: "Ctrl+Alt+F",
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });

  await page.goto("/?view=onboarding&step=ready");

  const rowFor = (label: string) => page.getByText(label, { exact: true }).locator("..");
  await expect(rowFor("Capture a region").locator("kbd")).toHaveText("⌃ ⌥ R");
  await expect(rowFor("Capture a window").locator("kbd")).toHaveText("⌃ ⌥ W");
  await expect(rowFor("Capture the full screen").locator("kbd")).toHaveText("⌃ ⌥ F");
  await expect(rowFor("Dismiss any panel").locator("kbd")).toHaveText("⌃ ⌥ D");

  await page.goto("/?view=onboarding&step=permissions");
  await expect(page.getByText("So ⌃ ⌥ R works while you are inside another app.")).toBeVisible();
});
