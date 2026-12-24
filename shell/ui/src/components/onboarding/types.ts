import type { PermissionKind } from "../../permissions";

/**
 * The 6-step onboarding ritual (J8 · AC-12), matching the new OpenDesign flow:
 * welcome → permissions → first-capture → preferences → models → ready.
 */
export const RITUAL_STEPS = [
  "welcome",
  "permissions",
  "first-capture",
  "preferences",
  "models",
  "ready",
] as const;

export type RitualStep = (typeof RITUAL_STEPS)[number];

/**
 * Legacy `?step=` slugs from the pre-refresh D-pad flow. They resolve to the
 * step that now carries the same responsibility so old dev links keep working.
 * `models` needs no alias — it is now a first-class step.
 */
const LEGACY_STEP_ALIASES: Record<string, RitualStep> = {
  screen: "permissions",
  microphone: "permissions",
  accessibility: "permissions",
  launch: "preferences",
  finale: "ready",
};

export function isRitualStep(value: string | null): value is RitualStep {
  return value !== null && (RITUAL_STEPS as readonly string[]).includes(value);
}

/** Canonical parse for the `?step=` dev param; unknown/missing → `welcome`. */
export function parseRitualStep(value: string | null): RitualStep {
  if (isRitualStep(value)) return value;
  if (value !== null && value in LEGACY_STEP_ALIASES) return LEGACY_STEP_ALIASES[value];
  return "welcome";
}

export interface PermissionStepSpec {
  kind: PermissionKind;
  name: string;
  /** Her voice — the reason, shown before the OS dialog. Inter 14/600. */
  why: string;
  /** macOS path hint. Mono caption. */
  path: string;
  /** The OS-dialog quote the user is about to see. */
  dialog: string;
}

export interface CaptureHotkeys {
  region: string;
  window: string;
  fullscreen: string;
}

/** Shipped defaults matching `shell/src-tauri/src/hotkeys.rs` · `ALL_ACCELERATORS`. */
export const CAPTURE_HOTKEY_DEFAULTS: CaptureHotkeys = {
  region: "Alt+Shift+R",
  window: "Alt+Shift+W",
  fullscreen: "Alt+Shift+F",
};

const MODIFIER_GLYPHS: Record<string, string> = {
  alt: "⌥",
  option: "⌥",
  shift: "⇧",
  ctrl: "⌃",
  control: "⌃",
  cmd: "⌘",
  command: "⌘",
  meta: "⌘",
  super: "⌘",
};

/** `"Alt+Shift+V"` → `"⌥ ⇧ V"`; unknown tokens pass through (`"F8"` → `"F8"`). */
export function formatMacHotkey(accel: string): string {
  const parts = accel
    .split("+")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  return parts.map((part) => MODIFIER_GLYPHS[part.toLowerCase()] ?? part).join(" ");
}

/**
 * Permission copy from the design, rendered against the saved region
 * accelerator through `permissionStepsFor` so the Accessibility why-line names
 * the key the shell actually registers rather than the default.
 *
 * The quoted app name is `Ruoxi` — the macOS bundle name
 * (shell/src-tauri/tauri.conf.json · productName), so the preview shows
 * exactly what the user will see in the system dialog.
 */
export const PERMISSION_STEPS: PermissionStepSpec[] = [
  {
    kind: "screen_recording",
    name: "Screen Recording",
    why: "So Ruoxi can see the part of the screen you point at.",
    path: "System Settings → Privacy & Security → Screen Recording",
    dialog: "“Ruoxi” would like to record this computer's screen.",
  },
  {
    kind: "microphone",
    name: "Microphone",
    why: "So Ruoxi can hear the question while you hold the key.",
    path: "System Settings → Privacy & Security → Microphone",
    dialog: "“Ruoxi” would like to access the microphone.",
  },
  {
    kind: "accessibility",
    name: "Accessibility",
    why: "So ⌥⇧R works while you are inside another app.",
    path: "System Settings → Privacy & Security → Accessibility",
    dialog: "“Ruoxi” would like to control this computer using accessibility features.",
  },
];

/**
 * RFC-0024 R5 — the Accessibility why-line names the saved region chord from
 * `get_settings`, so a rebound region shortcut is what setup tells the user to
 * press (and a defaults-only build still says `⌥ ⇧ R`).
 */
export function permissionStepsFor(captureRegionHotkey: string): PermissionStepSpec[] {
  const regionKeys = formatMacHotkey(captureRegionHotkey);
  return PERMISSION_STEPS.map((spec) =>
    spec.kind === "accessibility"
      ? { ...spec, why: `So ${regionKeys} works while you are inside another app.` }
      : spec,
  );
}

/**
 * The default capture accelerators from
 * `shell/src-tauri/src/hotkeys.rs` · `ALL_ACCELERATORS`, kept for reference
 * and parity with the Settings surface.
 */
export const REGISTERED_CAPTURE_ACCELERATORS = [
  { keys: CAPTURE_HOTKEY_DEFAULTS.region, intent: "capture a region" },
  { keys: CAPTURE_HOTKEY_DEFAULTS.window, intent: "capture a window" },
  { keys: CAPTURE_HOTKEY_DEFAULTS.fullscreen, intent: "capture the full screen" },
] as const;

/**
 * Push-to-talk accelerator. Matches the shell default
 * (`shell/src-tauri/src/settings.rs` · `default_ptt_hotkey` = `Alt+Shift+V`),
 * which the Ready step renders mac-style as `⌥ ⇧ V`.
 */
export const PTT_KEY_LABEL = "Alt+Shift+V";
