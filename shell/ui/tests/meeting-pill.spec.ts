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
