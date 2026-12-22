import { expect, test } from "@playwright/test";

/**
 * Refinement gate for `annotate-the-screen` R5: the shell's `Settings` already
 * round-trips `annotation.color`, `annotation.width` and `annotation.ttl_ms`,
 * but the Settings window drew no control for them, so changing how answers
 * draw meant hand-editing `settings.json`. The controls must show the stored
 * values, persist a full profile through `set_settings`, and restore them when
 * the window is reopened.
 */
test("annotation controls save colour, width and lifetime and restore them", async ({ page }) => {
  await page.addInitScript(() => {
    const saved = window.localStorage.getItem("annotation-settings-state");
    const state = saved
      ? (JSON.parse(saved) as Record<string, unknown>)
      : {
          offline: true,
          theme: "night",
          answer_length: "short",
          stt: { language: "auto" },
          tts: { voice: "", rate: 1 },
          llm: null,
          annotation: { color: "amber", width: "thick", ttl_ms: 9000 },
          quota_gb: 5,
          retention_days: null,
        };
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    (window as unknown as Record<string, unknown>).__annotationCalls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") return { ...state };
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          Object.assign(state, next);
          window.localStorage.setItem("annotation-settings-state", JSON.stringify(state));
          return null;
        }
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "stt_catalog") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  const color = page.getByLabel("Annotation colour");
  const width = page.getByLabel("Annotation stroke width");
  const lifetime = page.getByLabel("Annotation lifetime");

  await expect(color).toHaveValue("amber");
  await expect(width).toHaveValue("thick");
  await expect(lifetime).toHaveValue("9000");

  await color.selectOption("blue");
  await width.selectOption("thin");
  await lifetime.selectOption("15000");

  const writes = await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__annotationCalls as {
      cmd: string;
      args?: { settings?: Record<string, unknown> };
    }[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => call.args?.settings ?? {}),
  );
  expect(writes.length).toBeGreaterThan(0);
  expect(writes[writes.length - 1].annotation).toEqual({
    color: "blue",
    width: "thin",
    ttl_ms: 15000,
  });
  expect(writes[writes.length - 1].theme).toBe("night");
  expect(writes[writes.length - 1].stt).toEqual({ language: "auto" });

  await page.reload();
  await expect(page.getByLabel("Annotation colour")).toHaveValue("blue");
  await expect(page.getByLabel("Annotation stroke width")).toHaveValue("thin");
  await expect(page.getByLabel("Annotation lifetime")).toHaveValue("15000");
});

test("annotation controls fall back to the shell defaults and clamp a bad lifetime", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      annotation: { color: "purple", width: "wide", ttl_ms: 999999 },
      quota_gb: 5,
      retention_days: null,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") return { ...state };
        if (cmd === "capture_store_stats") return { count: 0, bytes: 0, oldest_ms: null };
        if (cmd === "list_displays") return [];
        if (cmd === "stt_catalog") return [];
        if (cmd === "permissions_status") {
          return { screen_recording: true, microphone: "granted", accessibility: true };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=settings");

  await expect(page.getByLabel("Annotation colour")).toHaveValue("red");
  await expect(page.getByLabel("Annotation stroke width")).toHaveValue("medium");
  await expect(page.getByLabel("Annotation lifetime")).toHaveValue("30000");
});
