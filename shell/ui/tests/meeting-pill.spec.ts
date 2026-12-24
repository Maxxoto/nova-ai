import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { expect, test } from "@playwright/test";

const STARTED_MS = 1_767_000_000_000;
const NOW_MS = STARTED_MS + 65_000;

/**
 * R1 of `docs/prd/read-the-meeting-pill.md`: the running pill prints the stop
 * shortcut the shell registered as the Mac glyphs a person reads, not the
 * Tauri accelerator spelling, in its `<kbd>`, the Stop control's `title` and
 * its `aria-label`, and falls back to ⌥⇧D when the shell reports none.
 */
test("the pill renders the registered shortcut as Mac glyphs", async ({ page }) => {
  const open = async (shortcut: string) => {
    const query = new URLSearchParams({
      view: "meeting-indicator",
      title: "Meet with Andi",
      shortcut,
      meeting_started: String(STARTED_MS),
      meeting_at: String(NOW_MS),
    });
    await page.goto(`/?${query.toString()}`);
  };

  await open("Alt+Shift+D");
  let stop = page.getByRole("button", { name: "Stop recording · ⌥⇧D" });
  await expect(stop).toBeVisible();
  await expect(stop).toHaveAttribute("title", "Stop recording · ⌥⇧D");
  await expect(stop.locator("kbd")).toHaveText("⌥⇧D");

  await open("Alt+Shift+M");
  stop = page.getByRole("button", { name: "Stop recording · ⌥⇧M" });
  await expect(stop).toBeVisible();
  await expect(stop).toHaveAttribute("title", "Stop recording · ⌥⇧M");
  await expect(stop.locator("kbd")).toHaveText("⌥⇧M");

  await open("");
  stop = page.getByRole("button", { name: "Stop recording · ⌥⇧D" });
  await expect(stop).toBeVisible();
  await expect(stop).toHaveAttribute("title", "Stop recording · ⌥⇧D");
  await expect(stop.locator("kbd")).toHaveText("⌥⇧D");
});

function shellIndicatorSize(): { width: number; height: number } {
  const rustSource = readFileSync(
    fileURLToPath(new URL("../../src-tauri/src/meeting_notice.rs", import.meta.url)),
    "utf8",
  );
  const width = rustSource.match(/pub const INDICATOR_W: f64 = ([\d.]+);/);
  const height = rustSource.match(/pub const INDICATOR_H: f64 = ([\d.]+);/);
  expect(width, "INDICATOR_W in meeting_notice.rs").not.toBeNull();
  expect(height, "INDICATOR_H in meeting_notice.rs").not.toBeNull();
  return { width: Number(width![1]), height: Number(height![1]) };
}

/**
 * R2 of `docs/prd/read-the-meeting-pill.md`: at the width the shell actually
 * sizes the indicator window, a real 29-character Google Meet title fits
 * without clipping, beside the elapsed clock and the full Stop control.
 */
test("the pill shows a real meeting title at the shell window width", async ({ page }) => {
  const { width, height } = shellIndicatorSize();
  await page.setViewportSize({ width, height });
  const query = new URLSearchParams({
    view: "meeting-indicator",
    title: "Meet - r3b-new - Google Chrome",
    shortcut: "Alt+Shift+D",
    meeting_started: String(STARTED_MS),
    meeting_at: String(NOW_MS),
  });
  await page.goto(`/?${query.toString()}`);

  const status = page.getByRole("status");
  await expect(status).toBeVisible();
  await expect(status).toHaveAttribute("aria-label", "Recording Meet - r3b-new - Google Chrome");

  const title = status.locator('span[title="Meet - r3b-new - Google Chrome"]');
  await expect(title).toHaveText("Meet - r3b-new - Google Chrome");
  const titleFit = await title.evaluate((el) => ({
    scrollWidth: el.scrollWidth,
    clientWidth: el.clientWidth,
  }));
  expect(titleFit.scrollWidth).toBeLessThanOrEqual(titleFit.clientWidth);

  const clock = status.getByText("1:05", { exact: true });
  await expect(clock).toBeVisible();
  const clockBox = await clock.boundingBox();
  expect(clockBox).not.toBeNull();
  expect(clockBox!.x).toBeGreaterThanOrEqual(0);
  expect(clockBox!.x + clockBox!.width).toBeLessThanOrEqual(width);

  const stop = page.getByRole("button", { name: "Stop recording · ⌥⇧D" });
  await expect(stop).toBeVisible();
  const stopBox = await stop.boundingBox();
  expect(stopBox).not.toBeNull();
  expect(stopBox!.x).toBeGreaterThanOrEqual(0);
  expect(stopBox!.x + stopBox!.width).toBeLessThanOrEqual(width);
});
