import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement of `docs/prd/research-assistant.md` (measure job, at target).
 * The Settings → Models "Web search" row is the only place a person can store
 * the Brave Search key in the Keychain, but a refused Keychain write or clear
 * was swallowed: Save flickered back with no key stored and Clear left the
 * row saying "Ready", with no reason shown. The row now shows the shell's own
 * reason and keeps the honest state.
 */

async function openSettings(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const storage = window.localStorage;
    const flag = (name: string) => storage.getItem(name) === "1";
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__CALLS__ = calls;

    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") {
          return {
            offline: false,
            theme: "dawn",
            stt: { language: "auto" },
            tts: { voice: "", rate: 1 },
            llm: null,
            search_key_set: Boolean(storage.getItem("search-key")),
            quota_gb: 5,
            retention_days: null,
          };
        }
        if (cmd === "search_key_set") return Boolean(storage.getItem("search-key"));
        if (cmd === "search_save_key") {
          if (flag("search-key-fail-save")) {
            throw "keychain write failed: the user denied the prompt";
          }
          const key = String(args?.key ?? "").trim();
          if (!key) {
            storage.removeItem("search-key");
            return false;
          }
          storage.setItem("search-key", key);
          return true;
        }
        if (cmd === "search_clear_key") {
          if (flag("search-key-fail-clear")) {
            throw "keychain delete failed: the user denied the prompt";
          }
          storage.removeItem("search-key");
          return false;
        }
        if (cmd === "stt_catalog" || cmd === "tts_model_catalog" || cmd === "tts_kokoro_voices") {
          return [];
        }
        if (cmd === "tts_bundle_bytes") return 0;
        if (cmd === "tts_flash") return null;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        if (cmd === "memory_list" || cmd === "memory_archived_list") return [];
        return null;
      },
    };
  });
  await page.goto("/?view=settings");
}

test("the Web search key saves through search_save_key, restores and clears", async ({ page }) => {
  await openSettings(page);

  await expect(page.getByText("No key", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Configure…" }).last().click();

  const field = page.getByLabel(/^Search key/);
  await expect(field).toBeVisible();
  await expect(page.getByText(/recycles the brain at its next quiet point/)).toBeVisible();
  await field.fill("BSA-test-key-123");
  await page.getByRole("button", { name: "Save", exact: true }).last().click();

  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  await expect(field).toHaveValue("");
  const calls = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__CALLS__ as {
      cmd: string;
      args?: Record<string, unknown>;
    }[])
      .filter((call) => call.cmd === "search_save_key")
      .map((call) => call.args),
  );
  expect(calls[calls.length - 1]).toEqual({ key: "BSA-test-key-123" });

  await page.reload();
  await expect(page.getByText("Ready", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Configure…" }).last().click();
  await page.getByRole("button", { name: "Clear key" }).click();
  await expect(page.getByText("No key", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.localStorage.getItem("search-key"))).toBeNull();
});

test("Save stays disabled until a replacement key is typed, so a blank Save cannot delete the stored key", async ({ page }) => {
  await openSettings(page);
  await page.evaluate(() => window.localStorage.setItem("search-key", "BSA-stored"));
  await page.reload();

  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Configure…" }).last().click();
  const field = page.getByLabel(/^Search key/);
  const save = page.getByRole("button", { name: "Save", exact: true }).last();

  await expect(save).toBeDisabled();
  await field.fill("   ");
  await expect(save).toBeDisabled();
  await field.fill("BSA-replacement");
  await expect(save).toBeEnabled();
  await save.click();
  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.localStorage.getItem("search-key"))).toBe("BSA-replacement");
});

test("a refused search key write or clear shows the shell's reason and keeps the honest state", async ({ page }) => {
  await openSettings(page);

  await page.evaluate(() => window.localStorage.setItem("search-key-fail-save", "1"));
  await page.getByRole("button", { name: "Configure…" }).last().click();
  const field = page.getByLabel(/^Search key/);
  await field.fill("BSA-denied");
  await page.getByRole("button", { name: "Save", exact: true }).last().click();

  await expect(page.getByRole("alert")).toContainText("keychain write failed");
  await expect(page.getByText("No key", { exact: true })).toBeVisible();
  await expect(page.getByText("Ready", { exact: true })).toHaveCount(0);
  await expect(field).toHaveValue("BSA-denied");

  await page.evaluate(() => {
    window.localStorage.removeItem("search-key-fail-save");
    window.localStorage.setItem("search-key", "BSA-stored");
    window.localStorage.setItem("search-key-fail-clear", "1");
  });
  await page.reload();
  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Configure…" }).last().click();
  await page.getByRole("button", { name: "Clear key" }).click();

  await expect(page.getByRole("alert")).toContainText("keychain delete failed");
  await expect(page.getByText("Ready", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.localStorage.getItem("search-key"))).toBe("BSA-stored");
});
