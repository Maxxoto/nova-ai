import { expect, test, type Page } from "@playwright/test";

/**
 * Local-store policy harness (PRD `set-the-store-policy`).
 *
 * The Settings window is a browser surface with no Rust behind it in this
 * harness, so the shell's answers are stubbed where it asks for them:
 * `window.__TAURI_INTERNALS__.invoke`. `get_settings` answers the profile the
 * shell would load and `capture_store_stats` the summary the Rust store would
 * compute, so the row under test is the shipping `SettingsWindow` showing the
 * numbers the shell would hand it. The page is the production build
 * `vite preview` serves.
 */

type Profile = { quota_gb?: number } & Record<string, unknown>;
type Stats = { count: number; bytes: number; oldest_ms: number | null };

const GIB = 1024 ** 3;

/** Serve `settings` and `stats` through the shell's invoke boundary. */
async function openSettings(page: Page, settings: Profile, stats: Stats): Promise<void> {
  await page.addInitScript(
    ({ settings, stats }: { settings: Profile; stats: Stats }) => {
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string) => {
          if (cmd === "get_settings") return settings;
          if (cmd === "capture_store_stats") return stats;
          if (cmd === "list_displays") {
            return [{ id: "1", name: "Built-in", width: 1512, height: 982, scale: 2, primary: true }];
          }
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          return null;
        },
      };
    },
    { settings, stats },
  );
  await page.goto("/?view=settings");
}

/** The `Local store` row's help line — the sentence R1 extends. */
function localStoreHelp(page: Page) {
  return page.locator("#privacy p").filter({ hasText: "encrypted at rest" }).first();
}

test("shows the cap the store trims to beside the bytes it holds", async ({ page }) => {
  await openSettings(page, { quota_gb: 5 }, { count: 2, bytes: 2 * GIB, oldest_ms: null });

  // R1: the bytes and the ceiling in one sentence, every other clause intact.
  await expect(localStoreHelp(page)).toContainText(
    "2.0 GB of 5.0 GB across 2 captures · encrypted at rest.",
  );
  const privacy = page.locator("#privacy");
  await expect(privacy.getByRole("button", { name: /Review captures/ })).toBeVisible();
  await expect(privacy.getByRole("button", { name: /Delete all/ })).toBeVisible();
});

test("draws the saved cap, not the default one", async ({ page }) => {
  await openSettings(page, { quota_gb: 2.5 }, { count: 3, bytes: 1.5 * GIB, oldest_ms: null });
  await expect(localStoreHelp(page)).toContainText(
    "1.5 GB of 2.5 GB across 3 captures · encrypted at rest.",
  );
});

test("draws the default cap for a profile that carries none", async ({ page }) => {
  await openSettings(page, {}, { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null });
  await expect(localStoreHelp(page)).toContainText(
    "512.0 MB of 5.0 GB across 1 capture · encrypted at rest.",
  );
});
