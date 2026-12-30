import { expect, test, type Page } from "@playwright/test";

/**
 * A live-context answer states where it came from once.
 *
 * The sidecar opens such an answer with its provenance (`Live context:
 * Terminal — "make test", last 14 s.`, R2 of `docs/prd/live-companion.md`) and
 * keeps the citation ids the guard validated (`[mem_01J8…]`, R1 of
 * `docs/prd/keep-tool-found-citations.md`). Both are the answer's, not the
 * panel's: the panel already shows the window and the span in its context row
 * (R6), so printing the line again one row below it — and the bracketed id
 * mid-sentence — is the same fact twice and a log line in the prose.
 *
 * The browser has no shell: this spec stands in at the two boundaries the shell
 * owns — the invoke command boundary and `panel:complete` — and reads what the
 * production build draws.
 */

type StubCall = { cmd: string; args?: Record<string, unknown> };

const ROW = "Terminal — last 14 s";
const ANSWER =
  'Live context: Terminal — "make test", last 14 s.\n\n' +
  "The build failed because **cargo test** was never run [mem_01J8ZF5Q2W9R3T4A].";

async function openPanelAsShell(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const scope = window as unknown as Record<string, unknown>;
    const calls: StubCall[] = [];
    const callbacks = new Map<number, (ev: { event: string; payload: unknown }) => void>();
    const listeners = new Map<string, number[]>();
    let nextCallback = 1;

    scope.__CALLS__ = calls;
    scope.__LISTENERS__ = listeners;
    scope.__EMIT__ = (event: string, payload: unknown) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, payload });
    };

    scope.__TAURI_INTERNALS__ = {
      transformCallback: (cb: (ev: { event: string; payload: unknown }) => void) => {
        const id = nextCallback;
        nextCallback += 1;
        callbacks.set(id, cb);
        return id;
      },
      invoke: (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          const event = String(args?.event ?? "");
          const handler = Number(args?.handler ?? 0);
          listeners.set(event, [...(listeners.get(event) ?? []), handler]);
          return Promise.resolve(handler);
        }
        return Promise.resolve(null);
      },
    };
  });
  await page.goto("/?view=panel");
}

async function completeWithLiveAnswer(page: Page): Promise<void> {
  // `panel:complete` is subscribed from an effect after mount; emitting before
  // that is a message with no listener.
  await page.waitForFunction(() => {
    const listeners = (window as unknown as Record<string, unknown>).__LISTENERS__ as
      | Map<string, number[]>
      | undefined;
    return (listeners?.get("panel:complete") ?? []).length > 0;
  });
  await page.evaluate(
    ({ answer, row }) => {
      const emit = (window as unknown as Record<string, unknown>).__EMIT__ as (
        event: string,
        payload: unknown,
      ) => void;
      emit("panel:complete", {
        answer,
        live_source: { window: "Terminal", seconds: 14, refs: [], context_row: row },
      });
    },
    { answer: ANSWER, row: ROW },
  );
}

test("the panel states a live answer's source once, in the row, not in the prose", async ({
  page,
}) => {
  await openPanelAsShell(page);
  await expect(page.locator(".panel-surface")).toBeVisible();
  await completeWithLiveAnswer(page);

  // The row is where the window and the span are said.
  await expect(page.getByText(ROW, { exact: true })).toBeVisible();
  // The body is the answer: no second copy of the provenance line.
  await expect(page.getByText(/^Live context:/)).toHaveCount(0);
  await expect(page.getByText(/The build failed because/)).toBeVisible();

  // The citation id is kept, as a chip rather than as brackets in the sentence.
  await expect(page.locator("p", { hasText: "[mem_" })).toHaveCount(0);
  const chip = page.getByTitle("mem_01J8ZF5Q2W9R3T4A");
  await expect(chip).toBeVisible();
  await expect(chip).toHaveText("mem · 01J8Z");

  // Bold survives, so the prose is still the answer the sidecar wrote.
  await expect(page.locator("strong", { hasText: "cargo test" })).toBeVisible();
});
