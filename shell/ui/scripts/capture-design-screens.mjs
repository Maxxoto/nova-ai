#!/usr/bin/env node
/**
 * Capture a PRD's evidence image from the shipping UI.
 *
 *   pnpm --dir shell/ui dev                                    # one process
 *   node shell/ui/scripts/capture-design-screens.mjs \
 *     --only meeting --out docs/evidence/2026-12-10/meeting-secretary
 *
 * `LOOP.md` *Visual evidence* is the rule this serves: a requirement the user
 * can see is proven by the image, not by a sentence about one. The pages are the
 * real Vite build — the same components the shell loads — driven through the
 * dev-QA query parameters `App.tsx` already reads (`?view=`, `?state=`,
 * `?meeting=`, `?vault=`). Nothing here is a mock of the UI.
 *
 * Groups (`--only`), one file each:
 *   meeting → ui-meeting-indicator.png — the panel recording a call in the dawn
 *             theme and in the night theme, beside the Settings row that picks
 *             the Obsidian vault (`docs/prd/meeting-secretary.md`, R9).
 *   notice  → ui-meeting-notice.png — the meeting prompt and the running
 *             indicator, each in the dawn theme and in the night theme
 *             (`docs/prd/notice-a-meeting.md`, R7).
 *
 * The tiles are composed into one PNG with `@resvg/resvg-js` (already a dev
 * dependency) so the PRD embeds a single image, and the panel's clock is frozen
 * at a fixed instant so the capture does not race the wall clock.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

import { Resvg } from "@resvg/resvg-js";
import { chromium } from "@playwright/test";

const PANEL_SIZE = { width: 480, height: 640 };
const SETTINGS_SIZE = { width: 980, height: 900 };
const BACKGROUND = "#e8e2d6";
const PAD = 28;
const GAP = 22;

/** A fixed meeting clock: started 14 min 5 s before the shot is taken. */
const MEETING_STARTED_MS = 1_767_000_000_000;
const MEETING_AT_MS = MEETING_STARTED_MS + (14 * 60 + 5) * 1000;

/* The notice windows are sized to their card and their pill — `PROMPT_W`/`PROMPT_H`
   and `INDICATOR_W`/`INDICATOR_H` in `shell/src-tauri/src/meeting_notice.rs` — so the
   shot's viewport is the window the shell would raise, not a wider one that would
   leave the card stretched. */
const PROMPT_SIZE = { width: 340, height: 148 };
const PILL_SIZE = { width: 320, height: 52 };
const PROMPT_TITLE = "Meet with Andi";
const PROMPT_RULE = "Google Meet";

function parseArgs(argv) {
  const args = { only: null, out: null, baseUrl: "http://localhost:5173" };
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i];
    const next = argv[i + 1];
    if (flag === "--only") args.only = next;
    else if (flag === "--out") args.out = next;
    else if (flag === "--base-url") args.baseUrl = next;
    else if (flag === "--help" || flag === "-h") {
      process.stdout.write("usage: capture-design-screens.mjs --only <group> --out <dir> [--base-url <url>]\n");
      process.exit(0);
    } else {
      process.stderr.write(`capture: unknown argument '${flag}'\n`);
      process.exit(2);
    }
    i += 1;
  }
  if (!args.only || !args.out) {
    process.stderr.write("capture: --only <group> and --out <dir> are required\n");
    process.exit(2);
  }
  return args;
}

function url(base, query) {
  return `${base.replace(/\/$/, "")}/?${new URLSearchParams(query).toString()}`;
}

/** One element of one page, at 2x, with the dev-QA selection applied. */
async function shot(browser, { baseUrl, query, selector, colorScheme, size, transparent = false }) {
  const page = await browser.newPage({
    viewport: size,
    deviceScaleFactor: 2,
    colorScheme,
    reducedMotion: "reduce",
  });
  try {
    const response = await page.goto(url(baseUrl, query), { waitUntil: "networkidle" });
    if (!response || !response.ok()) {
      throw new Error(`capture: ${page.url()} answered ${response ? response.status() : "nothing"}`);
    }
    const target = page.locator(selector).first();
    await target.waitFor({ state: "visible", timeout: 15_000 });
    /* The panel rises in over 200 ms and the fonts settle after it; a shot taken
       before that is a blur, not the UI. */
    await page.waitForTimeout(400);
    /* The notice windows paint no page of their own — in the app they are
       transparent windows over the desktop. Without `omitBackground` a dark
       shot keeps the browser's own dark canvas and the tile arrives as a black
       rectangle instead of the card the user would see. */
    return await target.screenshot({ omitBackground: transparent });
  } finally {
    await page.close();
  }
}

function base64(png) {
  return png.toString("base64");
}

/** Stack the tiles into one image: the panels side by side, the row beneath. */
function compose({ top, bottom }) {
  return composeRows(bottom ? [top, [bottom]] : [top]);
}

/** One image from rows of tiles: each row side by side, rows centred and stacked. */
function composeRows(rows) {
  const rowWidths = rows.map((row) =>
    row.reduce((sum, png, index) => sum + readWidth(png) + (index === 0 ? 0 : GAP), 0),
  );
  const rowHeights = rows.map((row) => Math.max(...row.map(readHeight)));
  const contentWidth = Math.max(...rowWidths);
  const width = contentWidth + PAD * 2;
  const height = PAD * 2 + rowHeights.reduce((sum, row) => sum + row, 0) + GAP * (rows.length - 1);

  const images = [];
  let y = PAD;
  rows.forEach((row, index) => {
    let x = PAD + Math.round((contentWidth - rowWidths[index]) / 2);
    for (const png of row) {
      images.push({
        png,
        x,
        y: y + Math.round((rowHeights[index] - readHeight(png)) / 2),
        w: readWidth(png),
        h: readHeight(png),
      });
      x += readWidth(png) + GAP;
    }
    y += rowHeights[index] + GAP;
  });

  const tiles = images
    .map(
      (tile) =>
        `<image x="${tile.x}" y="${tile.y}" width="${tile.w}" height="${tile.h}" ` +
        `href="data:image/png;base64,${base64(tile.png)}"/>`,
    )
    .join("\n  ");
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" ` +
    `viewBox="0 0 ${width} ${height}">\n  ` +
    `<rect width="${width}" height="${height}" fill="${BACKGROUND}"/>\n  ${tiles}\n</svg>`;

  return new Resvg(svg, { fitTo: { mode: "original" } }).render().asPng();
}

/** PNG width/height, read from the IHDR chunk — no image library needed. */
function readWidth(png) {
  return png.readUInt32BE(16);
}

function readHeight(png) {
  return png.readUInt32BE(20);
}

const GROUPS = {
  async meeting(browser, baseUrl) {
    /* The theme is the page's own `prefers-color-scheme` branch — the same one
       a person's Mac drives — so the night tile needs no query parameter. */
    const panelQuery = {
      view: "panel",
      state: "idle",
      meeting: "Meet with Andi",
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    };

    const dawn = await shot(browser, {
      baseUrl,
      query: panelQuery,
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    const night = await shot(browser, {
      baseUrl,
      query: panelQuery,
      selector: ".panel-surface",
      colorScheme: "dark",
      size: PANEL_SIZE,
    });
    const vault = await shot(browser, {
      baseUrl,
      query: {
        view: "settings",
        vault: "/Users/maxxoto/Documents/Obsidian/Notes",
      },
      selector: "#notes",
      colorScheme: "light",
      size: SETTINGS_SIZE,
    });

    return [{ name: "ui-meeting-indicator.png", png: compose({ top: [dawn, night], bottom: vault }) }];
  },

  /** The band's sources (R5 of `docs/prd/capture-system-audio.md`): the meeting
   *  that hears both sides of the call, and the same meeting with the tap
   *  refused — no Screen Recording grant, so only the microphone is heard. */
  async "system-audio"(browser, baseUrl) {
    const panel = (sources) => ({
      view: "panel",
      state: "idle",
      meeting: "Meet with Andi",
      meeting_sources: sources,
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    });

    const both = await shot(browser, {
      baseUrl,
      query: panel("both"),
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    const microphoneOnly = await shot(browser, {
      baseUrl,
      query: panel("mic"),
      selector: ".panel-surface",
      colorScheme: "light",
      size: PANEL_SIZE,
    });
    return [
      { name: "ui-meeting-system-audio.png", png: compose({ top: [both] }) },
      { name: "ui-meeting-microphone-only.png", png: compose({ top: [microphoneOnly] }) },
    ];
  },

  async notice(browser, baseUrl) {
    /* The prompt the shell raises on a match, and the pill a running meeting
       keeps on screen. Both come from the shell in the app; the query only
       supplies what the window would read, through `App.tsx`'s own dev-QA
       parameters, so the shot is the shipping component and not a mock. */
    const promptQuery = { view: "meeting-prompt", title: PROMPT_TITLE, rule: PROMPT_RULE };
    const pillQuery = {
      view: "meeting-indicator",
      title: PROMPT_TITLE,
      meeting_started: String(MEETING_STARTED_MS),
      meeting_at: String(MEETING_AT_MS),
    };

    const prompt = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query: promptQuery,
        selector: ".meeting-prompt-shell",
        colorScheme,
        size: PROMPT_SIZE,
        transparent: true,
      });
    const pill = (colorScheme) =>
      shot(browser, {
        baseUrl,
        query: pillQuery,
        selector: ".meeting-indicator-shell",
        colorScheme,
        size: PILL_SIZE,
        transparent: true,
      });

    const [promptDawn, pillDawn, promptNight, pillNight] = await Promise.all([
      prompt("light"),
      pill("light"),
      prompt("dark"),
      pill("dark"),
    ]);

    /* The dawn row above the night row: the same two windows, so a reviewer
       reads the offer and the running state in the theme their Mac picks. */
    return [
      { name: "ui-meeting-notice.png", png: composeRows([[promptDawn, pillDawn], [promptNight, pillNight]]) },
    ];
  },
};

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const group = GROUPS[args.only];
  if (!group) {
    process.stderr.write(`capture: no group named '${args.only}' (have: ${Object.keys(GROUPS).join(", ")})\n`);
    process.exit(2);
  }

  const out = resolve(args.out);
  mkdirSync(out, { recursive: true });

  const browser = await chromium.launch();
  try {
    const files = await group(browser, args.baseUrl);
    for (const file of files) {
      const path = resolve(out, file.name);
      writeFileSync(path, file.png);
      process.stdout.write(`${path} (${readWidth(file.png)}x${readHeight(file.png)})\n`);
    }
  } finally {
    await browser.close();
  }
}

await main();
