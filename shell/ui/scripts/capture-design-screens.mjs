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
async function shot(browser, { baseUrl, query, selector, colorScheme, size }) {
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
    return await target.screenshot();
  } finally {
    await page.close();
  }
}

function base64(png) {
  return png.toString("base64");
}

/** Stack the tiles into one image: the panels side by side, the row beneath. */
function compose({ top, bottom }) {
  const topWidth = top.reduce((sum, png, index) => sum + readWidth(png) + (index === 0 ? 0 : GAP), 0);
  const topHeight = Math.max(...top.map(readHeight));
  const bottomWidth = bottom ? readWidth(bottom) : 0;
  const bottomHeight = bottom ? readHeight(bottom) : 0;
  const contentWidth = Math.max(topWidth, bottomWidth);
  const width = contentWidth + PAD * 2;
  const height = PAD * 2 + topHeight + (bottom ? GAP + bottomHeight : 0);

  let x = PAD + Math.round((contentWidth - topWidth) / 2);
  const topImages = top.map((png) => {
    const image = { png, x, y: PAD, w: readWidth(png), h: readHeight(png) };
    x += readWidth(png) + GAP;
    return image;
  });
  const bottomImage = bottom
    ? {
        png: bottom,
        x: PAD + Math.round((contentWidth - bottomWidth) / 2),
        y: PAD + topHeight + GAP,
        w: bottomWidth,
        h: bottomHeight,
      }
    : null;

  const tiles = (bottomImage ? [...topImages, bottomImage] : topImages)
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
      {
        name: "ui-system-audio.png",
        png: compose({ top: [both, microphoneOnly], bottom: null }),
      },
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
