import { expect, test } from "@playwright/test";

/**
 * Refinement gate for the meeting stop path: the panel's banner must advertise
 * the dismiss shortcut the shell actually registered, not the default ⌥⇧D when
 * the user rebound it in Settings (RFC-0011).
 */
test("the panel banner names the configured dismiss shortcut", async ({ page }) => {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    let nextCallback = 1;
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    scope.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { event: string; payload: unknown }) => void) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return Promise.resolve(handler);
        }
        if (cmd === "get_settings") {
          return Promise.resolve({
            offline: true,
            ptt_hotkey: "F8",
            dismiss_hotkey: "Alt+Shift+M",
          });
        }
        if (cmd === "meeting_indicator") {
          return Promise.resolve({
            active: true,
            id: "meeting-1",
            title: "Meet with Andi",
            rule: "Google Meet",
            started_ms: Date.now() - 60_000,
            ended_ms: null,
            transcript_chunks: 0,
            label: "Recording — Meet with Andi",
            sources: "Microphone + call audio",
            shortcut: "Alt+Shift+M",
          });
        }
        return Promise.resolve(null);
      },
    };
  });

  await page.goto("/?view=panel");
  const stop = page.getByRole("button", { name: /Stop recording/ });
  await expect(stop).toBeVisible();
  await expect(stop).toHaveAttribute("aria-label", "Stop recording · ⌥⇧M");
});
