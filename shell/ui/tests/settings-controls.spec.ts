import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement gate for the Settings window (LOOP.md *Refinement first*): every
 * section shown there must be a control that exists and works. A "Coming Soon"
 * placeholder is not a finished feature, so the capture tab must not advertise
 * an auto-capture list that is neither stored nor enforced by the shell.
 */

test("settings shows no Coming Soon placeholder for an unbuilt capture list", async ({ page }) => {
  await page.addInitScript(() => {
    const settings = {
      offline: true,
      pause_captures: false,
      default_scope: "window",
      panel_placement: "near",
      panel_open_as: "mini",
      fullscreen_display_id: null,
      ptt_hotkey: "F8",
      dismiss_hotkey: "Alt+Shift+D",
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return settings;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  await expect(page.getByRole("heading", { name: "Settings." })).toBeVisible();
  await expect(page.getByText("Coming Soon")).toHaveCount(0);
  await expect(page.locator("#autocapture")).toHaveCount(0);
});

/**
 * The launch-at-login switch has to exist in Settings, not only in onboarding:
 * the onboarding caption promises "All four are also in Settings", and the
 * window already parses `launch_at_login` (R5, `docs/prd/launch-at-login.md`).
 * The shell applies the saved value through `set_settings`, so the UI only has
 * to draw the saved state and send the whole profile back unchanged elsewhere.
 */
test("the saved Launch at login switch is drawn in Settings and persists through set_settings", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("settings-controls-state");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          launch_at_login: true,
          theme: "night",
          panel_open_as: "panel",
          answer_length: "short",
          stt: { language: "auto" },
          tts: { voice: "", rate: 1 },
          llm: null,
          quota_gb: 5,
          retention_days: null,
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__state = state;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          Object.assign(state, next);
          window.localStorage.setItem("settings-controls-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");

  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as { cmd: string; args?: { settings?: Record<string, unknown> } }[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings ?? {}),
  );
  expect(writes.length).toBeGreaterThan(0);
  expect(writes[writes.length - 1].launch_at_login).toBe(false);
  expect(writes[writes.length - 1].theme).toBe("night");
  expect(writes[writes.length - 1].panel_open_as).toBe("panel");
  expect(writes[writes.length - 1].stt).toEqual({ language: "auto" });

  await page.reload();
  await expect(page.getByRole("switch", { name: "Launch at login" })).toHaveAttribute("aria-checked", "false");

  await page.getByRole("switch", { name: "Launch at login" }).click();
  await expect(page.getByRole("switch", { name: "Launch at login" })).toHaveAttribute("aria-checked", "true");
  await page.reload();
  await expect(page.getByRole("switch", { name: "Launch at login" })).toHaveAttribute("aria-checked", "true");
});

/**
 * The shell's `set_settings` runs `login_item::sync` and returns the error when
 * the login agent cannot be installed or removed, so a refused write must not
 * leave the switch claiming a state that was never applied.
 */
test("a rejected Launch at login write puts the switch back and shows the reason", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: true,
      theme: "dawn",
      answer_length: "short",
      stt: { language: "auto" },
      tts: { voice: "", rate: 1 },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (next.launch_at_login === false) {
            throw new Error("com.ruoxi.shell login agent could not be removed from LaunchAgents");
          }
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await toggle.click();

  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("alert")).toContainText("com.ruoxi.shell");
});

test("a stale rejected Launch at login write does not undo a newer toggle", async ({ page }) => {
  await page.addInitScript(() => {
    let writes = 0;
    const state = {
      offline: true,
      launch_at_login: false,
      theme: "dawn",
      answer_length: "short",
      stt: { language: "auto" },
      tts: { voice: "", rate: 1 },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          writes += 1;
          if (writes === 1) {
            return new Promise((_resolve, reject) => {
              (window as unknown as Record<string, unknown>).__rejectStaleLaunch = () =>
                reject(new Error("com.ruoxi.shell: stale login-item failure"));
            });
          }
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await page.waitForFunction(
    () => typeof (window as unknown as Record<string, unknown>).__rejectStaleLaunch === "function",
  );
  await toggle.click();
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await page.evaluate(() => {
    const reject = (window as unknown as Record<string, unknown>).__rejectStaleLaunch as () => void;
    reject();
  });
  await page.waitForTimeout(150);
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

/**
 * `transcribe-my-language` lets a person pin the language a transcript is
 * taken in, but the Settings row only rendered the stored value as a Tag: the
 * control to change it was missing, so pinning `id` meant editing
 * `settings.json` by hand. The row now picks `auto` | `en` | `id` through the
 * shell's `stt_save_language`, restores it on reopen, and still shows the
 * Parakeet refusal for a pair that cannot work.
 */
test("the Speech to text language picker pins the language and restores it", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("stt-language-state");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          theme: "dawn",
          stt: { language: "auto" },
          tts: { voice: "", rate: 1 },
          llm: null,
          quota_gb: 5,
          retention_days: null,
        };
    const catalog = [
      {
        id: "whisper-base-q5",
        kind: "stt",
        family: "whisper",
        name: "Whisper Base",
        file: "whisper-base-q5.bin",
        size_bytes: 100,
        zh: "none",
        note: "",
        languages: ["auto", "en", "id"],
        downloaded: true,
        selected: true,
      },
      {
        id: "parakeet-tdt-0.6b",
        kind: "stt",
        family: "parakeet",
        name: "Parakeet 0.6B",
        file: "parakeet-tdt-0.6b.bin",
        size_bytes: 200,
        zh: "none",
        note: "",
        languages: ["auto", "en"],
        downloaded: true,
        selected: false,
      },
    ];
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__sttCalls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "stt_catalog") return catalog.map((row) => ({ ...row }));
        if (cmd === "stt_save_language") {
          const next = (state.stt ?? {}) as Record<string, unknown>;
          next.language = String(args?.language ?? "auto");
          state.stt = next;
          window.localStorage.setItem("stt-language-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "stt_select") {
          const picked = String(args?.id ?? "");
          for (const row of catalog) row.selected = row.id === picked;
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const picker = page.getByLabel("Speech to text language");
  await expect(picker).toHaveValue("auto");
  await picker.selectOption("id");

  const saves = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__sttCalls as {
      cmd: string;
      args?: Record<string, unknown>;
    }[])
      .filter((call) => call.cmd === "stt_save_language")
      .map((call) => call.args),
  );
  expect(saves[saves.length - 1]).toEqual({ language: "id" });
  await expect(picker).toHaveValue("id");

  await page.getByLabel("Speech to text model").selectOption("parakeet-tdt-0.6b");
  await expect(page.getByRole("heading", { name: "Models", exact: true })).toBeVisible();
  await expect(page.getByText(/Parakeet 0\.6B cannot transcribe Indonesian/)).toBeVisible();
  await expect(page.getByText(/Pick a Whisper model in Settings → Models/)).toBeVisible();
  await expect(page.getByText(/Settings → Voice input/)).toHaveCount(0);

  await page.reload();
  await expect(page.getByLabel("Speech to text language")).toHaveValue("id");
});

/**
 * A rejected `stt_save_language` must not leave the picker showing a language
 * the shell never stored, and the reason has to land in an alert like the
 * Launch at login failure does.
 */
test("a rejected language write puts the picker back and shows the reason", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      theme: "dawn",
      stt: { language: "id" },
      tts: { voice: "", rate: 1 },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    const catalog = [
      {
        id: "whisper-base-q5",
        kind: "stt",
        family: "whisper",
        name: "Whisper Base",
        file: "whisper-base-q5.bin",
        size_bytes: 100,
        zh: "none",
        note: "",
        languages: ["auto", "en", "id"],
        downloaded: true,
        selected: true,
      },
    ];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state, stt: { ...state.stt } };
        if (cmd === "stt_catalog") return catalog.map((row) => ({ ...row }));
        if (cmd === "stt_save_language") {
          // A `Result<(), String>` command rejects with a plain string, not an
          // Error; match the real transport (review, PR #231 finding 4).
          return Promise.reject("settings.json is read-only");
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const picker = page.getByLabel("Speech to text language");
  await expect(picker).toHaveValue("id");
  await picker.selectOption("en");

  await expect(picker).toHaveValue("id");
  await expect(page.getByRole("alert")).toContainText("settings.json is read-only");
});

/**
 * `kokoro-one-voice` measure audit: a fresh profile stores `tts.voice = ""` and
 * the shell speaks the language default (`af_heart`). Settings used to show a
 * disabled "Choose a voice" placeholder and hide the Test button until a voice
 * was picked, so the voice actually speaking was invisible and untestable.
 */
test("a fresh voice profile shows the default voice and can be tested", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      theme: "dawn",
      stt: { language: "auto" },
      tts: { voice: "", rate: 1, language: "en", backend: "metal", flash_attn: "on" },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    const voices = [
      { id: "af_heart", label: "Heart", group: "Female English", description: "Warm and natural — the default narration voice." },
      { id: "af_bella", label: "Bella", group: "Female English", description: "Energetic and expressive delivery." },
      { id: "am_adam", label: "Adam", group: "Male English", description: "Steady, general-purpose narration." },
    ];
    const models = [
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
        name: "Kokoro voices v1.0",
        file: "voices-v1.0.bin",
        size_bytes: 28_200_000,
        zh: "",
        note: "54 voices",
        languages: [],
        downloaded: true,
        selected: true,
      },
    ];
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__ttsCalls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state, tts: { ...state.tts } };
        if (cmd === "tts_model_catalog") return models.map((row) => ({ ...row }));
        if (cmd === "tts_kokoro_voices") return voices.map((row) => ({ ...row }));
        if (cmd === "tts_flash") return { nodes: 0, not_used: null };
        if (cmd === "tts_synthesize") return null;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const picker = page.getByLabel("Text to speech voice");
  await expect(picker).toHaveValue("af_heart");

  const test = page.getByRole("button", { name: "Test" });
  await expect(test).toBeVisible();
  await test.click();

  const synth = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__ttsCalls as {
      cmd: string;
      args?: Record<string, unknown>;
    }[])
      .filter((call) => call.cmd === "tts_synthesize")
      .map((call) => call.args),
  );
  expect(synth[synth.length - 1]).toEqual({ text: "", voice: "af_heart" });
});

/**
 * PR #233 review, finding 3: the picker fallback has to ask the shell for the
 * language's default voice instead of assuming `kokoroVoices[0]`, which only
 * matches while the catalogue's first entry is that default.
 */
test("the picker falls back to the shell's language default, not catalogue order", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      theme: "dawn",
      stt: { language: "auto" },
      tts: { voice: "", rate: 1, language: "id", backend: "metal", flash_attn: "on" },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    const voices = [
      { id: "af_bella", label: "Bella", group: "Female English", description: "Energetic and expressive delivery." },
      { id: "af_heart", label: "Heart", group: "Female English", description: "Warm and natural — the default narration voice." },
    ];
    const models = [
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
        name: "Kokoro voices v1.0",
        file: "voices-v1.0.bin",
        size_bytes: 28_200_000,
        zh: "",
        note: "54 voices",
        languages: [],
        downloaded: true,
        selected: true,
      },
    ];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state, tts: { ...state.tts } };
        if (cmd === "tts_model_catalog") return models.map((row) => ({ ...row }));
        if (cmd === "tts_kokoro_voices") return voices.map((row) => ({ ...row }));
        if (cmd === "tts_default_voice") return "af_heart";
        if (cmd === "tts_flash") return { nodes: 0, not_used: null };
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const picker = page.getByLabel("Text to speech voice");
  await expect(picker).toHaveValue("af_heart");
});

/**
 * `kokoro-one-voice` measure audit: the voice picker updated itself before
 * `tts_save_voice` answered, so a refused write left Settings showing a voice
 * the shell never stored and reported nothing. It must roll back to the stored
 * voice and show the shell's reason like the other Settings controls do.
 */
test("a rejected voice write puts the picker back and shows the reason", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      theme: "dawn",
      stt: { language: "auto" },
      tts: { voice: "af_heart", rate: 1, language: "en", backend: "metal", flash_attn: "on" },
      llm: null,
      quota_gb: 5,
      retention_days: null,
    };
    const voices = [
      { id: "af_heart", label: "Heart", group: "Female English", description: "Warm and natural — the default narration voice." },
      { id: "af_bella", label: "Bella", group: "Female English", description: "Energetic and expressive delivery." },
    ];
    const models = [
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
        name: "Kokoro voices v1.0",
        file: "voices-v1.0.bin",
        size_bytes: 28_200_000,
        zh: "",
        note: "54 voices",
        languages: [],
        downloaded: true,
        selected: true,
      },
    ];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state, tts: { ...state.tts } };
        if (cmd === "tts_model_catalog") return models.map((row) => ({ ...row }));
        if (cmd === "tts_kokoro_voices") return voices.map((row) => ({ ...row }));
        if (cmd === "tts_flash") return { nodes: 0, not_used: null };
        if (cmd === "tts_save_voice") throw new Error("settings.json is read-only");
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const picker = page.getByLabel("Text to speech voice");
  await expect(picker).toHaveValue("af_heart");
  await picker.selectOption("af_bella");

  await expect(page.getByRole("alert")).toContainText("settings.json is read-only");
  await expect(picker).toHaveValue("af_heart");
});

/**
 * The Screen Recording row is where a one-sided meeting sends a person ("allow
 * Screen Recording", capture-system-audio R3). After they grant it in System
 * Settings and come back, the row must re-read the shell's status on focus
 * instead of keeping the "Not Granted" answer from when the window opened.
 */
test("returning from System Settings refreshes the Screen Recording permission row", async ({ page }) => {
  await page.addInitScript(() => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const listeners = new Map<string, number[]>();
    const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
    let nextId = 1;
    let screenRecording = false;
    const settings = {
      offline: true,
      pause_captures: false,
      default_scope: "window",
      panel_placement: "near",
      panel_open_as: "mini",
      fullscreen_display_id: null,
      ptt_hotkey: "F8",
      dismiss_hotkey: "Alt+Shift+D",
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__setScreenRecording = (value: boolean) => {
      screenRecording = value;
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          listeners.set(event, [...(listeners.get(event) ?? []), Number(args?.handler ?? 0)]);
          return nextId++;
        }
        if (cmd === "plugin:event|unlisten") return null;
        if (cmd === "get_settings") return settings;
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: screenRecording, microphone: "granted", accessibility: true };
        }
        return null;
      },
      transformCallback: (cb: (ev: { payload: unknown }) => void) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
    };
    (window as unknown as Record<string, unknown>).__emitTauri = (event: string, payload?: unknown) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ payload });
    };
  });
  await page.goto("/?view=settings");

  const row = page
    .locator("#access > div.flex.flex-col > div")
    .filter({ hasText: "Screen Recording" })
    .first();
  await expect(row.getByText("Not Granted")).toBeVisible();
  await expect(row.getByRole("button", { name: "Grant" })).toBeVisible();

  await expect
    .poll(async () =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__calls as { cmd: string; args?: Record<string, unknown> }[]).some(
          (call) => call.cmd === "plugin:event|listen" && call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // The person returns from System Settings with Screen Recording granted.
  await page.evaluate(() => {
    const set = (window as unknown as Record<string, unknown>).__setScreenRecording as (value: boolean) => void;
    set(true);
    const emit = (window as unknown as Record<string, unknown>).__emitTauri as (
      event: string,
      payload?: unknown,
    ) => void;
    emit("tauri://focus");
  });

  await expect(row.getByText("Granted", { exact: true })).toBeVisible();
  await expect(row.getByRole("button", { name: "Revoke" })).toBeVisible();
});

/**
 * `answer-length` (docs/prd/make-the-answer-length-count.md R1/R3): the
 * Answer length control must be drawn from the saved profile, send the chosen
 * value through `set_settings`, and restore it when Settings is reopened —
 * not merely carry a label and a caption.
 */
test("the saved Answer length control is drawn in Settings and persists through set_settings", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("answer-length-state");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          theme: "dawn",
          answer_length: "short",
          stt: { language: "auto" },
          tts: { voice: "", rate: 1 },
          llm: null,
          quota_gb: 5,
          retention_days: null,
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          Object.assign(state, next);
          window.localStorage.setItem("answer-length-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const group = page.getByRole("group", { name: "Answer length" });
  await expect(group).toBeVisible();
  const shortButton = group.getByRole("button", { name: "Short", exact: true });
  const normalButton = group.getByRole("button", { name: "Normal", exact: true });
  await expect(shortButton).toHaveAttribute("aria-pressed", "true");
  await expect(normalButton).toHaveAttribute("aria-pressed", "false");

  await normalButton.click();
  await expect(normalButton).toHaveAttribute("aria-pressed", "true");
  await expect(shortButton).toHaveAttribute("aria-pressed", "false");

  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as { cmd: string; args?: { settings?: Record<string, unknown> } }[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings ?? {}),
  );
  expect(writes.length).toBeGreaterThan(0);
  expect(writes[writes.length - 1].answer_length).toBe("normal");

  await page.reload();
  await expect(page.getByRole("group", { name: "Answer length" }).getByRole("button", { name: "Normal", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

/**
 * `live-companion` measure audit: the shell reads `live_context.enabled`,
 * `window_secs` and `off_list` from settings and `lib.rs` says the switch is
 * turned on "in Settings", but the Settings window had no live-context
 * controls at all — enabling the feature or naming an app to never watch
 * meant hand-editing `settings.json`. The section now flips the switch, picks
 * the window and saves the off-list through `set_settings`, and restores the
 * saved state on reopen.
 */
test("Live context settings turn it on, pick the window and save the off-list", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("live-context-settings");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          theme: "dawn",
          pause_captures: false,
          stt: { language: "auto" },
          tts: { voice: "", rate: 1 },
          llm: null,
          quota_gb: 5,
          retention_days: null,
          live_context: { enabled: false, window_secs: 60, off_list: [] },
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__liveCalls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return JSON.parse(JSON.stringify(state));
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          for (const [key, value] of Object.entries(next)) state[key] = value;
          window.localStorage.setItem("live-context-settings", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Live context" });
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  const lastWrite = async () =>
    page.evaluate(() => {
      const calls = (window as unknown as Record<string, unknown>).__liveCalls as {
        cmd: string;
        args?: { settings?: Record<string, unknown> };
      }[];
      const writes = calls.filter((call) => call.cmd === "set_settings");
      return writes[writes.length - 1]?.args?.settings;
    });

  expect((await lastWrite())?.live_context).toEqual({
    enabled: true,
    window_secs: 60,
    off_list: [],
  });

  const windowPicker = page.getByLabel("Live context window");
  await expect(windowPicker).toHaveValue("60");
  await windowPicker.selectOption("120");
  await expect(windowPicker).toHaveValue("120");
  expect((await lastWrite())?.live_context).toEqual({
    enabled: true,
    window_secs: 120,
    off_list: [],
  });

  const offList = page.getByLabel("Apps to never watch");
  await expect(offList).toHaveValue("");
  await offList.fill("1Password, Slack, 1password,  ");
  await page.getByRole("button", { name: "Save apps" }).click();
  expect((await lastWrite())?.live_context).toEqual({
    enabled: true,
    window_secs: 120,
    off_list: ["1Password", "Slack"],
  });
  await expect(offList).toHaveValue("1Password, Slack");

  await page.reload();
  await expect(page.getByRole("switch", { name: "Live context" })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByLabel("Live context window")).toHaveValue("120");
  await expect(page.getByLabel("Apps to never watch")).toHaveValue("1Password, Slack");
});

/**
 * `honour-the-default-scope` measure audit: the switch that decides what an
 * unboxed ask captures must save the value the shell reads on the next ask and
 * restore it when Settings is reopened.
 */
test("the Default capture scope switch saves the scope and restores it", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("default-scope-state");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          default_scope: "window",
          theme: "dawn",
          panel_placement: "near",
          panel_open_as: "mini",
          ptt_hotkey: "F8",
          dismiss_hotkey: "Alt+Shift+D",
          quota_gb: 5,
          retention_days: null,
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__scopeCalls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          Object.assign(state, next);
          window.localStorage.setItem("default-scope-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const scope = page.getByRole("group", { name: "Default capture scope" });
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");

  await scope.getByRole("button", { name: "Whole screen" }).click();
  await expect(scope.getByRole("button", { name: "Whole screen" })).toHaveAttribute("aria-pressed", "true");
  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__scopeCalls as {
      cmd: string;
      args?: { settings?: Record<string, unknown> };
    }[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings?.default_scope),
  );
  expect(writes[writes.length - 1]).toBe("fullscreen");

  await page.reload();
  await expect(
    page.getByRole("group", { name: "Default capture scope" }).getByRole("button", { name: "Whole screen" }),
  ).toHaveAttribute("aria-pressed", "true");

  await page.getByRole("group", { name: "Default capture scope" }).getByRole("button", { name: "Active window" }).click();
  await expect(
    page.getByRole("group", { name: "Default capture scope" }).getByRole("button", { name: "Active window" }),
  ).toHaveAttribute("aria-pressed", "true");
  const restored = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__scopeCalls as {
      cmd: string;
      args?: { settings?: Record<string, unknown> };
    }[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings?.default_scope),
  );
  expect(restored[restored.length - 1]).toBe("window");
  await page.reload();
  await expect(
    page.getByRole("group", { name: "Default capture scope" }).getByRole("button", { name: "Active window" }),
  ).toHaveAttribute("aria-pressed", "true");
});

/**
 * A rejected `set_settings` for the scope must not leave the switch claiming a
 * scope the shell never stored: that would restore the exact defect the
 * feature removed, a scope control that decides nothing.
 */
test("a rejected Default capture scope write puts the switch back and shows the reason", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      default_scope: "window",
      theme: "dawn",
      panel_placement: "near",
      panel_open_as: "mini",
      ptt_hotkey: "F8",
      dismiss_hotkey: "Alt+Shift+D",
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (next.default_scope === "fullscreen") {
            throw new Error("settings.json is read-only");
          }
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const scope = page.getByRole("group", { name: "Default capture scope" });
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");

  await scope.getByRole("button", { name: "Whole screen" }).click();

  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("alert")).toContainText("settings.json is read-only");
});

/**
 * One parked `set_settings` write, with the test controlling when it fails, so
 * race tests do not depend on wall-clock sleeps. Optionally rejects every write
 * to a second value and serves a shell-confirmed payload from `set_vault_path`.
 */
type RaceField = "default_scope" | "launch_at_login";

type ParkedWriteMock = {
  state: Record<string, unknown>;
  field: RaceField;
  value: unknown;
  error: string;
  alwaysReject?: { field: RaceField; value: unknown; error: string };
  vaultPayload?: Record<string, unknown>;
};

async function installParkedWriteMock(page: Page, options: ParkedWriteMock) {
  await page.addInitScript((opts) => {
    const settings = { ...opts.state };
    let rejectParked: (() => void) | null = null;
    let matchingWrites = 0;
    const w = window as unknown as Record<string, unknown>;
    w.__parkedWritePending = () => rejectParked !== null;
    w.__rejectParkedWrite = () => {
      rejectParked?.();
      rejectParked = null;
    };
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "get_settings") return { ...settings };
        if (cmd === "validate_hotkey" || cmd === "validate_dismiss_hotkey") return null;
        if (cmd === "set_vault_path" && opts.vaultPayload) return { ...opts.vaultPayload };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (opts.alwaysReject && next[opts.alwaysReject.field] === opts.alwaysReject.value) {
            throw new Error(opts.alwaysReject.error);
          }
          if (next[opts.field] === opts.value) {
            matchingWrites += 1;
            if (matchingWrites === 1) {
              await new Promise<void>((_resolve, reject) => {
                rejectParked = () => reject(new Error(opts.error));
              });
            }
          }
          Object.assign(settings, next);
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  }, options);
}

async function waitForParkedWrite(page: Page) {
  await expect
    .poll(() => page.evaluate(() => Boolean((window as unknown as Record<string, unknown>).__parkedWritePending?.())))
    .toBe(true);
}

async function rejectParkedWrite(page: Page) {
  await page.evaluate(async () => {
    const reject = (window as unknown as Record<string, unknown>).__rejectParkedWrite as () => void;
    reject();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

const SCOPE_RACE_STATE = {
  offline: true,
  default_scope: "window",
  theme: "dawn",
  panel_placement: "near",
  panel_open_as: "mini",
  ptt_hotkey: "F8",
  dismiss_hotkey: "Alt+Shift+D",
  quota_gb: 5,
  retention_days: null,
};

const LAUNCH_RACE_STATE = {
  offline: true,
  launch_at_login: true,
  theme: "dawn",
  answer_length: "short",
  stt: { language: "auto" },
  tts: { voice: "", rate: 1 },
  llm: null,
  quota_gb: 5,
  retention_days: null,
};

/**
 * Three clicks in flight: a late rejection of the first write must not undo a
 * newer choice even when that newer choice targets the same scope, nor show a
 * stale error over it.
 */
test("a late rejection of an earlier Default capture scope write cannot clobber a newer choice to the same scope", async ({ page }) => {
  await installParkedWriteMock(page, {
    state: SCOPE_RACE_STATE,
    field: "default_scope",
    value: "fullscreen",
    error: "settings.json is read-only",
  });
  await page.goto("/?view=settings");

  const scope = page.getByRole("group", { name: "Default capture scope" });
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");

  await scope.getByRole("button", { name: "Whole screen" }).click();
  await waitForParkedWrite(page);
  await scope.getByRole("button", { name: "Active window" }).click();
  await scope.getByRole("button", { name: "Whole screen" }).click();
  await expect(scope.getByRole("button", { name: "Whole screen" })).toHaveAttribute("aria-pressed", "true");

  await rejectParkedWrite(page);
  await expect(scope.getByRole("button", { name: "Whole screen" })).toHaveAttribute("aria-pressed", "true");
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change the default capture scope" }),
  ).toHaveCount(0);
});

/**
 * Two rejected scope writes in a row: the second rollback must restore the
 * scope the shell actually persists, not the first click's optimistic value
 * that never reached disk.
 */
test("two rejected Default capture scope writes restore the persisted scope", async ({ page }) => {
  await installParkedWriteMock(page, {
    state: SCOPE_RACE_STATE,
    field: "default_scope",
    value: "fullscreen",
    error: "settings.json is read-only",
    alwaysReject: {
      field: "default_scope",
      value: "window",
      error: "settings.json is read-only",
    },
  });
  await page.goto("/?view=settings");

  const scope = page.getByRole("group", { name: "Default capture scope" });
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");

  await scope.getByRole("button", { name: "Whole screen" }).click();
  await waitForParkedWrite(page);
  await scope.getByRole("button", { name: "Active window" }).click();
  // Wait for the second write's rejection before rejecting the first: the
  // rollback must land on the persisted scope ("window"), not on the first
  // click's optimistic "fullscreen" that never reached disk.
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change the default capture scope" }),
  ).toHaveCount(1);
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");
  await rejectParkedWrite(page);
  await expect(scope.getByRole("button", { name: "Active window" })).toHaveAttribute("aria-pressed", "true");
});

/**
 * A vault save returns the full shell settings payload while a scope write is
 * still pending: applying that payload must refresh the persisted-scope ref,
 * so the later rejection restores the scope the shell reported, not a stale one.
 */
test("a vault save payload updates the persisted scope before a late rejection", async ({ page }) => {
  await installParkedWriteMock(page, {
    state: SCOPE_RACE_STATE,
    field: "default_scope",
    value: "fullscreen",
    error: "settings.json is read-only",
    vaultPayload: {
      ...SCOPE_RACE_STATE,
      default_scope: "fullscreen",
      vault_path: "/tmp/notes-vault",
    },
  });
  await page.goto("/?view=settings");

  const scope = page.getByRole("group", { name: "Default capture scope" });
  await scope.getByRole("button", { name: "Whole screen" }).click();
  await waitForParkedWrite(page);

  await page.getByLabel("Vault path").fill("/tmp/notes-vault");
  await page.getByRole("button", { name: "Use this vault" }).click();
  // The Clear button only renders once the shell-confirmed payload has been
  // applied, so this gates on the save finishing before the rejection.
  await expect(page.getByRole("button", { name: "Clear" })).toBeVisible();

  await rejectParkedWrite(page);
  await expect(scope.getByRole("button", { name: "Whole screen" })).toHaveAttribute("aria-pressed", "true");
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change the default capture scope" }),
  ).toHaveCount(0);
});

/**
 * A hotkey save persists the full settings object, including the optimistic
 * scope; once that write is confirmed the persisted ref must follow it so a
 * later rejection of the scope write does not roll back to a stale value, and
 * no stale error is shown when the shell already persisted that scope.
 */
const HOTKEY_RACE_CASES = [
  {
    label: "Push-to-talk hotkey",
    recorderName: "Press the key you want to hold to talk. Modifiers optional. Escape cancels.",
    key: "F9",
  },
  {
    label: "Dismiss hotkey",
    recorderName: "Press the key that should dismiss the panel. Modifiers optional. Escape cancels.",
    key: "F10",
  },
] as const;

for (const hotkeyCase of HOTKEY_RACE_CASES) {
  test(`a confirmed ${hotkeyCase.label} write updates the persisted scope for a late rejection`, async ({ page }) => {
    await installParkedWriteMock(page, {
      state: SCOPE_RACE_STATE,
      field: "default_scope",
      value: "fullscreen",
      error: "settings.json is read-only",
    });
    await page.goto("/?view=settings");

    const scope = page.getByRole("group", { name: "Default capture scope" });
    await scope.getByRole("button", { name: "Whole screen" }).click();
    await waitForParkedWrite(page);

    const row = page.getByText(hotkeyCase.label, { exact: true }).locator("..").locator("..");
    await row.getByRole("button", { name: "Change" }).click();
    const recorder = page.getByRole("group", { name: hotkeyCase.recorderName });
    await recorder.press(hotkeyCase.key);
    await recorder.getByRole("button", { name: "Use this" }).click();
    await expect(recorder).toHaveCount(0);

    await rejectParkedWrite(page);
    await expect(scope.getByRole("button", { name: "Whole screen" })).toHaveAttribute("aria-pressed", "true");
    await expect(
      page.getByRole("alert").filter({ hasText: "Couldn't change the default capture scope" }),
    ).toHaveCount(0);
  });
}

/**
 * Launch at login has the same optimistic write: a late rejection of the first
 * toggle must not roll the switch back over a newer choice, nor show a stale
 * error over it.
 */
test("a late rejection of an earlier Launch at login write cannot clobber a newer choice", async ({ page }) => {
  await installParkedWriteMock(page, {
    state: LAUNCH_RACE_STATE,
    field: "launch_at_login",
    value: false,
    error: "com.ruoxi.shell login agent could not be removed",
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await toggle.click();
  await waitForParkedWrite(page);
  await toggle.click();
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");

  await rejectParkedWrite(page);
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change Launch at login" }),
  ).toHaveCount(0);
});

/**
 * Two rejected Launch at login writes in a row: the second rollback must
 * restore the value the shell actually persisted ("on"), not the first
 * click's optimistic "off" that never reached disk.
 */
test("two rejected Launch at login writes restore the persisted value", async ({ page }) => {
  await installParkedWriteMock(page, {
    state: LAUNCH_RACE_STATE,
    field: "launch_at_login",
    value: false,
    error: "com.ruoxi.shell login agent could not be removed",
    alwaysReject: {
      field: "launch_at_login",
      value: true,
      error: "com.ruoxi.shell login agent could not be installed",
    },
  });
  await page.goto("/?view=settings");

  const toggle = page.getByRole("switch", { name: "Launch at login" });
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await toggle.click();
  await waitForParkedWrite(page);
  await toggle.click();
  // Wait for the second write's rejection while the first is still pending:
  // the rollback must land on the persisted "on", not the first click's "off".
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change Launch at login" }),
  ).toHaveCount(1);
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  await rejectParkedWrite(page);
  await expect(toggle).toHaveAttribute("aria-checked", "true");
});

/**
 * R1 of `docs/prd/offer-the-meeting-summary-switch.md`: Settings → Meetings
 * draws the existing `meeting_context_summary` rollback switch from the shell
 * value, and an older settings.json with no such field reads as the shell's
 * on default (`settings.rs`'s `default_true`).
 */
test("Meeting context summary shows the saved state and defaults on", async ({ page }) => {
  await page.addInitScript(() => {
    const build = () => {
      const variant = window.localStorage.getItem("meeting-summary-state") ?? "true";
      const state: Record<string, unknown> = {
        offline: true,
        theme: "dawn",
        panel_open_as: "mini",
        quota_gb: 5,
        retention_days: null,
      };
      if (variant === "true") state.meeting_context_summary = true;
      if (variant === "false") state.meeting_context_summary = false;
      return state;
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return build();
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const label = "Meeting context summary";
  await expect(page.getByRole("switch", { name: label })).toHaveAttribute("aria-checked", "true");

  await page.evaluate(() => window.localStorage.setItem("meeting-summary-state", "absent"));
  await page.reload();
  await expect(page.getByRole("switch", { name: label })).toHaveAttribute("aria-checked", "true");

  await page.evaluate(() => window.localStorage.setItem("meeting-summary-state", "false"));
  await page.reload();
  await expect(page.getByRole("switch", { name: label })).toHaveAttribute("aria-checked", "false");
});

/**
 * R2 of `docs/prd/offer-the-meeting-summary-switch.md`: toggling the
 * `Meeting context summary` switch sends the full settings through
 * `set_settings`, re-reads the shell's saved state after the write succeeds,
 * and restores the shell-confirmed value with the shell's refusal sentence
 * when the write is rejected.
 */
test("Meeting context summary persists its toggle and rolls back a refused write", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("meeting-summary-write");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          theme: "dawn",
          panel_open_as: "mini",
          quota_gb: 5,
          retention_days: null,
          stt: { language: "auto" },
          meeting_context_summary: true,
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__summaryCalls = calls;
    (window as unknown as Record<string, unknown>).__refuseSummaryWrite = false;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          if ((window as unknown as Record<string, unknown>).__refuseSummaryWrite) {
            throw new Error("settings.json is read-only");
          }
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          Object.assign(state, next);
          window.localStorage.setItem("meeting-summary-write", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const label = "Meeting context summary";
  const toggle = page.getByRole("switch", { name: label });
  await expect(toggle).toHaveAttribute("aria-checked", "true");

  // A rejected write restores the shell-confirmed "on" and explains why.
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__refuseSummaryWrite = true;
  });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't change Meeting context summary" })).toContainText(
    "settings.json is read-only",
  );

  // A successful write sends the full settings and re-reads the saved state.
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__refuseSummaryWrite = false;
  });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await expect(
    page.getByRole("alert").filter({ hasText: "Couldn't change Meeting context summary" }),
  ).toHaveCount(0);

  const calls = await page.evaluate(
    () =>
      (window as unknown as Record<string, unknown>).__summaryCalls as {
        cmd: string;
        args?: { settings?: Record<string, unknown> };
      }[],
  );
  const writeIndex = calls.map((call) => call.cmd).lastIndexOf("set_settings");
  expect(writeIndex).toBeGreaterThan(-1);
  const written = calls[writeIndex].args?.settings ?? {};
  expect(written.meeting_context_summary).toBe(false);
  expect(written.theme).toBe("dawn");
  expect(written.panel_open_as).toBe("mini");
  expect(written.quota_gb).toBe(5);
  expect(written.stt).toEqual({ language: "auto" });
  expect(calls.slice(writeIndex + 1).some((call) => call.cmd === "get_settings")).toBe(true);

  await page.reload();
  await expect(page.getByRole("switch", { name: label })).toHaveAttribute("aria-checked", "false");
});

/**
 * R4 of `docs/prd/rebind-capture-hotkeys.md`: Settings → Voice and answers
 * draws the three capture hotkey rows from the saved profile; each Change row
 * validates through `validate_capture_hotkey`, persists the full settings via
 * `set_settings`, and keeps the previous key with the shell's refusal sentence
 * when validation or saving fails.
 */
test("Capture hotkeys show saved chords and persist or refuse honestly", async ({ page }) => {
  await page.addInitScript(() => {
    const stored = window.localStorage.getItem("capture-hotkeys-write");
    const state: Record<string, unknown> = stored
      ? (JSON.parse(stored) as Record<string, unknown>)
      : {
          offline: true,
          ptt_hotkey: "F8",
          dismiss_hotkey: "Alt+Shift+D",
          capture_region_hotkey: "Alt+Shift+1",
          capture_window_hotkey: "Alt+Shift+2",
          capture_fullscreen_hotkey: "Alt+Shift+3",
          theme: "dawn",
          panel_open_as: "mini",
          quota_gb: 5,
          retention_days: null,
          stt: { language: "auto" },
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const savedWrites: Record<string, unknown>[] = [];
    (window as unknown as Record<string, unknown>).__captureCalls = calls;
    (window as unknown as Record<string, unknown>).__savedCaptureWrites = savedWrites;
    (window as unknown as Record<string, unknown>).__failCaptureSave = "";
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "validate_capture_hotkey") {
          if (args?.accel === "Alt+Shift+D") {
            throw "Alt+Shift+D is already the dismiss hotkey — choose a different key.";
          }
          return null;
        }
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          if (
            (window as unknown as Record<string, unknown>).__failCaptureSave ===
            String(next.capture_fullscreen_hotkey)
          ) {
            throw new Error("settings.json is read-only");
          }
          Object.assign(state, next);
          window.localStorage.setItem("capture-hotkeys-write", JSON.stringify(state));
          savedWrites.push({ ...next });
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const rowFor = (label: string) =>
    page.getByText(label, { exact: true }).locator("..").locator("..");
  const savedRows = [
    { label: "Capture region", caps: ["⌥", "⇧", "1"] },
    { label: "Capture window", caps: ["⌥", "⇧", "2"] },
    { label: "Capture full screen", caps: ["⌥", "⇧", "3"] },
  ];
  for (const saved of savedRows) {
    await expect(rowFor(saved.label).locator("kbd")).toHaveText(saved.caps);
  }
  await expect(page.getByText("Applies on the next start.")).toBeVisible();

  // A clean change records the chord, validates the region slot, and saves the
  // full profile with the other saved shortcuts intact.
  await rowFor("Capture region").getByRole("button", { name: "Change" }).click();
  const regionRecorder = page.getByRole("group", {
    name: "Press the key that should take a region capture. Modifiers optional. Escape cancels.",
  });
  await regionRecorder.press("Alt+Shift+4");
  await regionRecorder.getByRole("button", { name: "Use this" }).click();
  await expect(regionRecorder).toHaveCount(0);
  await expect(rowFor("Capture region").locator("kbd")).toHaveText(["⌥", "⇧", "4"]);

  // Validation refusal: the recorder stays open with the sentence and the row
  // keeps its previous saved key once dismissed.
  await rowFor("Capture window").getByRole("button", { name: "Change" }).click();
  const windowRecorder = page.getByRole("group", {
    name: "Press the key that should take a window capture. Modifiers optional. Escape cancels.",
  });
  await windowRecorder.press("Alt+Shift+D");
  await windowRecorder.getByRole("button", { name: "Use this" }).click();
  await expect(windowRecorder).toContainText(
    "Alt+Shift+D is already the dismiss hotkey — choose a different key.",
  );
  await windowRecorder.press("Escape");
  await expect(windowRecorder).toHaveCount(0);
  await expect(rowFor("Capture window").locator("kbd")).toHaveText(["⌥", "⇧", "2"]);

  // Saving refusal: the shell's rejected write keeps the previous key too.
  await page.evaluate(() => {
    (window as unknown as Record<string, unknown>).__failCaptureSave = "Alt+Shift+5";
  });
  await rowFor("Capture full screen").getByRole("button", { name: "Change" }).click();
  const fullscreenRecorder = page.getByRole("group", {
    name: "Press the key that should take a full-screen capture. Modifiers optional. Escape cancels.",
  });
  await fullscreenRecorder.press("Alt+Shift+5");
  await fullscreenRecorder.getByRole("button", { name: "Use this" }).click();
  await expect(fullscreenRecorder).toContainText("Couldn't save that hotkey");
  await fullscreenRecorder.press("Escape");
  await expect(fullscreenRecorder).toHaveCount(0);
  await expect(rowFor("Capture full screen").locator("kbd")).toHaveText(["⌥", "⇧", "3"]);

  const calls = await page.evaluate(
    () =>
      (window as unknown as Record<string, unknown>).__captureCalls as {
        cmd: string;
        args?: Record<string, unknown>;
      }[],
  );
  expect(calls).toContainEqual({
    cmd: "validate_capture_hotkey",
    args: { intent: "region", accel: "Alt+Shift+4" },
  });
  expect(calls).toContainEqual({
    cmd: "validate_capture_hotkey",
    args: { intent: "window", accel: "Alt+Shift+D" },
  });
  expect(calls).toContainEqual({
    cmd: "validate_capture_hotkey",
    args: { intent: "fullscreen", accel: "Alt+Shift+5" },
  });
  const writes = calls
    .filter((call) => call.cmd === "set_settings")
    .map((call) => (call.args?.settings ?? {}) as Record<string, unknown>);
  const savedWrites = await page.evaluate(
    () =>
      (window as unknown as Record<string, unknown>).__savedCaptureWrites as Record<
        string,
        unknown
      >[],
  );
  expect(writes).toContainEqual(
    expect.objectContaining({ capture_fullscreen_hotkey: "Alt+Shift+5" }),
  );
  expect(writes.some((write) => write.capture_window_hotkey === "Alt+Shift+D")).toBe(false);
  const saved = savedWrites.find((write) => write.capture_region_hotkey === "Alt+Shift+4");
  expect(saved).toBeTruthy();
  expect(saved?.ptt_hotkey).toBe("F8");
  expect(saved?.dismiss_hotkey).toBe("Alt+Shift+D");
  expect(saved?.capture_window_hotkey).toBe("Alt+Shift+2");
  expect(saved?.capture_fullscreen_hotkey).toBe("Alt+Shift+3");
  expect(savedWrites.some((write) => write.capture_window_hotkey === "Alt+Shift+D")).toBe(false);
  expect(savedWrites.some((write) => write.capture_fullscreen_hotkey === "Alt+Shift+5")).toBe(false);

  await page.reload();
  await expect(rowFor("Capture region").locator("kbd")).toHaveText(["⌥", "⇧", "4"]);
  await expect(rowFor("Capture window").locator("kbd")).toHaveText(["⌥", "⇧", "2"]);
  await expect(rowFor("Capture full screen").locator("kbd")).toHaveText(["⌥", "⇧", "3"]);
});
