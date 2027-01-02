import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement of `docs/prd/offer-whisper-large-v3-turbo.md` (measure job, at
 * target). Picking the 574 MB row and pressing Download used to drop every
 * `model:error` payload on the floor: the progress row vanished, the picker
 * snapped back, and the person was told nothing about why a long download
 * never arrived. The row now shows the shell's own message.
 */

type Call = { cmd: string; args?: Record<string, unknown> };

async function openModels(
  page: Page,
  options: { ttsInstalled?: boolean } = {},
): Promise<void> {
  await page.addInitScript((ttsInstalled: boolean) => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: Call[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__LISTENERS__ = listeners;
    scope.__EMIT__ = (event: string, payload: unknown) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, payload });
    };

    const models = [
      {
        id: "whisper-base-q5",
        kind: "stt",
        family: "whisper",
        name: "Whisper base",
        file: "ggml-base-q5.bin",
        size_bytes: 60_000_000,
        resident_mb: 54.2,
        cpu_p50_ms: 536,
        zh: "",
        note: "",
        languages: ["auto", "en", "id"],
        downloaded: true,
        selected: true,
      },
      {
        id: "whisper-large-v3-turbo-q5",
        kind: "stt",
        family: "whisper",
        name: "Whisper large-v3-turbo",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size_bytes: 574_041_195,
        resident_mb: 101.5,
        cpu_p50_ms: 7031,
        zh: "",
        note: "",
        languages: ["auto", "en", "id"],
        downloaded: false,
        selected: false,
      },
    ];

    const ttsModels = ttsInstalled
      ? [
          {
            id: "kokoro-onnx-fp32",
            kind: "tts_model",
            family: "kokoro",
            name: "Kokoro 82M",
            file: "kokoro-tiny.onnx",
            size_bytes: 325_532_387,
            zh: "",
            note: "neural TTS",
            languages: [],
            downloaded: true,
            selected: true,
          },
          {
            id: "kokoro-voices",
            kind: "tts_voices",
            family: "kokoro",
            name: "Kokoro voicepacks",
            file: "voices-v1.0.bin",
            size_bytes: 28_214_398,
            zh: "",
            note: "54 voices",
            languages: [],
            downloaded: true,
            selected: false,
          },
        ]
      : [];

    scope.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { event: string; payload: unknown }) => void) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return handler;
        }
        if (cmd === "get_settings") return { stt: { language: "auto" }, tts: { voice: "", rate: 1 } };
        if (cmd === "stt_catalog") return models;
        if (cmd === "tts_model_catalog") return ttsModels.map((row) => ({ ...row }));
        if (cmd === "tts_kokoro_voices") return [];
        if (cmd === "tts_bundle_bytes") return 0;
        if (cmd === "tts_flash") return null;
        if (cmd === "stt_download") {
          const refusal = (window as unknown as Record<string, unknown>)
            .__STT_DOWNLOAD_REFUSAL__;
          if (typeof refusal === "string") throw refusal;
          return null;
        }
        if (cmd === "stt_delete") {
          const refusal = (window as unknown as Record<string, unknown>)
            .__STT_DELETE_REFUSAL__;
          const refusalId = (window as unknown as Record<string, unknown>)
            .__STT_DELETE_REFUSAL_ID__;
          if (
            typeof refusal === "string" &&
            (typeof refusalId !== "string" || refusalId === String(args?.id ?? ""))
          ) {
            throw refusal;
          }
          const row = models.find((model) => model.id === String(args?.id ?? ""));
          if (row) {
            row.downloaded = false;
            row.selected = false;
          }
          const ttsRow = ttsModels.find((model) => model.id === String(args?.id ?? ""));
          if (ttsRow) {
            ttsRow.downloaded = false;
            ttsRow.selected = false;
          }
          return null;
        }
        if (cmd === "search_key_set") return false;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        if (cmd === "memory_list" || cmd === "memory_archived_list") return [];
        return null;
      },
    };
  }, Boolean(options.ttsInstalled));
  await page.goto("/?view=settings");
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    return Boolean(listeners?.has("model:error"));
  });
}

async function emit(page: Page, event: string, payload: unknown): Promise<void> {
  await page.evaluate(
    ([name, data]) => {
      const emitEvent = (window as unknown as Record<string, unknown>).__EMIT__ as (
        eventName: string,
        body: unknown,
      ) => void;
      emitEvent(name, data);
    },
    [event, payload],
  );
}

test("a failed speech model download says why instead of vanishing", async ({ page }) => {
  await openModels(page);

  const picker = page.getByLabel("Speech to text model");
  await expect(picker).toBeVisible();
  await picker.selectOption("whisper-large-v3-turbo-q5");
  await page.getByRole("button", { name: "Download" }).click();

  await expect
    .poll(() =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__CALLS__ as Call[]).some(
          (call) =>
            call.cmd === "stt_download" && call.args?.id === "whisper-large-v3-turbo-q5",
        ),
      ),
    )
    .toBe(true);

  await emit(page, "model:error", {
    id: "whisper-large-v3-turbo-q5",
    message: "network unreachable",
  });

  await expect(page.getByRole("alert")).toContainText("network unreachable");
});

test("cancelling a download is not reported as a failure", async ({ page }) => {
  await openModels(page);

  const picker = page.getByLabel("Speech to text model");
  await picker.selectOption("whisper-large-v3-turbo-q5");
  await page.getByRole("button", { name: "Download" }).click();

  await expect
    .poll(() =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__CALLS__ as Call[]).some(
          (call) =>
            call.cmd === "stt_download" && call.args?.id === "whisper-large-v3-turbo-q5",
        ),
      ),
    )
    .toBe(true);

  await emit(page, "model:progress", {
    id: "whisper-large-v3-turbo-q5",
    downloaded: 20_000_000,
    total: 574_041_195,
  });
  await expect(
    page.getByRole("progressbar", { name: "Downloading speech to text model" }),
  ).toBeVisible();

  await page.getByRole("button", { name: "Cancel" }).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__CALLS__ as Call[]).some(
          (call) =>
            call.cmd === "download_cancel" && call.args?.id === "whisper-large-v3-turbo-q5",
        ),
      ),
    )
    .toBe(true);

  // The shell ends the cancelled thread with a `model:error` carrying
  // "cancelled": that is the person's own click, not a failed download.
  await emit(page, "model:error", {
    id: "whisper-large-v3-turbo-q5",
    message: "cancelled",
  });

  await expect(page.getByRole("progressbar")).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("a measured RAM cost does not imply a slow CPU claim", async ({ page }) => {
  await openModels(page);

  const options = page.locator('select[aria-label="Speech to text model"] option');
  const labels = await options.allTextContents();
  const base = labels.find((label) => label.includes("Whisper base")) ?? "";
  const large = labels.find((label) => label.includes("Whisper large-v3-turbo")) ?? "";

  expect(base).toContain("MB RAM");
  expect(base).not.toContain("slow on CPU");
  expect(large).toContain("slow on CPU");
});

test("a failed download keeps the chosen row so Download retries in one click", async ({ page }) => {
  await openModels(page);

  const picker = page.getByLabel("Speech to text model");
  const downloads = () =>
    page.evaluate(
      () =>
        ((window as unknown as Record<string, unknown>).__CALLS__ as Call[]).filter(
          (call) =>
            call.cmd === "stt_download" &&
            call.args?.id === "whisper-large-v3-turbo-q5",
        ).length,
    );

  await picker.selectOption("whisper-large-v3-turbo-q5");
  await page.getByRole("button", { name: "Download" }).click();
  await expect.poll(downloads).toBe(1);

  await emit(page, "model:error", {
    id: "whisper-large-v3-turbo-q5",
    message: "network unreachable",
  });
  await expect(page.getByRole("alert")).toContainText("network unreachable");

  // The picked 574 MB row stays in the picker with its Download button, so
  // trying again does not start by finding the row in the list once more.
  await expect(picker).toHaveValue("whisper-large-v3-turbo-q5");
  await page.getByRole("button", { name: "Download" }).click();
  await expect.poll(downloads).toBe(2);
});

test("a download the shell refuses says why and stays retryable", async ({ page }) => {
  await openModels(page);
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__STT_DOWNLOAD_REFUSAL__ = "disk is full";
  });

  const picker = page.getByLabel("Speech to text model");
  await picker.selectOption("whisper-large-v3-turbo-q5");
  await page.getByRole("button", { name: "Download" }).click();

  await expect(page.getByRole("alert")).toContainText("disk is full");
  await expect(picker).toHaveValue("whisper-large-v3-turbo-q5");
  await expect(page.getByRole("button", { name: "Download" })).toBeVisible();
});

test("a downloaded speech model can be removed and downloaded again from Settings", async ({
  page,
}) => {
  await openModels(page);
  const calls = () =>
    page.evaluate(
      () => (window as unknown as Record<string, unknown>).__CALLS__ as Call[],
    );

  // A corrupt file is refused by the engine but Settings still reports it
  // On-Device; Remove gives the person the in-app delete the shell already
  // exposes instead of hunting for the models directory by hand.
  const remove = page.getByRole("button", { name: "Remove" });
  await expect(remove).toBeVisible();
  await remove.click();

  await expect
    .poll(async () =>
      (await calls()).some(
        (call) => call.cmd === "stt_delete" && call.args?.id === "whisper-base-q5",
      ),
    )
    .toBe(true);
  await expect(page.getByText(/Not Installed/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Download" })).toBeVisible();

  await page.getByRole("button", { name: "Download" }).click();
  await expect
    .poll(async () =>
      (await calls()).some(
        (call) => call.cmd === "stt_download" && call.args?.id === "whisper-base-q5",
      ),
    )
    .toBe(true);
});

test("a refused speech model removal says why and keeps the Remove action", async ({ page }) => {
  await openModels(page);
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__STT_DELETE_REFUSAL__ = "the file is in use";
  });

  await page.getByRole("button", { name: "Remove" }).click();

  await expect(page.getByRole("alert")).toContainText(
    "Couldn't remove the model — the file is in use",
  );
  await expect(page.getByRole("button", { name: "Remove" })).toBeVisible();
});

function ttsRow(page: Page) {
  return page
    .getByText("Text to speech", { exact: true })
    .locator("xpath=ancestor::div[contains(@class,'items-start')][1]");
}

test("a downloaded voice bundle can be removed and downloaded again from Settings", async ({
  page,
}) => {
  await openModels(page, { ttsInstalled: true });
  const calls = () =>
    page.evaluate(
      () => (window as unknown as Record<string, unknown>).__CALLS__ as Call[],
    );

  // A corrupt Kokoro model or voicepack is refused before the engine opens but
  // Settings still shows the bundle On-Device; Remove clears both files through
  // the shell's shared delete command so Download is one click away.
  const row = ttsRow(page);
  const remove = row.getByRole("button", { name: "Remove" });
  await expect(remove).toBeVisible();
  await remove.click();

  await expect
    .poll(async () => {
      const seen = await calls();
      return ["kokoro-onnx-fp32", "kokoro-voices"].every((id) =>
        seen.some((call) => call.cmd === "stt_delete" && call.args?.id === id),
      );
    })
    .toBe(true);
  await expect(row.getByText(/Not Installed/)).toBeVisible();
  await expect(row.getByRole("button", { name: "Download" })).toBeVisible();

  await row.getByRole("button", { name: "Download" }).click();
  await expect
    .poll(async () =>
      (await calls()).some((call) => call.cmd === "tts_download_kokoro"),
    )
    .toBe(true);
});

test("a refused voice bundle removal says why and keeps the Remove action", async ({ page }) => {
  await openModels(page, { ttsInstalled: true });
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__STT_DELETE_REFUSAL__ = "the file is in use";
  });

  const row = ttsRow(page);
  await row.getByRole("button", { name: "Remove" }).click();

  await expect(page.getByRole("alert")).toContainText(
    "Couldn't remove the model — the file is in use",
  );
  await expect(row.getByRole("button", { name: "Remove" })).toBeVisible();
});

test("a partially removed voice bundle keeps Remove available for the leftover file", async ({
  page,
}) => {
  await openModels(page, { ttsInstalled: true });
  await page.evaluate(() => {
    const scope = window as unknown as Record<string, unknown>;
    scope.__STT_DELETE_REFUSAL__ = "the file is in use";
    scope.__STT_DELETE_REFUSAL_ID__ = "kokoro-voices";
  });

  const row = ttsRow(page);
  await row.getByRole("button", { name: "Remove" }).click();

  await expect(page.getByRole("alert")).toContainText(
    "Couldn't remove the model — the file is in use",
  );
  await expect(row.getByText("Incomplete")).toBeVisible();
  await expect(row.getByRole("button", { name: "Remove" })).toBeVisible();

  await page.evaluate(() => {
    delete (window as unknown as Record<string, unknown>).__STT_DELETE_REFUSAL__;
    delete (window as unknown as Record<string, unknown>).__STT_DELETE_REFUSAL_ID__;
  });
  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row.getByText(/Not Installed/)).toBeVisible();
  await expect(row.getByRole("button", { name: "Download" })).toBeVisible();
});
