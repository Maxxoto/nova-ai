import { expect, test } from "@playwright/test";

/**
 * Refinement gate for the Settings window (LOOP.md *Refinement first*): every
 * section shown there must be a control that exists and works. A "Coming Soon"
 * placeholder is not a finished feature, so the capture tab must not advertise
 * an auto-capture list that is neither stored nor enforced by the shell.
 */

test("settings shows no Coming Soon placeholder for an unbuilt capture list", async ({ page }) => {
  await page.addInitScript(() => {
    const settings = {
      offline: true,
      pause_captures: false,
      default_scope: "window",
      panel_placement: "near",
      panel_open_as: "mini",
      fullscreen_display_id: null,
      ptt_hotkey: "F8",
      dismiss_hotkey: "Alt+Shift+D",
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return settings;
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

  await expect(page.getByRole("heading", { name: "Settings." })).toBeVisible();
  await expect(page.getByText("Coming Soon")).toHaveCount(0);
  await expect(page.locator("#autocapture")).toHaveCount(0);
});
