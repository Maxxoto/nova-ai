import { expect, test, type Page } from "@playwright/test";

/**
 * Local-store policy harness (PRD `set-the-store-policy`).
 *
 * The Settings window is a browser surface with no Rust behind it in this
 * harness, so the shell's answers are stubbed where it asks for them:
 * `window.__TAURI_INTERNALS__.invoke`. `get_settings` answers the profile the
 * shell would load and `capture_store_stats` the summary the Rust store would
 * compute, so the row under test is the shipping `SettingsWindow` showing the
 * numbers the shell would hand it. `plugin:event|listen` records the window's
 * Tauri event subscriptions and `window.__emitTauri` delivers them, so a test
 * drives the shell event the production window actually listens to. The page
 * is the production build `vite preview` serves.
 */

type Profile = { quota_gb?: number } & Record<string, unknown>;
type Stats = { count: number; bytes: number; oldest_ms: number | null };

const GIB = 1024 ** 3;

type Call = { cmd: string; args?: Record<string, unknown> };

type OpenOptions = { rejectSetSettings?: string; trimmedStats?: Stats };

/**
 * Serve `settings` and `stats` through the shell's invoke boundary, and keep
 * every call the window makes on `window.__calls` so a test can read back what
 * was written to `set_settings` — the write path R2 and R3 must go through.
 */
async function openSettings(
  page: Page,
  settings: Profile,
  stats: Stats,
  options: OpenOptions = {},
): Promise<void> {
  await page.addInitScript(
    ({
      settings,
      stats,
      options,
    }: {
      settings: Profile;
      stats: Stats;
      options: OpenOptions;
    }) => {
      const calls: Call[] = [];
      const listeners = new Map<string, number[]>();
      const callbacks = new Map<number, (ev: { payload: unknown }) => void>();
      const eventIds = new Map<number, { event: string; handler: number }>();
      let currentStats = stats;
      let currentSettings: Profile = { ...settings };
      let nextId = 1;
      (window as unknown as Record<string, unknown>).__calls = calls;
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          calls.push({ cmd, args });
          if (cmd === "plugin:event|listen") {
            const event = String(args?.event ?? "");
            const handler = Number(args?.handler ?? 0);
            listeners.set(event, [...(listeners.get(event) ?? []), handler]);
            const eventId = nextId++;
            eventIds.set(eventId, { event, handler });
            return eventId;
          }
          if (cmd === "plugin:event|unlisten") {
            const eventId = Number(args?.eventId ?? 0);
            const tracked = eventIds.get(eventId);
            if (tracked) {
              eventIds.delete(eventId);
              callbacks.delete(tracked.handler);
              const remaining = (listeners.get(tracked.event) ?? []).filter(
                (id) => id !== tracked.handler,
              );
              if (remaining.length === 0) listeners.delete(tracked.event);
              else listeners.set(tracked.event, remaining);
            }
            return null;
          }
          if (cmd === "set_settings" && options.rejectSetSettings) {
            throw options.rejectSetSettings;
          }
          if (cmd === "set_settings") {
            const next = (args?.settings ?? {}) as Profile;
            // Mirror `Settings::normalize`: a missing, non-finite or non-positive
            // cap falls back to 5 GiB, and the shell compares the byte value
            // `quota_bytes()` computes.
            const capBytes = (profile: Profile) => {
              const cap = profile.quota_gb;
              const gb = typeof cap === "number" && Number.isFinite(cap) && cap > 0 ? cap : 5;
              return Math.round(gb * 1024 ** 3);
            };
            const windowOf = (profile: Profile) => profile.retention_days ?? null;
            const capChanged = capBytes(next) !== capBytes(currentSettings);
            const windowChanged = windowOf(next) !== windowOf(currentSettings);
            currentSettings = { ...currentSettings, ...next };
            // The shipping shell trims the store inside `set_settings` only when
            // the policy changes; an unchanged save leaves the stats alone.
            if (options.trimmedStats && (capChanged || windowChanged)) {
              currentStats = options.trimmedStats;
            }
            return null;
          }
          if (cmd === "get_settings") return currentSettings;
          if (cmd === "capture_store_stats") return currentStats;
          if (cmd === "list_displays") {
            return [{ id: "1", name: "Built-in", width: 1512, height: 982, scale: 2, primary: true }];
          }
          if (cmd === "permissions_status") {
            return { screen_recording: true, microphone: "granted", accessibility: true };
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
    },
    { settings, stats, options },
  );
  await page.goto("/?view=settings");
}

/** The saved profiles the window wrote — one entry per `set_settings` call. */
async function settingsWrites(page: Page): Promise<Record<string, unknown>[]> {
  return await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as Call[])
      .filter((call) => call.cmd === "set_settings")
      .map((call) => (call.args?.settings ?? {}) as Record<string, unknown>),
  );
}

/** How many times the row has read the store size; a save must add one read. */
async function storeStatsReads(page: Page): Promise<number> {
  return await page.evaluate(() =>
    ((window as unknown as Record<string, unknown>).__calls as Call[]).filter(
      (call) => call.cmd === "capture_store_stats",
    ).length,
  );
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

test("persists the cap through set_settings", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, theme: "night", panel_open_as: "panel" },
    { count: 2, bytes: 2 * GIB, oldest_ms: null },
  );

  const cap = page.getByLabel("Storage cap in GB");
  await expect(cap).toHaveValue("5");
  await cap.fill("0.5");
  await page.getByRole("button", { name: "Save cap" }).click();

  // R2: the whole profile goes over IPC, so fields this row never renders survive.
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  const [saved] = await settingsWrites(page);
  expect(saved.quota_gb).toBe(0.5);
  expect(saved.theme).toBe("night");
  expect(saved.panel_open_as).toBe("panel");

  // The row shows the saved cap beside the bytes, unrounded.
  await expect(localStoreHelp(page)).toContainText("of 512.0 MB across 2 captures · encrypted at rest.");
  await expect(cap).toHaveValue("0.5");
});

test("refuses the caps normalize rewrites", async ({ page }) => {
  await openSettings(page, { quota_gb: 5 }, { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null });

  const cap = page.getByLabel("Storage cap in GB");
  const refusal = page.locator("#privacy [role='alert']");
  const save = page.getByRole("button", { name: "Save cap" });

  // R2: exactly what `settings.rs`'s `normalize` rewrites is refused, and the
  // saved cap is left alone — nothing is written for any of the four.
  for (const bad of ["0", "-2", "NaN", "Infinity"]) {
    await cap.fill(bad);
    await save.click();
    await expect(refusal).toBeVisible();
    await expect(refusal).toContainText("above 0 GB");
    expect(await settingsWrites(page)).toHaveLength(0);
    await expect(localStoreHelp(page)).toContainText("of 5.0 GB");
  }

  // A positive finite value is kept as typed, not rounded up or replaced.
  await cap.fill("0.5");
  await save.click();
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  expect((await settingsWrites(page))[0].quota_gb).toBe(0.5);
  await expect(refusal).toHaveCount(0);
  await expect(localStoreHelp(page)).toContainText("of 512.0 MB");
});

test("refuses a cap the store cannot hold", async ({ page }) => {
  await openSettings(page, { quota_gb: 5 }, { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null });

  const cap = page.getByLabel("Storage cap in GB");
  const refusal = page.locator("#privacy [role='alert']");
  const save = page.getByRole("button", { name: "Save cap" });

  // R2, review finding 3: `quota_bytes()` casts `quota_gb * GIB` to a `u64`
  // (`settings.rs:357`), which saturates at `u64::MAX`. A cap above that is
  // stored as typed and trimmed to a different number — and renders as
  // `Infinity TB` — so it is refused instead of saved.
  await cap.fill("1e300");
  await save.click();
  await expect(refusal).toBeVisible();
  await expect(refusal).toContainText("up to 17179869184 GB");
  expect(await settingsWrites(page)).toHaveLength(0);
  await expect(localStoreHelp(page)).toContainText("of 5.0 GB");

  // The largest value the store reads back exactly is still accepted.
  await cap.fill(String(2 ** 34));
  await save.click();
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  expect((await settingsWrites(page))[0].quota_gb).toBe(2 ** 34);
  await expect(refusal).toHaveCount(0);
  // The accepted boundary renders as a finite size line, not `Infinity TB`.
  await expect(localStoreHelp(page)).toContainText("of 16777216.0 TB");
});

test("clamps a hand-edited cap to what the store can hold", async ({ page }) => {
  await openSettings(page, { quota_gb: 1e300 }, { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null });

  // A cap larger than `MAX_QUOTA_GB` in settings.json is clamped on load to the
  // ceiling `quota_bytes()` saturates at, so the row names what the store trims to.
  await expect(page.getByLabel("Storage cap in GB")).toHaveValue(String(2 ** 34));
  await expect(localStoreHelp(page)).toContainText("of 16777216.0 TB");
});

test("persists the window through set_settings", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, theme: "night", panel_open_as: "panel" },
    { count: 2, bytes: 2 * GIB, oldest_ms: null },
  );

  const window = page.getByLabel("Keep captures");
  // A profile that carries no `retention_days` keeps everything, the same way
  // the shell's `Option<u32>` reads an absent key.
  await expect(window).toHaveValue("forever");

  await window.selectOption("30");

  // R3: the whole profile goes over IPC, and the picked window is the value
  // saved — not the one the row displayed before.
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  const [saved] = await settingsWrites(page);
  expect(saved.retention_days).toBe(30);
  expect(saved.theme).toBe("night");
  expect(saved.panel_open_as).toBe("panel");
  await expect(window).toHaveValue("30");

  // Forever is `null` over IPC, which `settings.rs` stores as the key's absence.
  await window.selectOption("forever");
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(2);
  const writes = await settingsWrites(page);
  expect(writes[1].retention_days).toBe(null);
  await expect(window).toHaveValue("forever");
});

test("shows a window outside the list", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, retention_days: 14 },
    { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null },
  );

  const window = page.getByLabel("Keep captures");
  // R3: a hand-edited window renders as its own day count and is offered as a
  // choice, so the row neither hides it nor snaps it to a listed one.
  await expect(window).toHaveValue("14");
  expect(await window.locator("option").allTextContents()).toEqual([
    "Forever",
    "7 days",
    "14 days",
    "30 days",
    "90 days",
  ]);

  // Replacing it with a listed window drops the out-of-list entry: the row
  // shows the window the person picked, and nothing else.
  await window.selectOption("90");
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  expect((await settingsWrites(page))[0].retention_days).toBe(90);
  expect(await window.locator("option").allTextContents()).toEqual([
    "Forever",
    "7 days",
    "30 days",
    "90 days",
  ]);
});

test("shows the zero window without offering it", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, retention_days: 0 },
    { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null },
  );

  const window = page.getByLabel("Keep captures");
  // R3: a stored `0` is what the trim reads — the cutoff is `now` — so the row
  // shows it and lets it be replaced, but never lists it as a new choice.
  await expect(window).toHaveValue("0");
  const zero = window.locator('option[value="0"]');
  await expect(zero).toHaveText("0 days");
  await expect(zero).toHaveAttribute("disabled", "");

  await window.selectOption("7");
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  expect((await settingsWrites(page))[0].retention_days).toBe(7);
  await expect(window.locator('option[value="0"]')).toHaveCount(0);
});

test("rolls back the cap and window when the shell refuses the write", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, retention_days: null },
    { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null },
    { rejectSetSettings: "settings.json is read-only" },
  );

  const cap = page.getByLabel("Storage cap in GB");
  const window = page.getByLabel("Keep captures");
  const refusal = page.locator("#privacy [role='alert']");

  // A refused cap write restores the saved cap and says why, instead of
  // showing a ceiling the store never received.
  await cap.fill("0.5");
  await page.getByRole("button", { name: "Save cap" }).click();
  await expect(refusal).toContainText("Couldn't save the storage cap");
  await expect(refusal).toContainText("settings.json is read-only");
  await expect(cap).toHaveValue("5");
  await expect(localStoreHelp(page)).toContainText("of 5.0 GB");

  // The Keep captures window rolls back the same way when its write fails.
  await window.selectOption("30");
  await expect(refusal).toContainText("Couldn't save the Keep captures window");
  await expect(window).toHaveValue("forever");
  expect(await settingsWrites(page)).toHaveLength(2);
});

test("keeps the saved policy when overlapping writes are refused", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, retention_days: null },
    { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null },
  );

  // Hold both policy writes open so a second pick lands before the first is
  // refused — a quick second choice on a slow or read-only settings.json.
  await page.evaluate(() => {
    const internals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ as {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
    const original = internals.invoke;
    const pending: Array<(reason: string) => void> = [];
    (window as unknown as Record<string, unknown>).__pendingSetSettings = pending;
    internals.invoke = (cmd, args) => {
      if (cmd === "set_settings") {
        ((window as unknown as Record<string, unknown>).__calls as Call[]).push({ cmd, args });
        return new Promise((_resolve, reject) => pending.push(reject));
      }
      return original(cmd, args);
    };
  });

  const windowSelect = page.getByLabel("Keep captures");
  const refusal = page.locator("#privacy [role='alert']");
  await windowSelect.selectOption("7");
  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          (
            (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<
              (reason: string) => void
            >
          ).length,
      ),
    )
    .toBe(1);
  await windowSelect.selectOption("30");
  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          (
            (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<
              (reason: string) => void
            >
          ).length,
      ),
    )
    .toBe(2);

  await page.evaluate(() => {
    const pending = (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<
      (reason: string) => void
    >;
    for (const reject of pending) reject("settings.json is read-only");
  });

  await expect(refusal).toContainText("Couldn't save the Keep captures window");
  // Neither failed write reached the store, so the row must show what the shell
  // still holds — Forever — not the first refused pick.
  await expect(windowSelect).toHaveValue("forever");
  expect(await settingsWrites(page)).toHaveLength(2);
});

test("keeps a shell-reported policy when an earlier write resolves late", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5, retention_days: 7 },
    { count: 1, bytes: 512 * 1024 ** 2, oldest_ms: null },
  );

  // Park the retention write so the shell's newer `settings:changed` lands
  // before its invoke resolves.
  await page.evaluate(() => {
    const internals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ as {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
    const original = internals.invoke;
    const pending: Array<{ resolve: (value: unknown) => void; reject: (reason: string) => void }> =
      [];
    (window as unknown as Record<string, unknown>).__pendingSetSettings = pending;
    internals.invoke = (cmd, args) => {
      if (cmd === "set_settings") {
        ((window as unknown as Record<string, unknown>).__calls as Call[]).push({ cmd, args });
        return new Promise((resolve, reject) => pending.push({ resolve, reject }));
      }
      return original(cmd, args);
    };
  });

  const windowSelect = page.getByLabel("Keep captures");
  await windowSelect.selectOption("30");
  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          (
            (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<unknown>
          ).length,
      ),
    )
    .toBe(1);

  // The shell reports a newer policy: another change lowered the cap to 2 GB
  // while the 30-day write was still in flight. The event carries the profile
  // the shell holds now.
  await page.evaluate(() => {
    const emit = (window as unknown as Record<string, unknown>).__emitTauri as (
      event: string,
      payload?: unknown,
    ) => void;
    emit("settings:changed", { quota_gb: 2, retention_days: 30 });
  });
  const cap = page.getByLabel("Storage cap in GB");
  await expect(cap).toHaveValue("2");

  // The parked write resolves confirming retention 30; its start snapshot still
  // carried the stale 5 GB cap. A refused cap write must roll back to the 2 GB
  // the shell reported, not to that snapshot's 5 GB.
  await page.evaluate(() => {
    const pending = (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<{
      resolve: (value: unknown) => void;
    }>;
    pending[0].resolve(null);
  });

  const refusal = page.locator("#privacy [role='alert']");
  await cap.fill("3");
  await page.getByRole("button", { name: "Save cap" }).click();
  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          (
            (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<unknown>
          ).length,
      ),
    )
    .toBe(2);
  await page.evaluate(() => {
    const pending = (window as unknown as Record<string, unknown>).__pendingSetSettings as Array<{
      reject: (reason: string) => void;
    }>;
    pending[1].reject("settings.json is read-only");
  });

  await expect(refusal).toContainText("Couldn't save the storage cap");
  await expect(cap).toHaveValue("2");
});

test("re-reads the store size when the window regains focus", async ({ page }) => {
  await openSettings(page, { quota_gb: 5 }, { count: 2, bytes: 2 * GIB, oldest_ms: null });
  await expect(localStoreHelp(page)).toContainText(
    "2.0 GB of 5.0 GB across 2 captures · encrypted at rest.",
  );

  // Tauri emits `tauri://focus` from WindowEvent::Focused, so this is the event
  // that fires even when a title-bar click never hands the webview DOM focus.
  await expect
    .poll(async () =>
      page.evaluate(() =>
        ((window as unknown as Record<string, unknown>).__calls as Call[]).some(
          (call) => call.cmd === "plugin:event|listen" && call.args?.event === "tauri://focus",
        ),
      ),
    )
    .toBe(true);

  // A capture lands and the trim takes the older one while Settings sits in the
  // background: the shell's next `capture_store_stats` answers the shrunken
  // store. The row must re-read it on focus instead of keeping the old lie.
  await page.evaluate(() => {
    const internals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ as {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
    const original = internals.invoke;
    internals.invoke = async (cmd, args) =>
      cmd === "capture_store_stats"
        ? // Runs in the page, where the Node-side GIB is not in scope.
          { count: 1, bytes: 1024 ** 3, oldest_ms: null }
        : original(cmd, args);
  });
  await page.evaluate(() => {
    const emit = (window as unknown as Record<string, unknown>).__emitTauri as (
      event: string,
      payload?: unknown,
    ) => void;
    emit("tauri://focus");
  });

  await expect(localStoreHelp(page)).toContainText(
    "1.0 GB of 5.0 GB across 1 capture · encrypted at rest.",
  );
});

test("trims and re-reads the store when the cap is saved", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5 },
    { count: 2, bytes: 2 * GIB, oldest_ms: null },
    { trimmedStats: { count: 1, bytes: GIB, oldest_ms: null } },
  );
  await expect(localStoreHelp(page)).toContainText(
    "2.0 GB of 5.0 GB across 2 captures · encrypted at rest.",
  );

  // Saving a tighter cap trims the store in the shell; the row must re-read
  // the store once the write resolves instead of keeping the old count.
  await page.getByLabel("Storage cap in GB").fill("1");
  await page.getByRole("button", { name: "Save cap" }).click();

  await expect(localStoreHelp(page)).toContainText(
    "1.0 GB of 1.0 GB across 1 capture · encrypted at rest.",
  );
});

test("saves an unchanged cap without inventing a trim", async ({ page }) => {
  await openSettings(
    page,
    { quota_gb: 5 },
    { count: 2, bytes: 2 * GIB, oldest_ms: null },
    { trimmedStats: { count: 1, bytes: GIB, oldest_ms: null } },
  );
  await expect(localStoreHelp(page)).toContainText("2.0 GB of 5.0 GB across 2 captures");
  const readsBefore = await storeStatsReads(page);

  await page.getByRole("button", { name: "Save cap" }).click();
  await expect.poll(async () => (await settingsWrites(page)).length).toBe(1);
  await expect.poll(async () => await storeStatsReads(page)).toBe(readsBefore + 1);
  await expect(localStoreHelp(page)).toContainText(
    "2.0 GB of 5.0 GB across 2 captures · encrypted at rest.",
  );
});
