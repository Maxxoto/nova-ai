import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement of `docs/prd/write-the-answer-in-place.md` R8: the timeline says
 * where an inserted answer went, using the `inserted` record the shell already
 * stores on the capture. A capture with no insertion shows no such line.
 */

const ANCHOR = Date.UTC(2026, 11, 24, 12, 0, 0);

async function openTimeline(page: Page): Promise<void> {
  await page.addInitScript((anchor: number) => {
    const rows = [
      {
        capture_id: "cap-inserted",
        ts_ms: anchor,
        scope: "window",
        app: "Google Chrome",
        window_title: "Weekly review",
        w_px: 1440,
        h_px: 900,
        scale: 2,
        bytes: 120_000,
        inserted: { target_app: "Google Chrome", method: "accessibility" },
      },
      {
        capture_id: "cap-untouched",
        ts_ms: anchor - 60_000,
        scope: "window",
        app: "Notes",
        window_title: "Meeting notes",
        w_px: 1200,
        h_px: 800,
        scale: 2,
        bytes: 90_000,
      },
    ];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "timeline_list") return rows;
        if (cmd === "capture_store_stats") {
          return { count: rows.length, bytes: 210_000, oldest_ms: anchor - 60_000 };
        }
        return null;
      },
    };
  }, ANCHOR);
  await page.goto("/?view=timeline");
}

test("a timeline card and viewer say where an inserted answer went", async ({ page }) => {
  await openTimeline(page);

  const insertedCard = page
    .locator("article")
    .filter({ has: page.locator('[data-capture-id="cap-inserted"]') });
  await expect(insertedCard).toBeVisible();
  await expect(insertedCard.locator("[data-inserted]")).toHaveText(
    "Written to Google Chrome · Accessibility",
  );

  const untouchedCard = page
    .locator("article")
    .filter({ has: page.locator('[data-capture-id="cap-untouched"]') });
  await expect(untouchedCard).toBeVisible();
  await expect(untouchedCard.locator("[data-inserted]")).toHaveCount(0);

  await insertedCard.locator('[data-capture-id="cap-inserted"]').click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(dialog.locator("[data-capture-metadata]")).toContainText(
    "Written to Google Chrome · Accessibility",
  );
});
