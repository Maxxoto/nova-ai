import { expect, test, type Page } from "@playwright/test";

/**
 * Refinement of `docs/prd/mark-deleted-capture-refs.md` (measure job, at target).
 *
 * Clearing the local store from Settings used to drop the confirmation, refetch
 * the stats and say nothing — and the Memory section mounted beside it kept
 * showing the deleted capture's id in `source_refs` until the window reopened.
 * The shell command now reports what it swept; the window says how many
 * captures went and how many notes were marked, and refreshes the Memory list
 * in the same window.
 */

type Call = { cmd: string; args?: Record<string, unknown> };

type Wire = {
  cleared: boolean;
  failClear: boolean;
  legacyReport?: boolean;
  failAfterMark?: boolean;
  captureIdsOnly?: boolean;
  missingMarkedMemory?: boolean;
  failArchive?: boolean;
};

/** Serve the Settings window's commands, with one capture cited by one note. */
async function openSettings(page: Page, wire: Wire = { cleared: false, failClear: false }): Promise<void> {
  await page.addInitScript(
    (initial: Wire) => {
      const state = { ...initial };
      const calls: Call[] = [];
      (window as unknown as Record<string, unknown>).__CALLS__ = calls;
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          calls.push({ cmd, args });
          if (cmd === "get_settings") return { quota_gb: 5 };
          if (cmd === "capture_store_stats") {
            return state.cleared
              ? { count: 0, bytes: 0, oldest_ms: null }
              : { count: 1, bytes: 120_000, oldest_ms: 1_758_211_353_000 };
          }
          if (cmd === "memory_list") {
            return [
              {
                id: "mem_deleted_ref",
                kind: "semantic",
                created: "2026-12-15T00:00:00.000Z",
                source_refs: [state.cleared ? "[deleted-capture]" : "cap_del_01"],
                snippet: "A fact learned from a capture.",
              },
            ];
          }
          if (cmd === "memory_archived_list") return [];
          if (cmd === "memory_archive") {
            if (initial.failArchive) throw new Error("memory store unavailable");
            return null;
          }
          if (cmd === "list_displays") return [];
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
          }
          if (cmd === "capture_delete_all") {
            if (state.failClear) throw new Error("store unavailable");
            state.cleared = true;
            // mark_deleted_captures writes notes one by one, so a failure can
            // land after a note was already marked while the command rejects.
            if (initial.failAfterMark) throw new Error("memory write failed");
            if (initial.legacyReport) return null;
            if (initial.missingMarkedMemory) {
              return { captures: { capture_ids: ["cap_del_01"], removed: 1 } };
            }
            if (initial.captureIdsOnly) {
              return {
                captures: { capture_ids: ["cap_del_01", "cap_del_02"] },
                marked_memory: 1,
              };
            }
            return {
              captures: { capture_ids: ["cap_del_01"], removed: 1 },
              marked_memory: 1,
            };
          }
          return null;
        },
      };
    },
    wire,
  );
  await page.goto("/?view=settings");
}

async function confirmDeleteAll(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Delete all…" }).click();
  await page.getByLabel("Confirmation").fill("DELETE");
  await page.getByRole("button", { name: "Delete all", exact: true }).click();
}

test("clearing from Settings reports the sweep and refreshes the Memory list", async ({ page }) => {
  await openSettings(page);
  const memory = page.locator("#memory");
  const privacy = page.locator("#privacy");

  await expect(memory).toContainText("cap_del_01");

  await confirmDeleteAll(page);

  // The notice reports what the shell actually swept, not just "done".
  await expect(privacy.getByRole("status")).toContainText("1 capture");
  await expect(privacy.getByRole("status")).toContainText("1 note marked");

  // The Memory section beside it re-reads the store instead of keeping the
  // deleted capture's id on screen.
  await expect(memory).toContainText("[deleted-capture]");
  await expect(memory).not.toContainText("cap_del_01");
});

test("a failed clear says so instead of looking like it worked", async ({ page }) => {
  await openSettings(page, { cleared: false, failClear: true });

  await confirmDeleteAll(page);

  await expect(page.locator("#privacy").getByRole("alert")).toContainText(
    "Could not clear the local store. The clear may be incomplete.",
  );
  await expect(page.locator("#memory")).toContainText("cap_del_01");
});

test("an older shell that returns no sweep report falls back to the generic wording", async ({
  page,
}) => {
  await openSettings(page, { cleared: false, failClear: false, legacyReport: true });
  await confirmDeleteAll(page);

  await expect(page.locator("#privacy").getByRole("status")).toContainText(
    "Local store cleared. Nothing left the machine at any point.",
  );
  await expect(page.locator("#memory")).toContainText("[deleted-capture]");
  await expect(page.locator("#memory")).not.toContainText("cap_del_01");
});

test("a sweep report with only capture ids counts them instead of falling back", async ({ page }) => {
  await openSettings(page, { cleared: false, failClear: false, captureIdsOnly: true });
  await confirmDeleteAll(page);

  await expect(page.locator("#privacy").getByRole("status")).toContainText(
    "Local store cleared — 2 captures · 1 note marked.",
  );
  await expect(page.locator("#privacy").getByRole("status")).toContainText(
    "Nothing left the machine at any point.",
  );
  await expect(page.locator("#memory")).toContainText("[deleted-capture]");
});

test("a sweep report without marked_memory falls back to the generic wording", async ({ page }) => {
  await openSettings(page, { cleared: false, failClear: false, missingMarkedMemory: true });
  await confirmDeleteAll(page);

  await expect(page.locator("#privacy").getByRole("status")).toContainText(
    "Local store cleared. Nothing left the machine at any point.",
  );
  await expect(page.locator("#memory")).toContainText("[deleted-capture]");
});

test("clearing from the Timeline also reports the swept refs", async ({ page }) => {
  await page.addInitScript(() => {
    const row = {
      capture_id: "cap_del_01",
      ts_ms: 1_758_211_353_000,
      scope: "region",
      app: "Preview",
      window_title: "A window",
      w_px: 800,
      h_px: 600,
      scale: 2,
      bytes: 120_000,
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "timeline_list") return [row];
        if (cmd === "capture_store_stats") return { count: 1, bytes: 120_000, oldest_ms: row.ts_ms };
        if (cmd === "capture_delete_all") {
          return { captures: { capture_ids: ["cap_del_01"], removed: 1 }, marked_memory: 1 };
        }
        return null;
      },
    };
  });
  await page.goto("/?view=timeline");
  await expect(page.getByText("cap_del_01", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Delete all captures…" }).click();
  await page.getByLabel("Confirmation").fill("DELETE");
  await page.getByRole("button", { name: "Delete all", exact: true }).click();

  await expect(page.getByRole("status")).toContainText("1 capture");
  await expect(page.getByRole("status")).toContainText("1 note marked");
  await expect(page.getByRole("status")).toContainText("Nothing left the machine at any point.");
});

test("a failed clear from the Timeline re-reads the store instead of leaving deleted rows on screen", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const row = {
      capture_id: "cap_del_01",
      ts_ms: 1_758_211_353_000,
      scope: "region",
      app: "Preview",
      window_title: "A window",
      w_px: 800,
      h_px: 600,
      scale: 2,
      bytes: 120_000,
    };
    let cleared = false;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "timeline_list") return cleared ? [] : [row];
        if (cmd === "capture_store_stats") {
          return cleared ? { count: 0, bytes: 0, oldest_ms: null } : { count: 1, bytes: 120_000, oldest_ms: row.ts_ms };
        }
        if (cmd === "capture_delete_all") {
          // clear_local_store deletes the captures before opening the memory
          // store, so a failed sweep leaves the rows gone while the command rejects.
          cleared = true;
          throw new Error("memory store unavailable");
        }
        return null;
      },
    };
  });
  await page.goto("/?view=timeline");
  await expect(page.getByText("cap_del_01", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Delete all captures…" }).click();
  await page.getByLabel("Confirmation").fill("DELETE");
  await page.getByRole("button", { name: "Delete all", exact: true }).click();

  await expect(page.getByRole("status")).toContainText("The clear may be incomplete.");
  await expect(page.getByText("cap_del_01", { exact: true })).toHaveCount(0);
});

test("a partially failed clear from Settings re-reads the Memory list", async ({ page }) => {
  await openSettings(page, { cleared: false, failClear: false, failAfterMark: true });
  const memory = page.locator("#memory");
  await expect(memory).toContainText("cap_del_01");

  await confirmDeleteAll(page);

  await expect(page.locator("#privacy").getByRole("alert")).toContainText(
    "The clear may be incomplete.",
  );
  await expect(memory).toContainText("[deleted-capture]");
  await expect(memory).not.toContainText("cap_del_01");
});

test("a failed Archive from the Memory list re-enables the control and keeps the note", async ({
  page,
}) => {
  await openSettings(page, { cleared: false, failClear: false, failArchive: true });
  const memory = page.locator("#memory");
  const archive = memory.getByRole("button", { name: "Archive" });
  await expect(archive).toBeEnabled();

  await archive.click();

  await expect(memory.getByRole("alert")).toContainText(
    "Could not archive that note. It is unchanged.",
  );
  await expect(archive).toBeEnabled();
  await expect(memory).toContainText("cap_del_01");
});

test("a failed single-capture delete says it may be incomplete and re-reads the store", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const row = {
      capture_id: "cap_del_01",
      ts_ms: 1_758_211_353_000,
      scope: "region",
      app: "Preview",
      window_title: "A window",
      w_px: 800,
      h_px: 600,
      scale: 2,
      bytes: 120_000,
    };
    const frame =
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsOtjLcvaygi+hcEKLNXzWgQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQELgu1vIE8fBGekwAAAABJRU5ErkJggg==";
    let deleted = false;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "timeline_list") return deleted ? [] : [row];
        if (cmd === "capture_store_stats") {
          return deleted
            ? { count: 0, bytes: 0, oldest_ms: null }
            : { count: 1, bytes: row.bytes, oldest_ms: row.ts_ms };
        }
        if (cmd === "capture_original") return frame;
        if (cmd === "capture_delete") {
          // capture_delete calls the internal forget_capture, which deletes
          // the capture before opening the memory store, so a failed sweep
          // leaves the row gone while the command rejects.
          deleted = true;
          throw new Error("memory store unavailable");
        }
        return null;
      },
    };
  });
  await page.goto("/?view=timeline");
  const card = page.locator('[data-capture-id="cap_del_01"]').first();
  await expect(card).toBeVisible();
  await card.click();

  const dialog = page.getByRole("dialog", { name: "A window" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Delete capture" }).click();
  const confirm = page.getByRole("dialog", { name: "Delete this capture?" });
  await confirm.getByLabel("Confirmation").fill("DELETE");
  await confirm.getByRole("button", { name: "Delete capture" }).click();

  await expect(page.getByRole("status")).toContainText("The delete may be incomplete.");
  await expect(page.getByText("cap_del_01", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("dialog", { name: "A window" })).toBeHidden();
});
