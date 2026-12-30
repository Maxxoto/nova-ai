import { expect, test } from "@playwright/test";

type Call = { cmd: string; args?: Record<string, unknown> };

/**
 * R1 of `configure-the-brain-sidecar`: Settings → Models' Brain section shows
 * the saved command and arguments, saves through the validated shell command,
 * adopts the returned profile, and restores the saved values with the shell's
 * refusal sentence when the save is refused. Changing an unrelated control
 * keeps the saved sidecar config intact.
 */
test("the Brain section saves or refuses the sidecar command", async ({ page }) => {
  await page.addInitScript(() => {
    type State = Record<string, unknown>;
    const load = (): State => {
      const stored = window.localStorage.getItem("sidecar-settings-state");
      if (stored) return JSON.parse(stored) as State;
      return {
        offline: true,
        launch_at_login: false,
        theme: "dawn",
        panel_open_as: "mini",
        quota_gb: 5,
        retention_days: null,
        sidecar_command: "python3",
        sidecar_args: ["-m", "app.interfaces.sidecar"],
      };
    };
    let state = load();
    const calls: Call[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "get_settings") {
          return { ...state, sidecar_args: [...(state.sidecar_args as string[])] };
        }
        if (cmd === "set_sidecar_config") {
          const command = String(args?.command ?? "");
          const argv = (args?.args ?? []) as string[];
          if (command.startsWith("/missing")) {
            throw `sidecar command does not exist: ${command}`;
          }
          if (!command) {
            throw "sidecar command is empty — enter the Python executable, for example /path/.venv/bin/python";
          }
          state = { ...state, sidecar_command: command, sidecar_args: argv };
          window.localStorage.setItem("sidecar-settings-state", JSON.stringify(state));
          return { ...state, sidecar_args: [...argv] };
        }
        if (cmd === "set_settings") {
          const next = (args?.settings ?? {}) as Record<string, unknown>;
          state = { ...state, ...next };
          window.localStorage.setItem("sidecar-settings-state", JSON.stringify(state));
          return { ...state };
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

  const brain = page.getByRole("group", { name: "Brain" });
  await expect(brain).toBeVisible();
  const command = page.getByLabel("Sidecar command");
  const args = page.getByLabel("Sidecar arguments");
  await expect(command).toHaveValue("python3");
  await expect(args).toHaveValue("-m app.interfaces.sidecar");

  await expect(brain).toContainText("GUI PATH");
  await expect(brain).toContainText("may differ from");
  await expect(brain).toContainText("absolute");
  await expect(brain).toContainText("~ is not expanded");
  await expect(brain).toContainText("whitespace-separated");
  await expect(brain).toContainText("without quoting");

  await command.fill("  /opt/brain/.venv/bin/python  ");
  await args.fill("  -m   app.interfaces.sidecar   --debug  ");
  await page.getByRole("button", { name: "Save brain" }).click();

  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          ((window as unknown as Record<string, unknown>).__calls as Call[]).filter(
            (call) => call.cmd === "set_sidecar_config",
          ).length,
      ),
    )
    .toBe(1);

  const firstPayload = await page.evaluate(() => {
    const calls = (window as unknown as Record<string, unknown>).__calls as Call[];
    return calls.find((call) => call.cmd === "set_sidecar_config")?.args ?? null;
  });
  expect(firstPayload).toEqual({
    command: "/opt/brain/.venv/bin/python",
    args: ["-m", "app.interfaces.sidecar", "--debug"],
  });
  await expect(command).toHaveValue("/opt/brain/.venv/bin/python");
  await expect(args).toHaveValue("-m app.interfaces.sidecar --debug");
  await expect(brain.getByRole("status")).toHaveText(
    "Saved the brain sidecar command and arguments.",
  );

  await page.reload();
  await expect(page.getByLabel("Sidecar command")).toHaveValue("/opt/brain/.venv/bin/python");
  await expect(page.getByLabel("Sidecar arguments")).toHaveValue("-m app.interfaces.sidecar --debug");

  await page.getByLabel("Sidecar command").fill("/missing/python");
  await page.getByLabel("Sidecar arguments").fill("-m   wrong");
  await page.getByRole("button", { name: "Save brain" }).click();
  await expect(page.getByRole("group", { name: "Brain" }).getByRole("alert")).toHaveText(
    "sidecar command does not exist: /missing/python",
  );
  await expect(page.getByLabel("Sidecar command")).toHaveValue("/opt/brain/.venv/bin/python");
  await expect(page.getByLabel("Sidecar arguments")).toHaveValue("-m app.interfaces.sidecar --debug");

  await page.getByRole("switch", { name: "Launch at login" }).click();
  await expect
    .poll(async () =>
      page.evaluate(
        () =>
          ((window as unknown as Record<string, unknown>).__calls as Call[]).filter(
            (call) => call.cmd === "set_settings",
          ).length,
      ),
    )
    .toBeGreaterThan(0);

  const settingsWrites = await page.evaluate(() => {
    const calls = (window as unknown as Record<string, unknown>).__calls as Call[];
    return calls
      .filter((call) => call.cmd === "set_settings")
      .map((call) => (call.args?.settings ?? {}) as Record<string, unknown>);
  });
  const lastSettings = settingsWrites[settingsWrites.length - 1];
  expect(lastSettings.sidecar_command).toBe("/opt/brain/.venv/bin/python");
  expect(lastSettings.sidecar_args).toEqual(["-m", "app.interfaces.sidecar", "--debug"]);
  await expect(page.getByLabel("Sidecar command")).toHaveValue("/opt/brain/.venv/bin/python");
  await expect(page.getByLabel("Sidecar arguments")).toHaveValue("-m app.interfaces.sidecar --debug");
});


test("the Brain section warns when a saved argument contains whitespace", async ({ page }) => {
  await page.addInitScript(() => {
    const state = {
      offline: true,
      launch_at_login: false,
      theme: "dawn",
      panel_open_as: "mini",
      quota_gb: 5,
      retention_days: null,
      sidecar_command: "/opt/brain/.venv/bin/python",
      sidecar_args: ["-m", "app.interfaces.sidecar", "/Users/me/My Folder"],
    };
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => {
        if (cmd === "get_settings") {
          return { ...state, sidecar_args: [...state.sidecar_args] };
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
  const brain = page.getByRole("group", { name: "Brain" });
  await expect(brain).toBeVisible();
  await expect(brain).toContainText("contains whitespace");
  await expect(brain).toContainText("Saving splits arguments on whitespace");
});
