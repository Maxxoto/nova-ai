import { expect, test, type Page } from "@playwright/test";

/**
 * The panel's resting banner (R2 of `docs/prd/bring-the-brain-back.md`).
 *
 * A browser has no child process to kill, so the link state the shell announces
 * (`panel:resting { phase }`) is seeded through the panel's dev-QA query —
 * `?resting=restarting|stopped`, the same harness the design gallery uses. The
 * banner is asserted over a finished answer, because R2 requires it above the
 * answer and never in its place; the action's click is read at the shell's own
 * invoke boundary (`window.__TAURI_INTERNALS__.invoke`), which is where a
 * restart request would really go.
 */

/** The answer a `?state=complete` panel paints — `DEMO_ANSWER` in App.tsx. */
const ANSWER_FRAGMENT = "the test suite is failing on the sidecar handshake";

function restingBanner(page: Page, phase: "restarting" | "stopped") {
  return page.locator(`.panel-surface [data-resting-phase="${phase}"]`);
}

test("the coming-back phase keeps the answer and holds the action disabled", async ({ page }) => {
  await page.goto("/?view=panel&state=complete&resting=restarting");

  const banner = restingBanner(page, "restarting");
  await expect(banner).toBeVisible();
  await expect(banner).toContainText("Ruoxi is resting — the assistant core is coming back.");

  // The action is present in both phases; while a restart is still scheduled
  // there is nothing to ask for, so it cannot be pressed.
  const restart = banner.getByRole("button", { name: "Restart" });
  await expect(restart).toBeVisible();
  await expect(restart).toBeDisabled();

  // Never in place of the answer: the finished answer is still on screen, and
  // the banner sits above it.
  const answer = page.locator(".panel-surface").filter({ hasText: ANSWER_FRAGMENT });
  await expect(answer).toHaveCount(1);
  const bannerBox = await banner.boundingBox();
  const answerBox = await page
    .locator(".panel-surface .panel-body p")
    .filter({ hasText: ANSWER_FRAGMENT })
    .boundingBox();
  expect(bannerBox).not.toBeNull();
  expect(answerBox).not.toBeNull();
  expect(bannerBox!.y).toBeLessThan(answerBox!.y);
});

test("the stopped phase says so and its action asks the shell for a restart", async ({ page }) => {
  await page.goto("/?view=panel&state=complete&resting=stopped");

  const banner = restingBanner(page, "stopped");
  await expect(banner).toBeVisible();
  await expect(banner).toContainText("Ruoxi is resting — the assistant core is not running.");
  await expect(page.locator(".panel-surface")).toContainText(ANSWER_FRAGMENT);

  const restart = banner.getByRole("button", { name: "Restart" });
  await expect(restart).toBeEnabled();

  // Read the click where the app writes it: the shell's invoke boundary. The
  // stub is installed after load so the page is still the browser harness the
  // query seeded, and it records what the button sends.
  type Call = { cmd: string; args?: Record<string, unknown> };
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>;
    scope.__calls = [] as Call[];
    scope.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        (scope.__calls as Call[]).push({ cmd, args });
        return null;
      },
    };
  });
  await restart.click();

  const calls = await page.evaluate(() => (window as unknown as Record<string, unknown>).__calls as Call[]);
  expect(calls.map((call) => call.cmd)).toContain("brain_restart");
});

test("the spent-budget panel's own banner asks the shell for a restart", async ({ page }) => {
  await page.goto("/?view=panel&state=degraded");

  /* The design's `degraded` chip is the spent budget, and the banner it paints
     must be the one that can act: without a handler the control renders live
     and does nothing, which is a click a person would read as broken. */
  const banner = page.locator('.panel-surface [data-resting-phase="stopped"]');
  await expect(banner).toBeVisible();
  const restart = banner.getByRole("button", { name: "Restart" });
  await expect(restart).toBeEnabled();

  type Call = { cmd: string; args?: Record<string, unknown> };
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>;
    scope.__calls = [] as Call[];
    scope.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        (scope.__calls as Call[]).push({ cmd, args });
        return null;
      },
    };
  });
  await restart.click();

  const calls = await page.evaluate(() => (window as unknown as Record<string, unknown>).__calls as Call[]);
  expect(calls.map((call) => call.cmd)).toContain("brain_restart");
});
