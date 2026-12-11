import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

/**
 * R2 of `docs/prd/zoom-a-capture.md`: the viewer's zoom.
 *
 * The page is the production build, and the only thing stubbed is the wire the
 * shell provides: `timeline_list` hands back one stored row and
 * `capture_original` hands back the stored frame's bytes, so the viewer runs
 * its real fit/step/reset path against a known 64 × 64 image instead of a
 * mocked component.
 */

/** A 64 × 64 PNG — the "stored file" the shell would hand the viewer. */
const STORED_FRAME =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsOtjLcvaygi+hcEKLNXzWgQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQELgu1vIE8fBGekwAAAABJRU5ErkJggg==";

/** One region capture, taken at a fixed instant so the day group never moves. */
const ROWS = [
  {
    capture_id: "cap_zoom_01",
    ts_ms: 1_767_000_000_000,
    scope: "region",
    app: "Preview",
    window_title: "Oxidative phosphorylation",
    w_px: 1034,
    h_px: 672,
    scale: 2,
    bytes: 555_000,
  },
];

/** The modifier the PRD spells ⌘, which is Control off macOS. */
const ZOOM_MODIFIER = process.platform === "darwin" ? "Meta" : "Control";

async function openTheViewer(page: Page) {
  await page.addInitScript(
    ({ rows, frame }) => {
      const host = window as unknown as {
        __TAURI_INTERNALS__?: {
          invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
          transformCallback?: () => number;
        };
      };
      host.__TAURI_INTERNALS__ = {
        invoke: (cmd) => {
          if (cmd === "timeline_list") return Promise.resolve(rows);
          if (cmd === "capture_original") return Promise.resolve(frame);
          return Promise.resolve(null);
        },
        transformCallback: () => 1,
      };
    },
    { rows: ROWS, frame: STORED_FRAME },
  );

  await page.goto("/?view=timeline");
  const card = page.locator(`[data-capture-id="${ROWS[0].capture_id}"]`).first();
  await expect(card).toBeVisible();
  await card.click();

  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("img")).toBeVisible();
  return dialog;
}

test("zoom steps and resets", async ({ page }) => {
  const dialog = await openTheViewer(page);
  const image = dialog.getByRole("img");
  const stage = dialog.locator(".overflow-auto").first();

  /* Fit on open: a 64 px frame in a much larger window is shown at its own
     size — fit scales down, never up. */
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();
  const fitted = await image.boundingBox();
  expect(fitted).not.toBeNull();
  expect(Math.round(fitted?.width ?? 0)).toBe(64);

  /* ⌘+ doubles, ⌘− halves, and each stop is visible as a bigger frame. */
  await page.keyboard.press(`${ZOOM_MODIFIER}+=`);
  await expect(dialog.getByLabel("Zoom 2 of 8")).toBeVisible();
  const doubled = await image.boundingBox();
  expect(Math.round(doubled?.width ?? 0)).toBe(128);

  await page.keyboard.press(`${ZOOM_MODIFIER}+-`);
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();

  /* The low end clamps at fit rather than shrinking past it. */
  await page.keyboard.press(`${ZOOM_MODIFIER}+-`);
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();

  /* The high end clamps at 8×, however many steps arrive. */
  for (let step = 0; step < 5; step += 1) await page.keyboard.press(`${ZOOM_MODIFIER}+=`);
  await expect(dialog.getByLabel("Zoom 8 of 8")).toBeVisible();

  /* Scroll (and trackpad pinch, which arrives as a modified wheel) steps too. */
  const box = await stage.boundingBox();
  expect(box).not.toBeNull();
  if (box) await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, 120);
  await expect(dialog.getByLabel("Zoom 4 of 8")).toBeVisible();

  /* Double-click resets to fit — the frame is its original size again. */
  await image.dblclick();
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();
  const reset = await image.boundingBox();
  expect(Math.round(reset?.width ?? 0)).toBe(64);
});
