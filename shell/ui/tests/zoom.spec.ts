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

/** The heading the viewer takes: the row's window title, then its app. */
function viewerTitle(rows: typeof ROWS, captureId: string): string {
  const row = rows.find((candidate) => candidate.capture_id === captureId) ?? rows[0];
  return row.window_title?.trim() || row.app?.trim() || "Capture";
}

async function openTheViewer(page: Page, rows: typeof ROWS = ROWS, captureId = rows[0].capture_id) {
  await page.addInitScript(
    ({ wireRows, frame }) => {
      const host = window as unknown as {
        __TAURI_INTERNALS__?: {
          invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
          transformCallback?: () => number;
        };
        __INVOKED__?: string[];
        __INVOKED_CALLS__?: { cmd: string; args?: Record<string, unknown> }[];
      };
      /* Every command the UI sends, so a test can prove an affordance reached
         the shell without mocking the component that draws it. */
      const invoked: string[] = [];
      const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
      host.__INVOKED__ = invoked;
      host.__INVOKED_CALLS__ = calls;
      host.__TAURI_INTERNALS__ = {
        invoke: (cmd, args) => {
          invoked.push(cmd);
          calls.push({ cmd, args });
          if (cmd === "timeline_list") return Promise.resolve(wireRows);
          if (cmd === "capture_original") return Promise.resolve(frame);
          return Promise.resolve(null);
        },
        transformCallback: () => 1,
      };
    },
    { wireRows: rows, frame: STORED_FRAME },
  );

  await page.goto("/?view=timeline");
  const card = page.locator(`[data-capture-id="${captureId}"]`).first();
  await expect(card).toBeVisible();
  await card.click();

  /* Named, not just `getByRole("dialog")`: the delete confirmation is a second
     dialog on the same page, and the viewer is the one headed by the capture's
     window title. */
  const dialog = page.getByRole("dialog", { name: viewerTitle(rows, captureId) });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("img")).toBeVisible();
  return dialog;
}

/** Twelve captures on one local day, newest first — enough cards for the
 *  Timeline to scroll, which is what the Esc assertion needs. */
const DAY_ANCHOR_MS = 1_767_000_000_000;
const DAY_ROWS = Array.from({ length: 12 }, (_, index) => ({
  ...ROWS[0],
  capture_id: `cap_zoom_day_${index + 1}`,
  ts_ms: DAY_ANCHOR_MS - index * 600_000,
}));
/** The same clock time one day earlier: a different card, a different day. */
const OTHER_DAY_ROW = { ...ROWS[0], capture_id: "cap_zoom_other_day", ts_ms: DAY_ANCHOR_MS - 86_400_000 };

test("zoom steps and resets", async ({ page }) => {
  const dialog = await openTheViewer(page);
  const image = dialog.getByRole("img");
  const stage = dialog.locator("[data-zoom-stage]");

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

test("zoomed frame keeps its aspect and stays reachable", async ({ page }) => {
  /* A narrow window makes the 8× frame wider than the stage: the img must not
     inherit Tailwind's `max-width: 100%` and get squeezed while its height
     keeps growing, and the overflow must scroll instead of clipping an edge. */
  await page.setViewportSize({ width: 380, height: 400 });
  const dialog = await openTheViewer(page);
  const image = dialog.getByRole("img");
  const stage = dialog.locator("[data-zoom-stage]");

  for (let step = 0; step < 3; step += 1) await page.keyboard.press(`${ZOOM_MODIFIER}+=`);
  await expect(dialog.getByLabel("Zoom 8 of 8")).toBeVisible();

  /* The source is a 64 × 64 frame, so 8× is 512 × 512 — equal edges, not 322 × 512. */
  const imageBox = await image.boundingBox();
  expect(imageBox).not.toBeNull();
  expect(Math.round(imageBox?.width ?? 0)).toBe(512);
  expect(Math.round(imageBox?.height ?? 0)).toBe(512);

  /* The frame's left/top edge sits inside the stage at scroll 0 and the rest
     is reachable by scrolling, so panning never loses part of the capture. */
  const stageBox = await stage.boundingBox();
  expect(stageBox).not.toBeNull();
  expect(imageBox!.x).toBeGreaterThanOrEqual(stageBox!.x - 1);
  expect(imageBox!.y).toBeGreaterThanOrEqual(stageBox!.y - 1);
  const overflow = await stage.evaluate((node) => ({
    scrollWidth: node.scrollWidth,
    clientWidth: node.clientWidth,
    scrollHeight: node.scrollHeight,
    clientHeight: node.clientHeight,
  }));
  expect(overflow.scrollWidth).toBeGreaterThan(overflow.clientWidth);
  expect(overflow.scrollHeight).toBeGreaterThan(overflow.clientHeight);
});

test("drag pans a zoomed capture", async ({ page }) => {
  await page.setViewportSize({ width: 380, height: 420 });
  const dialog = await openTheViewer(page);
  const image = dialog.getByRole("img");
  const stage = dialog.locator("[data-zoom-stage]");

  /* At fit the frame is smaller than the stage: a drag moves neither scroll
     offset nor the zoom. */
  const fitted = await stage.boundingBox();
  expect(fitted).not.toBeNull();
  await page.mouse.move(fitted!.x + fitted!.width / 2, fitted!.y + fitted!.height / 2);
  await page.mouse.down({ button: "left" });
  await page.mouse.move(fitted!.x + fitted!.width / 4, fitted!.y + fitted!.height / 4, { steps: 4 });
  await page.mouse.up({ button: "left" });
  expect(await stage.evaluate((node) => ({ left: node.scrollLeft, top: node.scrollTop }))).toEqual({
    left: 0,
    top: 0,
  });
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();

  /* 8× on the 64 px frame overflows the narrow stage in both axes. */
  for (let step = 0; step < 3; step += 1) await page.keyboard.press(`${ZOOM_MODIFIER}+=`);
  await expect(dialog.getByLabel("Zoom 8 of 8")).toBeVisible();
  const max = await stage.evaluate((node) => ({
    left: node.scrollWidth - node.clientWidth,
    top: node.scrollHeight - node.clientHeight,
  }));
  expect(max.left).toBeGreaterThan(0);
  expect(max.top).toBeGreaterThan(0);

  /* A primary-button drag from the lower-right edge to the upper-left edge of
     the stage moves the frame up-left and reaches the far corner in one drag. */
  const box = await stage.boundingBox();
  expect(box).not.toBeNull();
  await page.mouse.move(box!.x + box!.width - 30, box!.y + box!.height - 30);
  await page.mouse.down({ button: "left" });
  await page.mouse.move(box!.x + 2, box!.y + 2, { steps: 8 });
  await page.mouse.up({ button: "left" });

  const panned = await stage.evaluate((node) => ({ left: node.scrollLeft, top: node.scrollTop }));
  expect(panned.left).toBe(max.left);
  expect(panned.top).toBe(max.top);

  /* The frame's lower-right corner is inside the stage after the drag. */
  const imageBox = await image.boundingBox();
  expect(imageBox).not.toBeNull();
  expect(imageBox!.x + imageBox!.width).toBeLessThanOrEqual(box!.x + box!.width + 1);
  expect(imageBox!.y + imageBox!.height).toBeLessThanOrEqual(box!.y + box!.height + 1);

  /* Dragging back the other way pans the frame in the natural direction. */
  await page.mouse.move(box!.x + 2, box!.y + 2);
  await page.mouse.down({ button: "left" });
  await page.mouse.move(box!.x + 100, box!.y + 100, { steps: 4 });
  await page.mouse.up({ button: "left" });
  const back = await stage.evaluate((node) => ({ left: node.scrollLeft, top: node.scrollTop }));
  expect(back.left).toBe(max.left - 98);
  expect(back.top).toBe(max.top - 98);

  /* Double-click still resets to fit after panning. */
  await image.dblclick();
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();
  await expect.poll(async () => stage.evaluate((node) => node.scrollLeft + node.scrollTop)).toBe(0);
});

test("wheel still zooms without panning", async ({ page }) => {
  /* A narrow stage keeps the 2× frame wider and taller than the viewport, so
     the wheel step from 4× to 2× still overflows while the next step to 1× fits. */
  await page.setViewportSize({ width: 140, height: 200 });
  const dialog = await openTheViewer(page);
  const image = dialog.getByRole("img");
  const stage = dialog.locator("[data-zoom-stage]");

  for (let step = 0; step < 2; step += 1) await page.keyboard.press(`${ZOOM_MODIFIER}+=`);
  await expect(dialog.getByLabel("Zoom 4 of 8")).toBeVisible();

  /* Pan to a non-zero offset inside both axes; the 2× frame still overflows far
     enough to hold the same offset. */
  const box = await stage.boundingBox();
  expect(box).not.toBeNull();
  await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await page.mouse.down({ button: "left" });
  await page.mouse.move(box!.x + box!.width / 2 - 20, box!.y + box!.height / 2 - 20, { steps: 4 });
  await page.mouse.up({ button: "left" });
  const panned = await stage.evaluate((node) => ({
    left: node.scrollLeft,
    top: node.scrollTop,
  }));
  expect(panned.left).toBeGreaterThan(0);
  expect(panned.top).toBeGreaterThan(0);

  /* A downward wheel notch over the stage still steps the zoom (4× → 2×) and
     leaves the offsets unchanged while the frame still overflows. */
  await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await page.mouse.wheel(0, 120);
  await expect(dialog.getByLabel("Zoom 2 of 8")).toBeVisible();
  const overflow = await stage.evaluate((node) => ({
    left: node.scrollLeft,
    top: node.scrollTop,
    scrollWidth: node.scrollWidth,
    clientWidth: node.clientWidth,
    scrollHeight: node.scrollHeight,
    clientHeight: node.clientHeight,
  }));
  expect(overflow.scrollWidth).toBeGreaterThan(overflow.clientWidth);
  expect(overflow.scrollHeight).toBeGreaterThan(overflow.clientHeight);
  expect({ left: overflow.left, top: overflow.top }).toEqual(panned);

  /* The next downward notch reaches fit: both offsets clamp to 0 and the
     fitted frame re-centers in the stage. */
  await page.mouse.wheel(0, 120);
  await expect(dialog.getByLabel("Zoom 1 of 8")).toBeVisible();
  await expect.poll(async () => stage.evaluate((node) => node.scrollLeft + node.scrollTop)).toBe(0);
  const imageBox = await image.boundingBox();
  const stageBox = await stage.boundingBox();
  expect(imageBox).not.toBeNull();
  expect(stageBox).not.toBeNull();
  expect(Math.abs(imageBox!.x + imageBox!.width / 2 - (stageBox!.x + stageBox!.width / 2))).toBeLessThanOrEqual(1);
  expect(Math.abs(imageBox!.y + imageBox!.height / 2 - (stageBox!.y + stageBox!.height / 2))).toBeLessThanOrEqual(1);
});

test("shows the row metadata and offers reveal", async ({ page }) => {
  const dialog = await openTheViewer(page);

  /* The window title is the heading; the rest of the row is the line under it. */
  await expect(dialog.getByRole("heading", { name: ROWS[0].window_title })).toBeVisible();
  const metadata = dialog.locator("[data-capture-metadata]");
  await expect(metadata).toBeVisible();
  await expect(metadata).toContainText(ROWS[0].app);
  await expect(metadata).toContainText("Region");
  await expect(metadata).toContainText("1034 × 672");
  /* 555 000 bytes on disk is what the row carried — the viewer prints it, not a guess. */
  await expect(metadata).toContainText("542.0 KB");
  /* Local time, so it moves with the test machine's clock and never with UTC. */
  await expect(metadata).toContainText(/:\d{2}/);

  /* Reveal in Finder is the stored file, asked for through the shell. */
  await dialog.getByRole("button", { name: "Reveal in Finder" }).click();
  await expect(dialog.getByRole("status")).toContainText("Finder");
  const invoked = await page.evaluate(
    () => (window as unknown as { __INVOKED__?: string[] }).__INVOKED__ ?? [],
  );
  expect(invoked).toContain("capture_reveal");
});

test("arrow keys move within the day", async ({ page }) => {
  const wireRows = [...DAY_ROWS, OTHER_DAY_ROW];
  const ids = DAY_ROWS.map((row) => row.capture_id);
  const dialog = await openTheViewer(page, wireRows, ids[0]);
  const image = dialog.getByRole("img");
  await expect(image).toHaveAttribute("alt", new RegExp(ids[0]));

  /* → walks one card down the Timeline at a time — the day as it is drawn. */
  for (let index = 1; index < ids.length; index += 1) {
    await page.keyboard.press("ArrowRight");
    await expect(image).toHaveAttribute("alt", new RegExp(ids[index]));
  }

  /* The oldest capture wraps forward to the newest, and the newest wraps back
     to the oldest: the ring is the day, and the card from yesterday is not in
     it — a full lap of twelve lands back where it started. */
  await page.keyboard.press("ArrowRight");
  await expect(image).toHaveAttribute("alt", new RegExp(ids[0]));
  await page.keyboard.press("ArrowLeft");
  await expect(image).toHaveAttribute("alt", new RegExp(ids[ids.length - 1]));
  await page.keyboard.press("ArrowLeft");
  await expect(image).toHaveAttribute("alt", new RegExp(ids[ids.length - 2]));
  await expect(image).not.toHaveAttribute("alt", new RegExp(OTHER_DAY_ROW.capture_id));

  /* Esc closes it and the Timeline underneath stays where it was. */
  await page.evaluate(() => window.scrollTo(0, 320));
  const scrolledTo = await page.evaluate(() => window.scrollY);
  expect(scrolledTo).toBeGreaterThan(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(() => window.scrollY)).toBe(scrolledTo);
});

test("delete from the viewer runs the same confirm", async ({ page }) => {
  const dialog = await openTheViewer(page);

  /* The viewer offers the destructive action, but it does not perform it:
     clicking it opens the guard. */
  await dialog.getByRole("button", { name: "Delete capture" }).click();
  const confirm = page.getByRole("dialog", { name: "Delete this capture?" });
  await expect(confirm).toBeVisible();

  /* The same type-DELETE confirmation as the Timeline: the button refuses a
     click until the word is typed exactly. */
  const confirmButton = confirm.getByRole("button", { name: "Delete capture" });
  await expect(confirmButton).toBeDisabled();
  await confirm.getByLabel("Confirmation").fill("delete");
  await expect(confirmButton).toBeDisabled();
  await confirm.getByLabel("Confirmation").fill("DELETE");
  await expect(confirmButton).toBeEnabled();
  await confirmButton.click();

  /* Exactly one capture is asked for — the one on screen, by id — and the
     viewer closes itself afterwards. */
  await expect(dialog).toBeHidden();
  await expect(confirm).toBeHidden();
  const calls = await page.evaluate(
    () =>
      (window as unknown as { __INVOKED_CALLS__?: { cmd: string; args?: { captureId?: string } }[] })
        .__INVOKED_CALLS__ ?? [],
  );
  const deletes = calls.filter((call) => call.cmd === "capture_delete");
  expect(deletes).toHaveLength(1);
  expect(deletes[0].args?.captureId).toBe(ROWS[0].capture_id);

  /* The card that was deleted is gone from the Timeline: the list matches the
     store instead of leaving a hole that opens a missing file. */
  await expect(page.locator(`[data-capture-id="${ROWS[0].capture_id}"]`)).toHaveCount(0);
});

test("the viewer keeps keyboard focus inside the dialog", async ({ page }) => {
  const dialog = await openTheViewer(page);
  const insideViewer = () =>
    page.evaluate(() => document.activeElement?.closest('[role="dialog"]') !== null);

  /* Opening the viewer moves keyboard focus off the Timeline card and into
     the dialog, so the next key lands on the viewer's own controls. */
  await expect.poll(insideViewer).toBe(true);

  /* Tab and Shift+Tab stay inside the viewer instead of walking the Timeline
     controls behind the modal. */
  for (let step = 0; step < 8; step += 1) {
    await page.keyboard.press("Tab");
    expect(await insideViewer()).toBe(true);
  }
  for (let step = 0; step < 8; step += 1) {
    await page.keyboard.press("Shift+Tab");
    expect(await insideViewer()).toBe(true);
  }

  /* While the delete confirmation is open it owns the keyboard too: Tab stays
     inside the confirmation instead of reaching the viewer or the Timeline
     behind it. */
  await dialog.getByRole("button", { name: "Delete capture" }).click();
  const confirm = page.getByRole("dialog", { name: "Delete this capture?" });
  await expect(confirm).toBeVisible();
  const insideConfirm = () =>
    page.evaluate(() => document.activeElement?.closest("[data-confirm-delete='true']") !== null);
  for (let step = 0; step < 6; step += 1) {
    await page.keyboard.press("Tab");
    expect(await insideConfirm()).toBe(true);
  }
  for (let step = 0; step < 6; step += 1) {
    await page.keyboard.press("Shift+Tab");
    expect(await insideConfirm()).toBe(true);
  }
  await page.keyboard.press("Escape");
  await expect(confirm).toBeHidden();
  await expect(dialog).toBeVisible();

  /* Esc closes it and hands focus back to the card that opened it. */
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(page.locator(`[data-capture-id="${ROWS[0].capture_id}"]`)).toBeFocused();
});
