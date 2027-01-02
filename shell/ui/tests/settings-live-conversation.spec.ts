import { expect, test, type Page } from "@playwright/test";

/**
 * Settings → Voice → Live conversation: provider picker (Resemble), English
 * female voice picker from the Resemble catalog, and one Resemble API key
 * stored through the Keychain commands. The LiveKit connection is not exposed.
 */
async function openSettings(page: Page, fallbackOnly = false): Promise<void> {
  await page.addInitScript((fallbackOnly) => {
    const storage = window.localStorage;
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
            search_key_set: false,
            quota_gb: 5,
            retention_days: null,
            live_conversation: {
              provider: "resemble",
              voice: storage.getItem("live-voice") ?? "79e2f1dc",
              key_set: Boolean(storage.getItem("resemble-key")),
            },
          };
        }
        if (cmd === "live_voice_catalog") {
          if (fallbackOnly) return null;
          return [
            { uuid: "79e2f1dc", name: "Brandy Sky", language: "en-US", voice_type: "professional" },
            { uuid: "91b49260", name: "Abigail", language: "en-US", voice_type: "rapid" },
            { uuid: "00b1fd4e", name: "Beatrice Pendergast", language: "en-GB", voice_type: "professional" },
          ];
        }
        if (cmd === "live_resemble_key_set") {
          return Boolean(storage.getItem("resemble-key"));
        }
        if (cmd === "live_resemble_save_key") {
          const key = String(args?.key ?? "").trim();
          if (key) storage.setItem("resemble-key", key);
          else storage.removeItem("resemble-key");
          return Boolean(key);
        }
        if (cmd === "live_resemble_clear_key") {
          storage.removeItem("resemble-key");
          return false;
        }
        if (cmd === "set_settings") {
          const settings = (args?.settings ?? {}) as { live_conversation?: { voice?: string } };
          if (settings.live_conversation?.voice) {
            storage.setItem("live-voice", settings.live_conversation.voice);
          }
          return null;
        }
        if (
          cmd === "stt_catalog" ||
          cmd === "tts_model_catalog" ||
          cmd === "tts_kokoro_voices" ||
          cmd === "live_key" ||
          cmd === "search_key_set"
        ) {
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
  }, fallbackOnly);
  await page.goto("/?view=settings");
}

async function callsOf(page: Page, cmd: string) {
  return page.evaluate(
    (name) =>
      (((window as unknown as Record<string, unknown>).__CALLS__ as {
        cmd: string;
        args?: Record<string, unknown>;
      }[]) ?? []).filter((call) => call.cmd === name),
    cmd,
  );
}

test("live conversation offers provider, English female voices and a Keychain key", async ({ page }) => {
  await openSettings(page);

  const provider = page.getByLabel("Live conversation provider");
  await expect(provider).toHaveValue("resemble");
  await expect(provider.locator("option")).toHaveText(["Resemble"]);

  const voice = page.getByLabel("Voice", { exact: true });
  await expect(voice).toHaveValue("79e2f1dc");
  await expect(voice.locator("option")).toHaveText([
    "Brandy Sky · English (US)",
    "Abigail · English (US)",
    "Beatrice Pendergast · English (UK)",
  ]);
  await voice.selectOption("91b49260");
  await expect
    .poll(async () => (await callsOf(page, "set_settings")).length)
    .toBeGreaterThan(0);
  const saved = await callsOf(page, "set_settings");
  expect(
    (saved[saved.length - 1].args?.settings as { live_conversation?: { voice?: string } })
      .live_conversation?.voice,
  ).toBe("91b49260");

  // The one key field saves through the Keychain command and reads back as
  // saved after a reload; Change -> Clear removes it.
  const keyField = page.getByLabel("Resemble API key");
  await keyField.fill("resemble-test-key");
  await page.getByRole("button", { name: "Save", exact: true }).last().click();
  await expect(page.getByText("Saved securely")).toBeVisible();
  const saveCalls = await callsOf(page, "live_resemble_save_key");
  expect(saveCalls[saveCalls.length - 1].args).toEqual({ key: "resemble-test-key" });

  await page.reload();
  await expect(page.getByText("Saved securely")).toBeVisible();
  await expect(page.getByRole("button", { name: "Change" }).last()).toBeVisible();
  await page.getByRole("button", { name: "Change" }).last().click();
  const replacement = page.getByLabel("Resemble API key");
  await expect(replacement).toHaveValue("");
  await expect(page.getByRole("button", { name: "Save", exact: true }).last()).toBeDisabled();
  await page.getByRole("button", { name: "Clear", exact: true }).last().click();
  await expect(page.getByText("Saved securely")).toHaveCount(0);
  await expect(page.getByLabel("Resemble API key")).toBeVisible();
  await expect.poll(async () => (await callsOf(page, "live_resemble_clear_key")).length).toBe(1);
});

test("the live settings expose no LiveKit service address, key, secret or session name", async ({ page }) => {
  await openSettings(page);
  await expect(page.getByText("Live conversation", { exact: true })).toBeVisible();
  for (const label of ["Service address", "Service key", "Service secret", "Session name", "Audio devices"]) {
    await expect(page.getByText(label, { exact: true })).toHaveCount(0);
  }
});


test("the voice picker lists the English female fallback catalog before the shell answers", async ({ page }) => {
  await openSettings(page, true);
  const voice = page.getByLabel("Voice", { exact: true });
  await expect(voice).toHaveValue("79e2f1dc");
  const labels = await voice.locator("option").allTextContents();
  expect(labels.length).toBe(52);
  expect(labels[0]).toBe("Brandy Sky · English (US)");
  for (const label of labels) {
    expect(label).toMatch(/ · English \(US\)| · English \(UK\)$/);
  }
  await expect(voice.locator("option", { hasText: "Abigail" })).toHaveCount(1);
  await expect(voice.locator("option", { hasText: "Beatrice Pendergast · English (UK)" })).toHaveCount(1);
});
