import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, ReactNode } from "react";
import { getPermissionsStatus } from "../../permissions";
import type { PermissionKind, PermissionsStatus } from "../../permissions";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import CloudIndicator from "../panel/CloudIndicator";
import { KBD } from "../onboarding/styles";
import AnchorPicker, { PANEL_ANCHORS } from "./AnchorPicker";
import type { PanelAnchor } from "./AnchorPicker";
import { ModelsSection } from "./ModelSetup";
import {
  AppRow,
  CHANGE_BUTTON,
  DANGER_BUTTON,
  FOCUS_RING,
  GHOST_BUTTON_SM,
  PERMISSION_ACTION_BUTTON,
  PICK_BUTTON,
  PRIMARY_BUTTON_SM,
  Row,
  SECONDARY_BUTTON,
  Section,
  Segmented,
  Tag,
  Toggle,
} from "./primitives";
import MemorySection from "./MemorySection";
import { FALLBACK_LIVE_VOICES } from "./liveVoices";
import type { LiveVoice } from "./liveVoices";
import {
  CLEAR_FAILED_NOTICE,
  CLEAR_FALLBACK_NOTICE,
  clearedStoreNotice,
  parseClearedStore,
} from "../../clearedStore";

/** Mirrors the cross-window event name in `App.tsx`. */
const THEME_EVENT = "ruoxi:theme";

const THEMES = ["system", "dawn", "night"] as const;
type Theme = (typeof THEMES)[number];
const ANSWER_LENGTHS = ["short", "normal"] as const;
type AnswerLength = (typeof ANSWER_LENGTHS)[number];
const SCOPES = ["window", "fullscreen"] as const;
type CaptureScope = (typeof SCOPES)[number];

const PANEL_PLACEMENTS = ["near", "fixed", "custom"] as const;
type PanelPlacement = (typeof PANEL_PLACEMENTS)[number];

const PANEL_OPEN_AS = ["panel", "mini"] as const;
type PanelOpenAs = (typeof PANEL_OPEN_AS)[number];

/** R5 — the fixed palette and width vocabulary `annotations.rs` resolves. */
const ANNOTATION_COLORS = ["red", "amber", "green", "blue", "white"] as const;
const ANNOTATION_WIDTHS = ["thin", "medium", "thick"] as const;
const ANNOTATION_COLOR_LABELS: Record<(typeof ANNOTATION_COLORS)[number], string> = {
  red: "Red",
  amber: "Amber",
  green: "Green",
  blue: "Blue",
  white: "White",
};
const ANNOTATION_WIDTH_LABELS: Record<(typeof ANNOTATION_WIDTHS)[number], string> = {
  thin: "Thin",
  medium: "Medium",
  thick: "Thick",
};
type AnnotationSettings = {
  color: (typeof ANNOTATION_COLORS)[number];
  width: (typeof ANNOTATION_WIDTHS)[number];
  ttl_ms: number;
};
const DEFAULT_ANNOTATION: AnnotationSettings = { color: "red", width: "medium", ttl_ms: 6000 };
const MIN_ANNOTATION_TTL_MS = 500;
const MAX_ANNOTATION_TTL_MS = 30000;
const ANNOTATION_LIFETIME_CHOICES = [3000, 6000, 10000, 15000, 30000] as const;

/** R1/R3 — the bounded buffer and off-list mirror `LiveContextSettings` in
 *  `shell/src-tauri/src/live_context.rs`: off by default, 5–600 s, trimmed and
 *  case-insensitively deduplicated app names. */
type LiveContextSettings = { enabled: boolean; window_secs: number; off_list: string[] };
const DEFAULT_LIVE_CONTEXT: LiveContextSettings = { enabled: false, window_secs: 60, off_list: [] };
const MIN_LIVE_CONTEXT_WINDOW_SECS = 5;
const MAX_LIVE_CONTEXT_WINDOW_SECS = 600;
const LIVE_CONTEXT_WINDOW_CHOICES = [15, 30, 60, 120, 300] as const;

/** R1/R4 of `coach-the-game`: the frame budget and answer mode mirror
 *  `WatchSettings` in `shell/src-tauri/src/watcher.rs` — one frame per two
 *  seconds and a HUD answer by default, clamped to 250–30000 ms. */
type WatchAnswerMode = "hud" | "voice";
type WatchSettings = { interval_ms: number; answer: WatchAnswerMode };
const WATCH_ANSWER_MODES = ["hud", "voice"] as const;
const DEFAULT_WATCH: WatchSettings = { interval_ms: 2000, answer: "hud" };
const MIN_WATCH_INTERVAL_MS = 250;
const MAX_WATCH_INTERVAL_MS = 30000;
const WATCH_INTERVAL_CHOICES = [1000, 2000, 5000, 10000] as const;

/** Live conversation settings: provider, chosen English female voice, and
 *  whether the Resemble key is in the Keychain. The live connection stays
 *  preconfigured by the shell. */
type LiveConversationSettings = { provider: string; voice: string; key_set: boolean };
const DEFAULT_LIVE_CONVERSATION: LiveConversationSettings = {
  provider: "resemble",
  voice: "79e2f1dc",
  key_set: false,
};
const DEFAULT_LIVE_VOICE: LiveVoice = {
  uuid: "79e2f1dc",
  name: "Brandy Sky",
  language: "en-US",
  voice_type: "professional",
};

/** The four modifiers the backend hotkey parser accepts (`global-hotkey`). */
type HotkeyModifier = "Cmd" | "Ctrl" | "Alt" | "Shift";

/**
 * Persisted shell settings — mirrors `shell/src-tauri/src/settings.rs`.
 * `offline` is ON by default: privacy-first, nothing leaves the Mac.
 */
type Settings = {
  offline: boolean;
  pause_captures: boolean;
  launch_at_login: boolean;
  read_aloud: boolean;
  answer_length: AnswerLength;
  theme: Theme;
  default_scope: CaptureScope;
  panel_placement: PanelPlacement;
  panel_anchor: PanelAnchor;
  panel_open_as: PanelOpenAs;
  fullscreen_display_id: number | null;
  ptt_hotkey: string;
  dismiss_hotkey: string;
  sidecar_command: string;
  sidecar_args: string[];
  ping_interval_secs: number;
  /** R5 — the Obsidian vault a meeting note is written into; `null` = none. */
  vault_path: string | null;
  /**
   * RFC-0019 §4.5 — the rollback switch: on (default) asks the brain for a
   * structured meeting digest; off writes the flat transcript note.
   */
  meeting_context_summary: boolean;
  /**
   * RFC-0009 §5 `quota_gb` — the soft cap on the capture store, in GiB. The
   * store trims to it; `null`/invalid values read as the 5 GiB default, exactly
   * what `settings.rs`'s `normalize` does.
   */
  quota_gb: number;
  /**
   * RFC-0009 §5 `retention_days` — how many days the store keeps a capture
   * before trimming it; `null` keeps everything. An absent key reads as `null`,
   * the same way `settings.rs`'s `Option<u32>` does, and nothing normalises the
   * stored number, so a hand-edited value is shown as it is.
   */
  retention_days: number | null;
  /** R5 — how the answer's draw ops are painted: palette colour, stroke width
   *  token and lifetime in ms, mirroring `AnnotationSettings` in the shell. */
  annotation: AnnotationSettings;
  /** `live-context` — the in-memory window and the apps that never enter it. */
  live_context: LiveContextSettings;
  /** `coach-the-game` — how a watched window is sampled and answered. */
  watch: WatchSettings;
  /** Live conversation provider, voice and Keychain key flag. */
  live_conversation: LiveConversationSettings;
};

const DEFAULT_SETTINGS: Settings = {
  offline: true,
  pause_captures: false,
  launch_at_login: false,
  read_aloud: false,
  answer_length: "short",
  theme: "system",
  default_scope: "window",
  panel_placement: "near",
  panel_anchor: "tr",
  panel_open_as: "mini",
  fullscreen_display_id: null,
  ptt_hotkey: "F8",
  dismiss_hotkey: "Alt+Shift+D",
  sidecar_command: "python3",
  sidecar_args: ["-m", "app.interfaces.sidecar"],
  ping_interval_secs: 5,
  vault_path: null,
  meeting_context_summary: true,
  quota_gb: 5,
  retention_days: null,
  annotation: DEFAULT_ANNOTATION,
  live_context: DEFAULT_LIVE_CONTEXT,
  watch: DEFAULT_WATCH,
  live_conversation: DEFAULT_LIVE_CONVERSATION,
};

type CaptureStats = { count: number; bytes: number; oldest_ms: number | null };
type Display = { id: string; name: string; width: number; height: number; scale: number; primary: boolean };

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item: unknown) => typeof item === "string");
}

function pick<T extends string>(values: readonly T[], raw: unknown, fallback: T): T {
  return typeof raw === "string" && (values as readonly string[]).includes(raw) ? (raw as T) : fallback;
}

/** Modifier tokens in the stable order the accelerator string is written with. */
const HOTKEY_MODIFIER_ORDER: readonly HotkeyModifier[] = ["Cmd", "Ctrl", "Alt", "Shift"];

const HOTKEY_MODIFIER_GLYPH: Record<HotkeyModifier, string> = {
  Cmd: "⌘",
  Ctrl: "⌃",
  Alt: "⌥",
  Shift: "⇧",
};

const HOTKEY_MODIFIER_CODES: Record<string, HotkeyModifier> = {
  MetaLeft: "Cmd",
  MetaRight: "Cmd",
  ControlLeft: "Ctrl",
  ControlRight: "Ctrl",
  AltLeft: "Alt",
  AltRight: "Alt",
  ShiftLeft: "Shift",
  ShiftRight: "Shift",
};

const HOTKEY_MODIFIER_ALIASES: Record<string, HotkeyModifier> = {
  cmd: "Cmd",
  command: "Cmd",
  super: "Cmd",
  ctrl: "Ctrl",
  control: "Ctrl",
  alt: "Alt",
  option: "Alt",
  shift: "Shift",
};

/** `KeyboardEvent.code` → a key name the backend parser accepts; `null` when unmappable. */
const HOTKEY_CODE_TOKENS: Record<string, string> = {
  Space: "Space",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Backquote: "Backquote",
  Backslash: "Backslash",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Comma: "Comma",
  Equal: "Equal",
  Minus: "Minus",
  Period: "Period",
  Quote: "Quote",
  Semicolon: "Semicolon",
  Slash: "Slash",
  Enter: "Enter",
  NumpadEnter: "NumpadEnter",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  NumpadAdd: "NumpadAdd",
  NumpadSubtract: "NumpadSubtract",
  NumpadMultiply: "NumpadMultiply",
  NumpadDivide: "NumpadDivide",
  NumpadDecimal: "NumpadDecimal",
  NumpadEqual: "NumpadEqual",
  AudioVolumeUp: "VolumeUp",
  AudioVolumeDown: "VolumeDown",
  AudioVolumeMute: "VolumeMute",
  MediaPlay: "MediaPlay",
  MediaPause: "MediaPause",
  MediaPlayPause: "MediaPlayPause",
  MediaStop: "MediaStop",
  MediaTrackNext: "MediaTrackNext",
  MediaTrackPrevious: "MediaTrackPrevious",
};

const HOTKEY_KEY_GLYPHS: Record<string, string> = {
  Space: "Space",
  Up: "↑",
  Down: "↓",
  Left: "←",
  Right: "→",
  Enter: "↩",
  NumpadEnter: "↩",
  Tab: "⇥",
  Backspace: "⌫",
  Delete: "⌦",
  PageUp: "⇞",
  PageDown: "⇟",
  Home: "↖",
  End: "↘",
};

function hotkeyKeyToken(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  if (/^Numpad[0-9]$/.test(code)) return code;
  return HOTKEY_CODE_TOKENS[code] ?? null;
}

function hotkeyKeyGlyph(token: string): string {
  return HOTKEY_KEY_GLYPHS[token] ?? token;
}

function hotkeyAccelerator(modifiers: readonly HotkeyModifier[], keyToken: string): string {
  const ordered = HOTKEY_MODIFIER_ORDER.filter((modifier) => modifiers.includes(modifier));
  return [...ordered, keyToken].join("+");
}

function hotkeyKeycaps(accelerator: string): string[] {
  const trimmed = accelerator.trim();
  if (!trimmed) return [];
  return trimmed.split("+").map((raw) => {
    const token = raw.trim();
    const modifier = HOTKEY_MODIFIER_ALIASES[token.toLowerCase()];
    if (modifier) return HOTKEY_MODIFIER_GLYPH[modifier];
    return hotkeyKeyGlyph(token);
  });
}

function hotkeyErrorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim().length > 0) return error;
  if (error instanceof Error && error.message.trim().length > 0) return error.message;
  return "That hotkey can't be used — try another.";
}

function vaultErrorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim().length > 0) return error;
  if (error instanceof Error && error.message.trim().length > 0) return error.message;
  return "that path can't be read.";
}

function settingsErrorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim().length > 0) return error.trim();
  if (error instanceof Error && error.message.trim().length > 0) return error.message.trim();
  return "the shell refused the change.";
}

/**
 * R5 — the vault row. The shell validates the folder (absolute, exists, is a
 * directory) and stores the absolute path it resolved, so a wrong path comes
 * back to this row with the shell's reason instead of landing in
 * `settings.json` — and the row then shows the path that was actually saved.
 */
function VaultRow({
  vaultPath,
  onSaved,
}: {
  vaultPath: string | null;
  onSaved: (next: Settings) => void;
}) {
  const [draft, setDraft] = useState(vaultPath ?? "");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ tone: "muted" | "error"; text: string } | null>(null);
  const inputId = useId();

  useEffect(() => {
    setDraft(vaultPath ?? "");
  }, [vaultPath]);

  const commit = async (path: string | null) => {
    const write = invokeTauriAsync("set_vault_path", { path });
    if (!write) {
      setNote({
        tone: "muted",
        text: "Choosing a vault needs the desktop app — this preview can't save one.",
      });
      return;
    }
    setBusy(true);
    try {
      const saved = normalizeSettings(await write);
      onSaved(saved);
      setDraft(saved.vault_path ?? "");
      setNote(null);
    } catch (error) {
      setNote({ tone: "error", text: `That folder can't hold the notes — ${vaultErrorMessage(error)}` });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <Row
        label="Obsidian vault"
        help="The folder meeting notes are written into. A real folder on this Mac; pasting a path outside your vault would put the notes somewhere you would not look."
        side={
          vaultPath ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => void commit(null)}
              className={CHANGE_BUTTON}
            >
              Clear
            </button>
          ) : (
            <Tag>{busy ? "Checking…" : "Not set"}</Tag>
          )
        }
      />
      <div className="flex flex-col gap-1.5">
        <label htmlFor={inputId} className="font-ui text-[12px] text-muted-foreground">
          Vault path
        </label>
        <div className="flex flex-wrap gap-2">
          <input
            id={inputId}
            value={draft}
            spellCheck={false}
            autoComplete="off"
            placeholder="/Users/you/Obsidian/Brain"
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !busy && draft.trim().length > 0) void commit(draft.trim());
            }}
            className={`min-w-0 flex-1 rounded border border-border bg-card px-3 py-2 font-mono text-[12px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
          />
          <button
            type="button"
            disabled={busy || draft.trim().length === 0}
            onClick={() => void commit(draft.trim())}
            className={PRIMARY_BUTTON_SM}
          >
            {busy ? "Checking…" : "Use this vault"}
          </button>
        </div>
        {note ? (
          <p
            role={note.tone === "error" ? "alert" : undefined}
            className={`font-ui text-[12px] leading-[1.5] ${
              note.tone === "error" ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {note.text}
          </p>
        ) : vaultPath ? (
          <p className="truncate font-mono text-[11px] leading-[1.4] text-muted-foreground" title={vaultPath}>
            {vaultPath}
          </p>
        ) : (
          <p className="font-ui text-[12px] leading-[1.5] text-muted-foreground">
            No vault yet — a meeting's transcript stays in the capture store and no note is written.
          </p>
        )}
      </div>
    </div>
  );
}

function splitSidecarArgs(raw: string): string[] {
  return raw.split(/[\t\n\v\f\r ]+/).filter((token) => token.length > 0);
}

/**
 * R1 — the Brain section inside Settings → Models. The shell validates and
 * saves the sidecar command through `set_sidecar_config`; a refused save puts
 * the last saved fields back and shows the shell's own sentence, instead of
 * leaving a command on screen that never reached the profile.
 */
function BrainSidecarRows({
  sidecarCommand,
  sidecarArgs,
  onSaved,
}: {
  sidecarCommand: string;
  sidecarArgs: string[];
  onSaved: (next: Settings) => void;
}) {
  const savedArgs = sidecarArgs.join(" ");
  const savedArgsHaveWhitespace = sidecarArgs.some((arg) => /\s/.test(arg));
  const [commandDraft, setCommandDraft] = useState(sidecarCommand);
  const [argsDraft, setArgsDraft] = useState(savedArgs);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ tone: "muted" | "error"; text: string } | null>(null);
  const headingId = useId();
  const helpId = useId();
  const commandId = useId();
  const argsId = useId();

  useEffect(() => {
    setCommandDraft(sidecarCommand);
    setArgsDraft(savedArgs);
  }, [sidecarCommand, savedArgs]);

  const save = async () => {
    const command = commandDraft.trim();
    const args = splitSidecarArgs(argsDraft);
    const write = invokeTauriAsync("set_sidecar_config", { command, args });
    if (!write) {
      setNote({
        tone: "muted",
        text: "Saving the brain sidecar needs the desktop app — this preview can't save one.",
      });
      return;
    }
    setBusy(true);
    setNote(null);
    try {
      const saved = normalizeSettings(await write);
      onSaved(saved);
      setCommandDraft(saved.sidecar_command);
      setArgsDraft(saved.sidecar_args.join(" "));
      setNote({ tone: "muted", text: "Saved the brain sidecar command and arguments." });
    } catch (error) {
      setCommandDraft(sidecarCommand);
      setArgsDraft(savedArgs);
      setNote({ tone: "error", text: settingsErrorMessage(error) });
    } finally {
      setBusy(false);
    }
  };

  const fieldClass = `min-w-0 flex-1 rounded border border-border bg-card px-3 py-2 font-mono text-[12px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`;

  return (
    <div role="group" aria-labelledby={headingId} className="flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <h3
          id={headingId}
          className="font-ui text-[14px] font-semibold leading-[1.4] text-foreground"
        >
          Brain
        </h3>
        <p className="max-w-[70ch] font-ui text-[13px] leading-[1.45] text-muted-foreground">
          The Python brain the panel talks to.
        </p>
      </div>
      <div className="flex flex-col gap-1.5">
        <label htmlFor={commandId} className="font-ui text-[12px] text-muted-foreground">
          Sidecar command
        </label>
        <input
          id={commandId}
          value={commandDraft}
          spellCheck={false}
          autoComplete="off"
          placeholder="/Users/you/.venv/bin/python"
          aria-describedby={helpId}
          onChange={(event) => {
            setCommandDraft(event.target.value);
            setNote(null);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !busy) void save();
          }}
          className={fieldClass}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <label htmlFor={argsId} className="font-ui text-[12px] text-muted-foreground">
          Sidecar arguments
        </label>
        <input
          id={argsId}
          value={argsDraft}
          spellCheck={false}
          autoComplete="off"
          placeholder="-m app.interfaces.sidecar"
          aria-describedby={helpId}
          onChange={(event) => {
            setArgsDraft(event.target.value);
            setNote(null);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !busy) void save();
          }}
          className={fieldClass}
        />
      </div>
      <p id={helpId} className="max-w-[70ch] font-ui text-[12px] leading-[1.45] text-muted-foreground">
        A bare command name is looked up on the GUI PATH, which may differ from the terminal&apos;s;
        paths must be absolute on this Mac and ~ is not expanded. Arguments are
        whitespace-separated, without quoting — a path with spaces belongs in the command field.
      </p>
      {savedArgsHaveWhitespace ? (
        <p
          role="status"
          className="max-w-[70ch] font-ui text-[12px] leading-[1.45] text-destructive"
        >
          A saved argument contains whitespace. Saving splits arguments on whitespace
          without quoting, so it becomes several arguments — put a path with spaces in
          the Sidecar command field instead.
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" disabled={busy} onClick={() => void save()} className={PRIMARY_BUTTON_SM}>
          {busy ? "Saving…" : "Save brain"}
        </button>
        {note ? (
          <p
            role={note.tone === "error" ? "alert" : "status"}
            className={`font-ui text-[12px] leading-[1.5] ${
              note.tone === "error" ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {note.text}
          </p>
        ) : null}
      </div>
    </div>
  );
}

/** Mirrors `AnnotationSettings::normalize` in the shell: an unknown palette or
 *  width token reads as the default, and a lifetime the sidecar would refuse is
 *  clamped to its 500..30000 ms bounds, so the rows show what will be drawn. */
function normalizeAnnotation(raw: unknown): AnnotationSettings {
  const record = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  let ttl_ms = DEFAULT_ANNOTATION.ttl_ms;
  if (typeof record.ttl_ms === "number" && Number.isFinite(record.ttl_ms)) {
    ttl_ms = Math.min(
      MAX_ANNOTATION_TTL_MS,
      Math.max(MIN_ANNOTATION_TTL_MS, Math.trunc(record.ttl_ms)),
    );
  }
  return {
    color: pick(ANNOTATION_COLORS, record.color, DEFAULT_ANNOTATION.color),
    width: pick(ANNOTATION_WIDTHS, record.width, DEFAULT_ANNOTATION.width),
    ttl_ms,
  };
}

/** Lifetime choices in the row, with a hand-edited non-listed value shown
 *  as itself rather than snapped to one of the presets. */
function annotationLifetimeOptions(storedMs: number): { value: string; label: string }[] {
  const values = new Set<number>(ANNOTATION_LIFETIME_CHOICES);
  values.add(storedMs);
  return [...values]
    .sort((left, right) => left - right)
    .map((ms) => {
      const seconds = ms / 1000;
      const label =
        Number.isInteger(seconds) ? `${seconds} second${seconds === 1 ? "" : "s"}` : `${ms} ms`;
      return { value: String(ms), label };
    });
}

function normalizeLiveContext(raw: unknown): LiveContextSettings {
  const record = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const stored = record.window_secs;
  const window_secs =
    typeof stored === "number" && Number.isFinite(stored)
      ? Math.min(
          MAX_LIVE_CONTEXT_WINDOW_SECS,
          Math.max(MIN_LIVE_CONTEXT_WINDOW_SECS, Math.trunc(stored)),
        )
      : DEFAULT_LIVE_CONTEXT.window_secs;
  const seen: string[] = [];
  const listed = Array.isArray(record.off_list) ? record.off_list : [];
  for (const item of listed) {
    if (typeof item !== "string") continue;
    const app = item.trim();
    if (!app || seen.some((kept) => kept.toLowerCase() === app.toLowerCase())) continue;
    seen.push(app);
  }
  return { enabled: record.enabled === true, window_secs, off_list: seen };
}

function normalizeWatch(raw: unknown): WatchSettings {
  const record = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const interval_ms =
    typeof record.interval_ms === "number" && Number.isFinite(record.interval_ms)
      ? Math.min(MAX_WATCH_INTERVAL_MS, Math.max(MIN_WATCH_INTERVAL_MS, Math.round(record.interval_ms)))
      : DEFAULT_WATCH.interval_ms;
  return {
    interval_ms,
    answer: pick(WATCH_ANSWER_MODES, record.answer, DEFAULT_WATCH.answer),
  };
}

function normalizeLiveConversation(raw: unknown): LiveConversationSettings {
  const record = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const provider = typeof record.provider === "string" && record.provider.trim() ? record.provider.trim() : "resemble";
  const voice = typeof record.voice === "string" && record.voice.trim() ? record.voice.trim() : DEFAULT_LIVE_VOICE.uuid;
  return {
    provider: provider === "resemble" ? "resemble" : "resemble",
    voice,
    key_set: record.key_set === true,
  };
}

function watchIntervalOptions(storedMs: number): { value: string; label: string }[] {
  const values = new Set<number>(WATCH_INTERVAL_CHOICES);
  values.add(storedMs);
  return [...values]
    .sort((left, right) => left - right)
    .map((ms) => ({
      value: String(ms),
      label: ms < 1000 ? `${ms} ms` : `${ms / 1000} second${ms === 1000 ? "" : "s"}`,
    }));
}

function liveContextWindowOptions(storedSecs: number): { value: string; label: string }[] {
  const values = new Set<number>(LIVE_CONTEXT_WINDOW_CHOICES);
  values.add(storedSecs);
  return [...values]
    .sort((left, right) => left - right)
    .map((secs) => ({
      value: String(secs),
      label: secs % 60 === 0 ? `${secs / 60} minute${secs === 60 ? "" : "s"}` : `${secs} seconds`,
    }));
}

function parseOffList(raw: string): string[] {
  const seen: string[] = [];
  for (const part of raw.split(/[,\n]/)) {
    const app = part.trim();
    if (!app || seen.some((kept) => kept.toLowerCase() === app.toLowerCase())) continue;
    seen.push(app);
  }
  return seen;
}

function normalizeSettings(raw: unknown): Settings {
  if (!raw || typeof raw !== "object") return DEFAULT_SETTINGS;
  const record = raw as Record<string, unknown>;
  return {
    /* keep fields this window doesn't know (stt · tts · llm · …) so a toggle
       never drops settings added elsewhere */
    ...(record as Partial<Settings>),
    offline: typeof record.offline === "boolean" ? record.offline : DEFAULT_SETTINGS.offline,
    pause_captures:
      typeof record.pause_captures === "boolean" ? record.pause_captures : DEFAULT_SETTINGS.pause_captures,
    launch_at_login:
      typeof record.launch_at_login === "boolean" ? record.launch_at_login : DEFAULT_SETTINGS.launch_at_login,
    read_aloud: typeof record.read_aloud === "boolean" ? record.read_aloud : DEFAULT_SETTINGS.read_aloud,
    answer_length: pick(ANSWER_LENGTHS, record.answer_length, DEFAULT_SETTINGS.answer_length),
    theme: pick(THEMES, record.theme, DEFAULT_SETTINGS.theme),
    default_scope: pick(SCOPES, record.default_scope, DEFAULT_SETTINGS.default_scope),
    panel_placement: pick(PANEL_PLACEMENTS, record.panel_placement, DEFAULT_SETTINGS.panel_placement),
    panel_anchor: pick(PANEL_ANCHORS, record.panel_anchor, DEFAULT_SETTINGS.panel_anchor),
    panel_open_as: pick(PANEL_OPEN_AS, record.panel_open_as, DEFAULT_SETTINGS.panel_open_as),
    fullscreen_display_id:
      typeof record.fullscreen_display_id === "number" ? record.fullscreen_display_id : null,
    ptt_hotkey:
      typeof record.ptt_hotkey === "string" && record.ptt_hotkey.trim().length > 0
        ? record.ptt_hotkey
        : DEFAULT_SETTINGS.ptt_hotkey,
    dismiss_hotkey:
      typeof record.dismiss_hotkey === "string" && record.dismiss_hotkey.trim().length > 0
        ? record.dismiss_hotkey
        : DEFAULT_SETTINGS.dismiss_hotkey,
    sidecar_command:
      typeof record.sidecar_command === "string" ? record.sidecar_command : DEFAULT_SETTINGS.sidecar_command,
    sidecar_args: isStringArray(record.sidecar_args) ? record.sidecar_args : DEFAULT_SETTINGS.sidecar_args,
    ping_interval_secs:
      typeof record.ping_interval_secs === "number"
        ? record.ping_interval_secs
        : DEFAULT_SETTINGS.ping_interval_secs,
    vault_path:
      typeof record.vault_path === "string" && record.vault_path.trim().length > 0
        ? record.vault_path
        : null,
    meeting_context_summary:
      typeof record.meeting_context_summary === "boolean"
        ? record.meeting_context_summary
        : DEFAULT_SETTINGS.meeting_context_summary,
    /* Mirrors `settings.rs`'s `normalize`: a non-finite or non-positive cap is
       rewritten to the default, and a cap above `MAX_QUOTA_GB` is clamped to
       the ceiling `quota_bytes()` can actually cast to `u64`, so the row
       always shows the value the store will trim to, not the one the file
       happened to carry. */
    quota_gb:
      typeof record.quota_gb === "number" &&
      Number.isFinite(record.quota_gb) &&
      record.quota_gb > 0
        ? Math.min(record.quota_gb, MAX_QUOTA_GB)
        : DEFAULT_SETTINGS.quota_gb,
    /* Nothing normalises the window (`settings.rs` guards only `quota_gb`), so
       this reads the stored number back unchanged — `0` and a value outside the
       list included — and only a non-number, a non-integer (`14.5`) or a
       negative reads as `Forever`. */
    retention_days:
      typeof record.retention_days === "number" &&
      Number.isInteger(record.retention_days) &&
      record.retention_days >= 0
        ? record.retention_days
        : null,
    annotation: normalizeAnnotation(record.annotation),
    live_context: normalizeLiveContext(record.live_context),
    watch: normalizeWatch(record.watch),
    live_conversation: normalizeLiveConversation(record.live_conversation),
  };
}

function normalizeStats(raw: unknown): CaptureStats {
  if (!raw || typeof raw !== "object") return { count: 0, bytes: 0, oldest_ms: null };
  const record = raw as Record<string, unknown>;
  return {
    count: typeof record.count === "number" ? record.count : 0,
    bytes: typeof record.bytes === "number" ? record.bytes : 0,
    oldest_ms: typeof record.oldest_ms === "number" ? record.oldest_ms : null,
  };
}

function normalizeDisplays(raw: unknown): Display[] {
  if (!Array.isArray(raw)) return [];
  const displays: Display[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const record = item as Record<string, unknown>;
    displays.push({
      id: typeof record.id === "string" ? record.id : "",
      name: typeof record.name === "string" ? record.name : "",
      width: typeof record.width === "number" ? record.width : 0,
      height: typeof record.height === "number" ? record.height : 0,
      scale: typeof record.scale === "number" ? record.scale : 1,
      primary: record.primary === true,
    });
  }
  return displays;
}

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** exponent;
  return `${exponent === 0 ? String(value) : value.toFixed(1)} ${units[exponent]}`;
}

const GIB_BYTES = 1024 ** 3;

function storeSummary(stats: CaptureStats, quotaGb: number): string {
  if (stats.count === 0) return "No captures yet.";
  const captures = `${stats.count} capture${stats.count === 1 ? "" : "s"}`;
  return `${formatBytes(stats.bytes)} of ${formatBytes(quotaGb * GIB_BYTES)} across ${captures} · encrypted at rest.`;
}

/**
 * R2 — why a typed cap cannot be saved, or `null` when it can.
 * `settings.rs`'s `normalize` rewrites exactly the values this refuses —
 * `!is_finite() || <= 0.0`, i.e. `0`, a negative, `NaN` and `Infinity` — to the
 * 5 GiB default (`shell/src-tauri/src/settings.rs:323-325`). Saving one would
 * look accepted in the row and be replaced on the next load, so the row says
 * why instead. A positive finite value, `0.5` included, is kept as typed.
 *
 * A cap the store cannot honour is refused the same way: `quota_bytes()` casts
 * `quota_gb * GIB` to a `u64` (`settings.rs:357`), and that cast saturates at
 * `u64::MAX` — 2^64 bytes, i.e. `MAX_QUOTA_GB` GiB. A larger value is stored as
 * typed and trimmed to a different number, and a large enough one renders the
 * size line as `Infinity TB`.
 */
const MAX_QUOTA_GB = 2 ** 64 / GIB_BYTES;

function capProblem(raw: string): string | null {
  const trimmed = raw.trim();
  if (trimmed.length === 0) return "Enter a size in GB.";
  const value = Number(trimmed);
  if (!Number.isFinite(value) || value <= 0) {
    return `Enter a size above 0 GB. The store replaces 0, a negative, NaN and Infinity with ${DEFAULT_SETTINGS.quota_gb} GB, so this cap was not saved.`;
  }
  if (value > MAX_QUOTA_GB) {
    return `Enter a size up to ${MAX_QUOTA_GB} GB. The store counts its bytes in a 64-bit integer, so a larger cap would trim to ${MAX_QUOTA_GB} GB instead of what was typed.`;
  }
  return null;
}

/** R3 — the windows the `Keep captures` list offers, in days. */
const RETENTION_CHOICES = [7, 30, 90] as const;

/**
 * R3 — the `Keep captures` options: `Forever`, the listed windows, and the
 * stored window when it is not one of them, in day order. A stored window
 * outside the list is shown as its own day count, so the row never snaps it to
 * a listed one. A stored `0` is shown too, and disabled: it is what the trim
 * reads — the cutoff is `now` (`capture_store.rs:744-751`) — so it can be seen
 * and replaced, but never newly picked.
 */
function retentionOptions(stored: number | null): {
  value: string;
  label: string;
  disabled: boolean;
}[] {
  const days = new Set<number>(RETENTION_CHOICES);
  if (stored !== null) days.add(stored);
  return [
    { value: "forever", label: "Forever", disabled: false },
    ...[...days]
      .sort((left, right) => left - right)
      .map((count) => ({
        value: String(count),
        label: `${count} day${count === 1 ? "" : "s"}`,
        disabled: count === 0,
      })),
  ];
}

/** R3 — what the list shows for a stored window: `Forever` or its day count. */
function retentionValue(stored: number | null): string {
  return stored === null ? "forever" : String(stored);
}

function applyThemeClass(theme: Theme) {
  const root = document.documentElement;
  if (theme === "night") root.classList.add("dark");
  else if (theme === "dawn") root.classList.remove("dark");
  else root.classList.toggle("dark", window.matchMedia("(prefers-color-scheme: dark)").matches);
  window.dispatchEvent(new CustomEvent(THEME_EVENT, { detail: theme }));
}

function ThemeSwatch({
  selected,
  label,
  caption,
  preview,
  onSelect,
}: {
  selected: boolean;
  label: string;
  caption: string;
  preview: ReactNode;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onSelect}
      className={`flex min-w-0 flex-1 basis-[30%] flex-col items-start gap-1.5 rounded border bg-card p-3 text-left transition-colors duration-[80ms] ${FOCUS_RING} ${
        selected ? "border-primary ring-2 ring-primary" : "border-border hover:border-border-strong"
      }`}
    >
      <span className="flex h-11 w-full overflow-hidden rounded-sm border border-border">{preview}</span>
      <span className="font-ui text-[13px] font-semibold leading-[1.4] text-foreground">{label}</span>
      <span className="font-ui text-[11px] leading-[1.4] text-muted-foreground">{caption}</span>
    </button>
  );
}

const DAWN_PREVIEW = (
  <>
    <span className="flex-1 bg-background" />
    <span className="flex-1 bg-card" />
    <span className="flex-1 bg-primary" />
  </>
);

const NIGHT_PREVIEW = (
  <span className="dark flex h-full flex-1">
    <span className="flex-1 bg-background" />
    <span className="flex-1 bg-card" />
    <span className="flex-1 bg-primary" />
  </span>
);

const SYSTEM_PREVIEW = (
  <>
    <span className="flex flex-1">
      <span className="flex-1 bg-background" />
      <span className="flex-1 bg-card" />
      <span className="flex-1 bg-primary" />
    </span>
    <span className="dark flex flex-1">
      <span className="flex-1 bg-background" />
      <span className="flex-1 bg-card" />
      <span className="flex-1 bg-primary" />
    </span>
  </>
);

function CloudOffGlyph({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      <path d="M4 4l16 16" />
      <path d="M7 18h9a4 4 0 0 0 2-7.5" />
      <path d="M6 9.4A3.8 3.8 0 0 0 7 18" />
    </svg>
  );
}

function CloudGlyph({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      <path d="M7 18h9a4 4 0 0 0 .6-8A5.5 5.5 0 0 0 6 9.4 3.8 3.8 0 0 0 7 18Z" />
    </svg>
  );
}

function OfflineBanner({ offline }: { offline: boolean }) {
  return (
    <div className="flex items-center gap-3 rounded border border-border bg-muted p-3.5">
      <span
        aria-hidden="true"
        className={`grid h-[30px] w-[30px] flex-none place-items-center rounded-[9px] border border-border bg-card ${
          offline ? "text-muted-foreground" : "text-success"
        }`}
      >
        {offline ? <CloudOffGlyph className="h-4 w-4" /> : <CloudGlyph className="h-4 w-4" />}
      </span>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="font-ui text-[14px] font-semibold leading-[1.4] text-foreground">
          {offline ? "Offline mode is on" : "Cloud answers are allowed on request"}
        </span>
        <p className="font-ui text-[13px] leading-[1.45] text-muted-foreground">
          {offline
            ? "Zero network calls. Captures, answers and memory stay on this Mac."
            : "Requests may reach the cloud when an answer needs it."}
        </p>
      </div>
      <CloudIndicator net={offline ? "local_only" : "online"} />
    </div>
  );
}

function ConfirmDeleteDialog({
  count,
  onCancel,
  onConfirm,
}: {
  count: number;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const [typed, setTyped] = useState("");
  const inputId = useId();
  const titleId = useId();
  const canDelete = typed === "DELETE";

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return (
    <div className="fixed inset-0 z-50 grid place-items-center p-6">
      <div aria-hidden="true" className="absolute inset-0 bg-foreground/40" onClick={onCancel} />
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="relative w-[440px] max-w-full rounded-lg border border-border bg-card p-6 shadow-e3"
      >
        <h3 id={titleId} className="font-ui text-[17px] font-semibold leading-[1.3] text-foreground">
          {count === 0 ? "Delete all captures?" : `Delete all ${count} capture${count === 1 ? "" : "s"}?`}
        </h3>
        <p className="mt-2 font-ui text-[13px] leading-[1.45] text-muted-foreground">
          This removes every stored capture from this Mac. It cannot be undone. Type{" "}
          <span className="font-mono font-medium text-foreground">DELETE</span> to confirm.
        </p>
        <div className="mt-4 flex flex-col gap-1.5">
          <label htmlFor={inputId} className="font-ui text-[13px] text-muted-foreground">
            Confirmation
          </label>
          <input
            id={inputId}
            value={typed}
            autoFocus
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setTyped(event.target.value)}
            className={`rounded border border-border bg-card px-3 py-2 font-ui text-[13px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
          />
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" onClick={onCancel} className={GHOST_BUTTON_SM}>
            Cancel
          </button>
          <button
            type="button"
            disabled={!canDelete}
            onClick={onConfirm}
            className={`inline-flex h-8 items-center justify-center rounded border border-destructive bg-card px-3 font-ui text-[13px] font-semibold text-destructive transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-destructive/10 disabled:cursor-default disabled:opacity-50 ${FOCUS_RING}`}
          >
            Delete all
          </button>
        </div>
      </div>
    </div>
  );
}

const PERMISSION_ROWS: { kind: PermissionKind; name: string; help: string }[] = [
  {
    kind: "screen_recording",
    name: "Screen Recording",
    help: "Region, window and full-screen capture.",
  },
  {
    kind: "microphone",
    name: "Microphone",
    help: "Push-to-talk.",
  },
  {
    kind: "accessibility",
    name: "Accessibility",
    /* The write path (R2–R7) puts answers back into the captured app, so the
       row says that instead of the old "hotkeys only" line — the permission's
       real cost is the one thing this row has to be honest about. */
    help: "Writes answers back into the app you captured, and global hotkeys.",
  },
];

function permissionGranted(kind: PermissionKind, status: PermissionsStatus | null): boolean {
  if (!status) return false;
  if (kind === "screen_recording") return status.screen_recording;
  if (kind === "microphone") return status.microphone === "granted";
  return status.accessibility;
}

function displayCaption(display: Display): string {
  const role = display.primary ? "Primary" : "Secondary";
  return `${role} · ${display.width} × ${display.height}`;
}

type HotkeyCommitResult = { ok: true } | { ok: false; message: string; tone: "error" | "muted" };

function HotkeyKeycaps({ caps }: { caps: readonly string[] }) {
  return (
    <span className="flex flex-none items-center gap-1">
      {caps.map((cap, index) => (
        <kbd
          key={`${cap}-${String(index)}`}
          className={`${KBD} inline-flex min-w-[1.75rem] items-center justify-center`}
        >
          {cap}
        </kbd>
      ))}
    </span>
  );
}

function HotkeyRow({
  value,
  onCommit,
  label,
  help,
  prompt,
  ariaLabel,
}: {
  value: string;
  onCommit: (accel: string) => Promise<HotkeyCommitResult>;
  label: string;
  help: string;
  prompt: string;
  ariaLabel: string;
}) {
  const [recording, setRecording] = useState(false);
  const [captured, setCaptured] = useState<string | null>(null);
  const [held, setHeld] = useState<HotkeyModifier[]>([]);
  const [feedback, setFeedback] = useState<{ message: string; tone: "error" | "muted" } | null>(null);
  const [saving, setSaving] = useState(false);
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const changeRef = useRef<HTMLButtonElement | null>(null);

  const closeRecorder = useCallback((refocus: boolean) => {
    setRecording(false);
    setCaptured(null);
    setHeld([]);
    setFeedback(null);
    setSaving(false);
    if (refocus) requestAnimationFrame(() => changeRef.current?.focus());
  }, []);

  const openRecorder = () => {
    setCaptured(null);
    setHeld([]);
    setFeedback(null);
    setSaving(false);
    setRecording(true);
  };

  useEffect(() => {
    if (recording) surfaceRef.current?.focus();
  }, [recording]);

  useEffect(() => {
    if (!recording) return;
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closeRecorder(true);
    };
    window.addEventListener("keydown", onEscape, true);
    return () => window.removeEventListener("keydown", onEscape, true);
  }, [recording, closeRecorder]);

  const onSurfaceKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    const modifier = HOTKEY_MODIFIER_CODES[event.code];
    if (modifier) {
      setHeld((prev) => (prev.includes(modifier) ? prev : [...prev, modifier]));
      return;
    }
    const keyToken = hotkeyKeyToken(event.code);
    if (!keyToken) {
      setFeedback({ tone: "error", message: "That key can't be used for a hotkey — try another." });
      return;
    }
    const modifiers: HotkeyModifier[] = [];
    if (event.metaKey) modifiers.push("Cmd");
    if (event.ctrlKey) modifiers.push("Ctrl");
    if (event.altKey) modifiers.push("Alt");
    if (event.shiftKey) modifiers.push("Shift");
    setCaptured(hotkeyAccelerator(modifiers, keyToken));
    setFeedback(null);
  };

  const onSurfaceKeyUp = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const modifier = HOTKEY_MODIFIER_CODES[event.code];
    if (modifier) setHeld((prev) => prev.filter((item) => item !== modifier));
  };

  const useThis = () => {
    if (!captured || saving) return;
    const accel = captured;
    setSaving(true);
    void onCommit(accel).then((result) => {
      if (result.ok) {
        closeRecorder(true);
        return;
      }
      setSaving(false);
      setFeedback({ tone: result.tone, message: result.message });
    });
  };

  if (recording) {
    const caps = captured ? hotkeyKeycaps(captured) : held.map((modifier) => HOTKEY_MODIFIER_GLYPH[modifier]);
    return (
      <div
        ref={surfaceRef}
        tabIndex={0}
        role="group"
        aria-label={ariaLabel}
        onKeyDown={onSurfaceKeyDown}
        onKeyUp={onSurfaceKeyUp}
        onBlur={() => setHeld([])}
        className={`flex flex-col gap-3 rounded-lg border-2 border-primary bg-muted p-4 ${FOCUS_RING}`}
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex min-w-0 flex-col gap-1">
            <span className="font-ui text-[14px] font-semibold leading-[1.4] text-foreground">
              {prompt}
            </span>
            <span className="font-ui text-[12px] leading-[1.4] text-muted-foreground">
              Modifiers optional · Tab moves on · Esc cancels
            </span>
          </div>
          {caps.length > 0 ? (
            <HotkeyKeycaps caps={caps} />
          ) : (
            <span className="font-ui text-[12px] text-muted-foreground">waiting…</span>
          )}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p
            aria-live="polite"
            className={`min-h-[1.05rem] font-ui text-[13px] leading-[1.4] ${
              feedback?.tone === "error" ? "text-destructive" : "text-muted-foreground"
            }`}
          >
            {feedback?.message ?? ""}
          </p>
          <div className="flex flex-none items-center gap-2">
            <button type="button" disabled={!captured || saving} onClick={useThis} className={PRIMARY_BUTTON_SM}>
              Use this
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={() => closeRecorder(true)}
              className={GHOST_BUTTON_SM}
            >
              Cancel
            </button>
          </div>
        </div>
      </div>
    );
  }

  const caps = hotkeyKeycaps(value);
  return (
    <Row
      label={label}
      help={help}
      side={
        <>
          {caps.length > 0 ? (
            <HotkeyKeycaps caps={caps} />
          ) : (
            <span className="font-mono text-[11px] text-muted-foreground">unset</span>
          )}
          <button ref={changeRef} type="button" onClick={openRecorder} className={CHANGE_BUTTON}>
            Change
          </button>
        </>
      }
    />
  );
}

/** Settings → Voice → Live conversation: Resemble provider, English female
 *  voice picker from the shipped Resemble catalog, and the one Resemble key
 *  stored in the Keychain. LiveKit connection and session name stay
 *  preconfigured by the shell. */
function LiveConversationRows({
  settings,
  onChange,
}: {
  settings: Settings;
  onChange: (patch: Partial<Settings>) => void;
}) {
  const live = settings.live_conversation;
  const [voices, setVoices] = useState<LiveVoice[]>(FALLBACK_LIVE_VOICES);
  const [keySet, setKeySet] = useState(live.key_set);
  const [editingKey, setEditingKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState("");
  const [savingKey, setSavingKey] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const pending = invokeTauriAsync("live_voice_catalog");
    pending?.then(
      (raw) => {
        if (!active || !Array.isArray(raw)) return;
        const rows = (raw as unknown[])
          .filter((item): item is Record<string, unknown> => !!item && typeof item === "object")
          .map((item) => ({
            uuid: String(item.uuid ?? ""),
            name: String(item.name ?? ""),
            language: String(item.language ?? "en-US"),
            voice_type: String(item.voice_type ?? "professional"),
          }))
          .filter((item) => item.uuid && item.name);
        if (rows.length > 0) {
          const merged = rows.some((voice) => voice.uuid === DEFAULT_LIVE_VOICE.uuid)
            ? rows
            : [DEFAULT_LIVE_VOICE, ...rows];
          setVoices(merged);
        }
      },
      () => undefined,
    );
    const pendingKey = invokeTauriAsync("live_resemble_key_set");
    pendingKey?.then(
      (raw) => {
        if (active) setKeySet(raw === true);
      },
      () => undefined,
    );
    return () => {
      active = false;
    };
  }, []);

  const options = voices.some((voice) => voice.uuid === live.voice)
    ? voices
    : [DEFAULT_LIVE_VOICE, ...voices];

  const saveKey = () => {
    const key = keyDraft.trim();
    if (!key || savingKey) return;
    setSavingKey(true);
    setKeyError(null);
    const pending = invokeTauriAsync("live_resemble_save_key", { key });
    if (!pending) {
      setSavingKey(false);
      return;
    }
    pending.then(
      (raw) => {
        setSavingKey(false);
        setKeySet(raw === true);
        setKeyDraft("");
        setEditingKey(false);
        onChange({ live_conversation: { ...live, key_set: raw === true } });
      },
      (reason) => {
        setSavingKey(false);
        setKeyError(
          typeof reason === "string" && reason.trim()
            ? reason.trim()
            : "Could not save the Resemble key.",
        );
      },
    );
  };

  const clearKey = () => {
    if (savingKey) return;
    setSavingKey(true);
    setKeyError(null);
    const pending = invokeTauriAsync("live_resemble_clear_key");
    if (!pending) {
      setSavingKey(false);
      return;
    }
    pending.then(
      () => {
        setSavingKey(false);
        setKeySet(false);
        setKeyDraft("");
        setEditingKey(false);
        onChange({ live_conversation: { ...live, key_set: false } });
      },
      (reason) => {
        setSavingKey(false);
        setKeyError(
          typeof reason === "string" && reason.trim()
            ? reason.trim()
            : "Could not clear the Resemble key.",
        );
      },
    );
  };

  return (
    <div className="mt-3 flex flex-col border-t border-border pt-3.5">
      <div className="flex flex-col gap-1 pb-1">
        <h3 className="font-ui text-[14px] font-semibold leading-[1.4] text-foreground">
          Live conversation
        </h3>
        <p className="max-w-[70ch] font-ui text-[13px] leading-[1.45] text-muted-foreground">
          Answer aloud in a conversation instead of a single reply. The live service connection and session
          name are preconfigured; choose the provider, an English female voice and your Resemble key.
        </p>
      </div>
      <Row
        label="Live conversation provider"
        help="Resemble is the only provider supported for now."
        side={
          <select
            aria-label="Live conversation provider"
            value="resemble"
            onChange={() => onChange({ live_conversation: { ...live, provider: "resemble" } })}
            className={`h-7 rounded-sm border border-border bg-card px-1.5 font-ui text-[12px] text-foreground focus:border-primary ${FOCUS_RING}`}
          >
            <option value="resemble">Resemble</option>
          </select>
        }
      />
      <Row
        label="Voice"
        help="Pick the English female voice Ruoxi speaks with. The list comes from Resemble."
        side={
          <select
            aria-label="Voice"
            value={live.voice}
            onChange={(event) =>
              onChange({ live_conversation: { ...live, voice: event.target.value } })
            }
            className={`h-7 max-w-[250px] rounded-sm border border-border bg-card px-1.5 font-ui text-[12px] text-foreground focus:border-primary ${FOCUS_RING}`}
          >
            {options.map((voice) => (
              <option key={voice.uuid} value={voice.uuid}>
                {voice.name} · {voice.language === "en-GB" ? "English (UK)" : "English (US)"}
              </option>
            ))}
          </select>
        }
      />
      <Row
        label="Resemble API key"
        help="Streams the spoken answer. Stored securely in the macOS Keychain."
        side={
          keySet && !editingKey ? (
            <div className="flex items-center gap-2">
              <span className="font-mono text-[11px] tracking-[0.12em] text-muted-foreground">••••••••••••</span>
              <Tag tone="ok">Saved securely</Tag>
              <button type="button" onClick={() => setEditingKey(true)} className={CHANGE_BUTTON}>
                Change
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-2">
              <input
                type="password"
                aria-label="Resemble API key"
                value={keyDraft}
                onChange={(event) => setKeyDraft(event.target.value)}
                placeholder={keySet ? "Type a replacement key" : "Paste Resemble API key"}
                autoComplete="off"
                spellCheck={false}
                className={`h-8 w-[230px] rounded-sm border border-border-strong bg-card px-2.5 font-ui text-[12px] text-foreground placeholder:text-muted-foreground focus:border-primary ${FOCUS_RING}`}
              />
              <button
                type="button"
                onClick={saveKey}
                disabled={savingKey || !keyDraft.trim()}
                className={PRIMARY_BUTTON_SM}
              >
                {savingKey ? "Saving…" : "Save"}
              </button>
              {keySet ? (
                <>
                  <button type="button" onClick={() => { setEditingKey(false); setKeyDraft(""); }} className={GHOST_BUTTON_SM}>
                    Cancel
                  </button>
                  <button type="button" onClick={clearKey} disabled={savingKey} className={DANGER_BUTTON}>
                    Clear
                  </button>
                </>
              ) : null}
            </div>
          )
        }
      />
      {keyError ? (
        <p role="alert" className="pb-1 pt-0.5 font-ui text-[12px] leading-[1.45] text-destructive">
          {keyError}
        </p>
      ) : null}
    </div>
  );
}

export default function SettingsWindow({
  reducedMotion = false,
  initialVaultPath = null,
}: {
  reducedMotion?: boolean;
  /** Dev QA (`?vault=<path>`): the harness has no shell to read settings from,
   *  so a capture can show the row as it stands once a vault is picked. The app
   *  never passes this — the shell's `get_settings` does. */
  initialVaultPath?: string | null;
}) {
  const [settings, setSettings] = useState<Settings>(() =>
    initialVaultPath ? { ...DEFAULT_SETTINGS, vault_path: initialVaultPath } : DEFAULT_SETTINGS,
  );
  /** Latest settings for event handlers, so writes never race a re-render. */
  const settingsRef = useRef<Settings>(settings);
  /** Latest policy the shell confirmed saved. A refused store-policy write
   *  restores only the field it tried to change to this value, so overlapping
   *  refusals never roll back to another refused pick. */
  const savedPolicyRef = useRef<Pick<Settings, "quota_gb" | "retention_days">>({
    quota_gb: settings.quota_gb,
    retention_days: settings.retention_days,
  });
  const [stats, setStats] = useState<CaptureStats | null>(null);
  const [displays, setDisplays] = useState<Display[] | null>(null);
  const [permissions, setPermissions] = useState<PermissionsStatus | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [permissionNote, setPermissionNote] = useState("");

  const apply = (next: Settings) => {
    settingsRef.current = next;
    setSettings(next);
  };

  /* Last values the shell reported as persisted, so a rollback after several
     optimistic clicks restores disk instead of an earlier unpersisted click. */
  const persistedOffline = useRef(settings.offline);
  const persistedScope = useRef<CaptureScope>(settings.default_scope);
  const persistedLaunch = useRef(settings.launch_at_login);
  const persistedDisplay = useRef<number | null>(settings.fullscreen_display_id);
  const persistedMeetingSummary = useRef(settings.meeting_context_summary);
  /** Apply a profile the shell returned, so a later refused write restores the
   *  policy the shell actually holds. */
  const applyFromShell = (next: Settings) => {
    persistedOffline.current = next.offline;
    persistedScope.current = next.default_scope;
    persistedLaunch.current = next.launch_at_login;
    persistedDisplay.current = next.fullscreen_display_id;
    persistedMeetingSummary.current = next.meeting_context_summary;
    savedPolicyRef.current = {
      quota_gb: next.quota_gb,
      retention_days: next.retention_days,
    };
    apply(next);
  };

  /* R2 — the cap field's draft while it is being typed, and the reason a
     refused value was not saved. `null` means "show the saved cap". */
  const [capDraft, setCapDraft] = useState<string | null>(null);
  const [capNote, setCapNote] = useState<string | null>(null);
  /* R3 — the off-list draft while it is being typed; `null` shows the saved
     list joined so an unrelated toggle never drops an unsaved edit. */
  const [offListDraft, setOffListDraft] = useState<string | null>(null);
  const [storeNote, setStoreNote] = useState<{ tone: "ok" | "error"; message: string } | null>(null);
  const [offlineNote, setOfflineNote] = useState<string | null>(null);
  const [startupNote, setStartupNote] = useState<string | null>(null);
  const [scopeNote, setScopeNote] = useState<string | null>(null);
  const [displayNote, setDisplayNote] = useState<string | null>(null);
  const [meetingSummaryNote, setMeetingSummaryNote] = useState<string | null>(null);
  /* Monotonic per-click tokens: a late rejection may only roll back when no
     later write has been issued, even if that later write chose the same
     value again. */
  const offlineWriteSeq = useRef(0);
  const scopeWriteSeq = useRef(0);
  const launchWriteSeq = useRef(0);
  const displayWriteSeq = useRef(0);
  const meetingSummaryWriteSeq = useRef(0);
  /* Bumped after a successful clear so the mounted Memory section re-reads the
     store instead of keeping the deleted capture's id on screen. */
  const [memoryKey, setMemoryKey] = useState(0);

  /* Stable across renders: it closes over only `invokeTauriAsync` (a
     module-scope function that reads `window.__TAURI_INTERNALS__` on every
     call) and the `setStats` setter, so the focus listener registered once
     never reads a stale closure. */
  const refreshStats = useCallback(() => {
    const pending = invokeTauriAsync("capture_store_stats");
    if (!pending) {
      setStats({ count: 0, bytes: 0, oldest_ms: null });
      return;
    }
    pending.then(
      (raw) => setStats(normalizeStats(raw)),
      () => undefined,
    );
  }, []);

  /* The store policy updates optimistically, then persists the FULL object.
     If the shell rejects the write, the field it tried to change is restored
     to the last saved value and the row says why instead of showing a policy
     the store never received. A saved policy trims the store inside
     `set_settings`, so re-read the size line once the write resolves instead
     of leaving the old count beside the new cap. */
  const commitStorePolicy = async (patch: Partial<Settings>, failureLabel: string) => {
    const next = { ...settingsRef.current, ...patch };
    apply(next);
    setStoreNote(null);
    const write = invokeTauriAsync("set_settings", { settings: next });
    if (!write) return;
    try {
      await write;
      /* Confirm only the field this write changed, and only while the row
         still shows its value: a shell `settings:changed` for a newer profile
         can land before this promise resolves, and its other policy field is
         newer than this write's start snapshot. */
      const current = settingsRef.current;
      const confirmed: Partial<Pick<Settings, "quota_gb" | "retention_days">> = {};
      if ("quota_gb" in patch && current.quota_gb === next.quota_gb) {
        confirmed.quota_gb = next.quota_gb;
      }
      if ("retention_days" in patch && current.retention_days === next.retention_days) {
        confirmed.retention_days = next.retention_days;
      }
      if (Object.keys(confirmed).length > 0) {
        savedPolicyRef.current = { ...savedPolicyRef.current, ...confirmed };
      }
      refreshStats();
    } catch (error) {
      /* Restore only the field this write tried to change, and only while the
         row still shows the refused value: a newer pick wins over a stale
         rejection, and an earlier refused pick is never restored as saved. */
      const current = settingsRef.current;
      const saved = savedPolicyRef.current;
      const revert: Partial<Settings> = {};
      if ("quota_gb" in patch && current.quota_gb === patch.quota_gb) {
        revert.quota_gb = saved.quota_gb;
      }
      if ("retention_days" in patch && current.retention_days === patch.retention_days) {
        revert.retention_days = saved.retention_days;
      }
      if (Object.keys(revert).length > 0) apply({ ...current, ...revert });
      setStoreNote({
        tone: "error",
        message: `Couldn't save ${failureLabel} — ${settingsErrorMessage(error)}`,
      });
    }
  };

  const commitCap = () => {
    const raw = capDraft ?? String(settingsRef.current.quota_gb);
    const problem = capProblem(raw);
    if (problem) {
      setCapNote(problem);
      return;
    }
    setCapNote(null);
    setCapDraft(null);
    void commitStorePolicy({ quota_gb: Number(raw.trim()) }, "the storage cap");
  };

  /* R3 — the `Keep captures` window. Picking one persists `retention_days`
     through `set_settings`, with `Forever` sent as `null` so the shell stores
     the key's absence (`settings.rs:268-269`). */
  const commitRetention = (value: string) => {
    void commitStorePolicy(
      { retention_days: value === "forever" ? null : Number(value) },
      "the Keep captures window",
    );
  };

  /* The permission rows point at System Settings, so the answer changes while
     this window sits in the background — a tap refused for Screen Recording
     starts working the moment it is granted there. Re-read the shell's status
     on focus instead of keeping the "Not Granted" answer from when the window
     opened. */
  const refreshPermissions = useCallback(() => {
    getPermissionsStatus().then(setPermissions, () => undefined);
  }, []);

  /* The store changes while this window sits in the background — a capture's
     insert trims it, the tray forgets a day, or another window clears it — so
     the size line, the Memory list and the permission rows re-read the store
     when the shell reports the window focused (`tauri://focus` follows the OS
     window, including a title-bar click that never hands the webview DOM
     focus) instead of showing the snapshot from when the window opened. */
  useEffect(() => {
    let cancelled = false;
    let off: (() => void) | null = null;
    void (async () => {
      const unsubscribe = await listenTauri("tauri://focus", () => {
        if (!cancelled) {
          setMemoryKey((key) => key + 1);
          refreshStats();
          refreshPermissions();
        }
      });
      if (cancelled) unsubscribe();
      else off = unsubscribe;
    })();
    return () => {
      cancelled = true;
      off?.();
    };
  }, [refreshStats, refreshPermissions]);

  useEffect(() => {
    let cancelled = false;
    let off: (() => void) | null = null;
    void (async () => {
      const unsubscribe = await listenTauri<unknown>("settings:changed", (payload) => {
        if (!cancelled) applyFromShell(normalizeSettings(payload));
      });
      if (cancelled) unsubscribe();
      else off = unsubscribe;
    })();
    return () => {
      cancelled = true;
      off?.();
    };
  }, []);

  useEffect(() => {
    let active = true;

    const pendingSettings = invokeTauriAsync("get_settings");
    if (pendingSettings) {
      pendingSettings.then(
        (raw) => {
          if (!active) return;
          const next = normalizeSettings(raw);
          applyThemeClass(next.theme);
          applyFromShell(next);
        },
        () => undefined,
      );
    }

    const pendingStats = invokeTauriAsync("capture_store_stats");
    if (pendingStats) {
      pendingStats.then(
        (raw) => {
          if (active) setStats(normalizeStats(raw));
        },
        () => {
          if (active) setStats({ count: 0, bytes: 0, oldest_ms: null });
        },
      );
    } else {
      setStats({ count: 0, bytes: 0, oldest_ms: null });
    }

    const pendingDisplays = invokeTauriAsync("list_displays");
    if (pendingDisplays) {
      pendingDisplays.then(
        (raw) => {
          if (active) setDisplays(normalizeDisplays(raw));
        },
        () => {
          if (active) setDisplays([]);
        },
      );
    } else {
      setDisplays([]);
    }

    getPermissionsStatus().then(
      (status) => {
        if (active) setPermissions(status);
      },
      () => undefined,
    );

    return () => {
      active = false;
    };
  }, []);

  /* Optimistic write: apply locally (theme also hits the root immediately),
     then persist the FULL object so untouched fields survive the round-trip. */
  const setField = (patch: Partial<Settings>) => {
    const next = { ...settingsRef.current, ...patch };
    if (patch.theme) applyThemeClass(patch.theme);
    apply(next);
    invokeTauriAsync("set_settings", { settings: next })?.catch(() => undefined);
  };

  const commitOffList = () => {
    const raw = offListDraft ?? settingsRef.current.live_context.off_list.join(", ");
    setField({
      live_context: {
        ...settingsRef.current.live_context,
        off_list: parseOffList(raw),
      },
    });
    setOffListDraft(null);
  };

  /* Offline mode is a privacy promise ("nothing leaves this Mac"), so a
     rejected write must put the switch back and show the shell's reason
     rather than leaving it claiming network calls are blocked. */
  const commitOffline = async (next: boolean) => {
    if (next === settingsRef.current.offline) return;
    const seq = ++offlineWriteSeq.current;
    const nextSettings = { ...settingsRef.current, offline: next };
    apply(nextSettings);
    setOfflineNote(null);
    const write = invokeTauriAsync("set_settings", { settings: nextSettings });
    if (!write) return;
    try {
      await write;
      persistedOffline.current = next;
    } catch (error) {
      if (offlineWriteSeq.current !== seq) return;
      apply({ ...settingsRef.current, offline: persistedOffline.current });
      setOfflineNote(`Couldn't change Offline mode — ${settingsErrorMessage(error)}`);
    }
  };

  /* Launch at login also installs/removes the login agent inside the shell's
     `set_settings`. If that write is rejected, settings.json still has the old
     value, so roll the switch back and show the shell's reason rather than
     leaving it claiming a state that was never applied. */
  const commitLaunchAtLogin = async (next: boolean) => {
    if (next === settingsRef.current.launch_at_login) return;
    const seq = ++launchWriteSeq.current;
    const nextSettings = { ...settingsRef.current, launch_at_login: next };
    apply(nextSettings);
    setStartupNote(null);
    const write = invokeTauriAsync("set_settings", { settings: nextSettings });
    if (!write) return;
    try {
      await write;
      persistedLaunch.current = next;
    } catch (error) {
      // A newer click owns the switch now; a late rejection of this earlier
      // write must only roll back to the last value the shell persisted.
      if (launchWriteSeq.current !== seq) return;
      apply({ ...settingsRef.current, launch_at_login: persistedLaunch.current });
      setStartupNote(`Couldn't change Launch at login — ${settingsErrorMessage(error)}`);
    }
  };

  /* The meeting context summary switch persists through `set_settings`, then
     re-reads the shell's saved profile so the switch shows what survived the
     write. A rejected write restores the shell-confirmed value and shows the
     shell's refusal sentence rather than claiming the change was saved. */
  const commitMeetingContextSummary = async (next: boolean) => {
    if (next === settingsRef.current.meeting_context_summary) return;
    const seq = ++meetingSummaryWriteSeq.current;
    const nextSettings = { ...settingsRef.current, meeting_context_summary: next };
    apply(nextSettings);
    setMeetingSummaryNote(null);
    const write = invokeTauriAsync("set_settings", { settings: nextSettings });
    if (!write) return;
    try {
      await write;
    } catch (error) {
      if (meetingSummaryWriteSeq.current !== seq) return;
      apply({ ...settingsRef.current, meeting_context_summary: persistedMeetingSummary.current });
      setMeetingSummaryNote(`Couldn't change Meeting context summary — ${settingsErrorMessage(error)}`);
      return;
    }
    persistedMeetingSummary.current = next;
    const reload = invokeTauriAsync("get_settings");
    if (!reload) return;
    try {
      const raw = await reload;
      if (meetingSummaryWriteSeq.current !== seq) return;
      applyFromShell(normalizeSettings(raw));
    } catch {
      /* The write was accepted; keep the confirmed value if the re-read fails. */
    }
  };

  /* The default capture scope is wired into the next unboxed ask, so a
     rejected write must put the switch back and say why rather than leaving it
     claiming a scope the shell never stored. */
  const commitDefaultScope = async (next: CaptureScope) => {
    if (next === settingsRef.current.default_scope) return;
    const seq = ++scopeWriteSeq.current;
    const persistedAtClick = persistedScope.current;
    const nextSettings = { ...settingsRef.current, default_scope: next };
    apply(nextSettings);
    setScopeNote(null);
    const write = invokeTauriAsync("set_settings", { settings: nextSettings });
    // A null write only means there is no shell (browser preview), where the
    // optimistic update above is the intended local-only behaviour.
    if (!write) return;
    try {
      await write;
      persistedScope.current = next;
    } catch (error) {
      // A newer click owns the switch now; a late rejection of this earlier
      // write must not roll back a newer choice, even one to the same scope.
      if (scopeWriteSeq.current !== seq) return;
      // Another shell-confirmed save persisted this exact scope while this
      // write was pending, so the rejected request changed nothing visible.
      if (persistedScope.current === next && persistedAtClick !== next) return;
      apply({ ...settingsRef.current, default_scope: persistedScope.current });
      setScopeNote(`Couldn't change the default capture scope — ${settingsErrorMessage(error)}`);
    }
  };

  /* "Use for full screen" picks the display the "Whole screen" scope
     captures, so a rejected write must put the pressed display back and say
     why rather than leaving it claiming a display the shell never stored. */
  const commitFullscreenDisplay = async (next: number) => {
    if (next === settingsRef.current.fullscreen_display_id) return;
    const seq = ++displayWriteSeq.current;
    const persistedAtClick = persistedDisplay.current;
    const nextSettings = { ...settingsRef.current, fullscreen_display_id: next };
    apply(nextSettings);
    setDisplayNote(null);
    const write = invokeTauriAsync("set_settings", { settings: nextSettings });
    if (!write) return;
    try {
      await write;
      persistedDisplay.current = next;
    } catch (error) {
      if (displayWriteSeq.current !== seq) return;
      if (persistedDisplay.current === next && persistedAtClick !== next) return;
      apply({ ...settingsRef.current, fullscreen_display_id: persistedDisplay.current });
      setDisplayNote(`Couldn't change the full-screen display — ${settingsErrorMessage(error)}`);
    }
  };

  /* Push-to-talk rebinding is not optimistic: validate first, then persist the
     FULL object and only apply locally once the write resolves. */
  const commitHotkey = async (accel: string): Promise<HotkeyCommitResult> => {
    const validation = invokeTauriAsync("validate_hotkey", { accel });
    if (!validation) {
      return {
        ok: false,
        tone: "muted",
        message: "Saving a hotkey needs the desktop app — this preview can't validate or persist it.",
      };
    }
    try {
      await validation;
    } catch (error) {
      return { ok: false, tone: "error", message: hotkeyErrorMessage(error) };
    }
    const next = { ...settingsRef.current, ptt_hotkey: accel };
    const write = invokeTauriAsync("set_settings", { settings: next });
    if (!write) return { ok: false, tone: "muted", message: "Saving a hotkey needs the desktop app." };
    try {
      await write;
    } catch {
      return {
        ok: false,
        tone: "error",
        message: "Couldn't save that hotkey — your previous shortcut is unchanged.",
      };
    }
    applyFromShell(next);
    return { ok: true };
  };

  /* The dismiss key validates through its own command: captures, the PTT
     key, and mappability. Persisted non-optimistically like push-to-talk. */
  const commitDismissHotkey = async (accel: string): Promise<HotkeyCommitResult> => {
    const validation = invokeTauriAsync("validate_dismiss_hotkey", { accel });
    if (!validation) {
      return {
        ok: false,
        tone: "muted",
        message: "Saving a hotkey needs the desktop app — this preview can't validate or persist it.",
      };
    }
    try {
      await validation;
    } catch (error) {
      return { ok: false, tone: "error", message: hotkeyErrorMessage(error) };
    }
    const next = { ...settingsRef.current, dismiss_hotkey: accel };
    const write = invokeTauriAsync("set_settings", { settings: next });
    if (!write) return { ok: false, tone: "muted", message: "Saving a hotkey needs the desktop app." };
    try {
      await write;
    } catch {
      return {
        ok: false,
        tone: "error",
        message: "Couldn't save that hotkey — your previous shortcut is unchanged.",
      };
    }
    applyFromShell(next);
    return { ok: true };
  };

  const handleDeleteAll = () => {
    setConfirmOpen(false);
    setStoreNote(null);
    const pending = invokeTauriAsync("capture_delete_all");
    if (!pending) {
      setStoreNote({ tone: "ok", message: "This preview has no local store to change." });
      refreshStats();
      return;
    }
    pending.then(
      (raw) => {
        const cleared = parseClearedStore(raw);
        setStoreNote({
          tone: "ok",
          message: cleared ? clearedStoreNotice(cleared) : CLEAR_FALLBACK_NOTICE,
        });
        setMemoryKey((key) => key + 1);
        refreshStats();
      },
      () => {
        setStoreNote({ tone: "error", message: CLEAR_FAILED_NOTICE });
        /* clear_local_store deletes the captures first and marks notes one by
           one, so a failed clear can already have changed what memory holds;
           re-read it instead of keeping the pre-clear refs on screen. */
        setMemoryKey((key) => key + 1);
        refreshStats();
      },
    );
  };

  const openPane = (kind: PermissionKind) => {
    setPermissionNote("Opens System Settings — nothing changes here.");
    invokeTauriAsync("open_privacy_pane", { kind })?.catch(() => undefined);
  };

  const openTimeline = () => {
    invokeTauriAsync("show_timeline")?.catch(() => undefined);
  };

  const runOnboarding = () => {
    invokeTauriAsync("show_onboarding")?.catch(() => undefined);
  };

  const storeHelp =
    stats === null ? "Reading the local store…" : storeSummary(stats, settings.quota_gb);
  const pttHotkey = hotkeyKeycaps(settings.ptt_hotkey).join("");

  return (
    <div
      className={`mx-auto flex w-full max-w-[820px] flex-col gap-5 p-8${reducedMotion ? " reduced-motion" : ""}`}
    >
      <header className="flex flex-col gap-1">
        <span className="font-mono text-[11px] font-medium uppercase tracking-[0.09em] text-muted-foreground">
          Settings
        </span>
        <h1 className="font-ui text-[22px] font-bold leading-[1.2] tracking-[-0.02em] text-foreground">
          Settings.
        </h1>
        <p className="font-ui text-[14px] leading-[1.45] text-muted-foreground">
          What is stored, what is sent, and how to stop it.
        </p>
      </header>

      <OfflineBanner offline={settings.offline} />

      <Section id="privacy" title="Privacy">
        <div className="flex flex-col">
          <Row
            label="Offline mode — nothing leaves this Mac"
            help="Instant, no restart. The chip moves to offline everywhere."
            side={
              <Toggle
                label="Offline mode"
                on={settings.offline}
                onChange={(next) => void commitOffline(next)}
              />
            }
          />
          {offlineNote ? (
            <p role="alert" className="mt-1 font-ui text-[12px] leading-[1.5] text-destructive">
              {offlineNote}
            </p>
          ) : null}
          <Row
            label="Voice audio"
            help="Deleted about a minute after a session ends. There is no replay."
            side={<Tag tone="ok">Deleted ≈1 min</Tag>}
          />
          <Row
            label="Local store"
            help={
              <>
                {storeHelp}
                {stats !== null && stats.count > 0 ? (
                  <>
                    {" "}
                    <button
                      type="button"
                      onClick={openTimeline}
                      className={`font-ui text-[13px] font-medium text-muted-foreground underline decoration-border-strong underline-offset-2 transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:text-foreground ${FOCUS_RING}`}
                    >
                      Review captures →
                    </button>
                  </>
                ) : null}
                {capNote ? (
                  <>
                    {" "}
                    <span role="alert" className="mt-1 block text-destructive">
                      {capNote}
                    </span>
                  </>
                ) : null}
                {storeNote ? (
                  <span
                    role={storeNote.tone === "error" ? "alert" : "status"}
                    className={`mt-1 block ${storeNote.tone === "error" ? "text-destructive" : "text-muted-foreground"}`}
                  >
                    {storeNote.message}
                  </span>
                ) : null}
              </>
            }
            side={
              <>
                <div className="flex items-center gap-1">
                  <input
                    aria-label="Storage cap in GB"
                    inputMode="decimal"
                    spellCheck={false}
                    autoComplete="off"
                    value={capDraft ?? String(settings.quota_gb)}
                    onChange={(event) => {
                      setCapDraft(event.target.value);
                      setCapNote(null);
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        commitCap();
                      }
                    }}
                    className={`h-7 w-16 rounded-sm border border-border bg-card px-2 text-right font-mono text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
                  />
                  <span aria-hidden="true" className="font-ui text-[11px] text-muted-foreground">
                    GB
                  </span>
                </div>
                <button type="button" onClick={commitCap} className={CHANGE_BUTTON}>
                  Save cap
                </button>
                <div className="flex items-center gap-1">
                  <span aria-hidden="true" className="font-ui text-[11px] text-muted-foreground">
                    Keep
                  </span>
                  <select
                    aria-label="Keep captures"
                    value={retentionValue(settings.retention_days)}
                    onChange={(event) => commitRetention(event.target.value)}
                    className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
                  >
                    {retentionOptions(settings.retention_days).map((option) => (
                      <option key={option.value} value={option.value} disabled={option.disabled}>
                        {option.label}
                      </option>
                    ))}
                  </select>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    setStoreNote(null);
                    setConfirmOpen(true);
                  }}
                  className={DANGER_BUTTON}
                >
                  Delete all…
                </button>
              </>
            }
          />
          <Row
            label="Send diagnostics"
            help="Off. Crash reports stay on this Mac."
            side={<Tag>Off</Tag>}
          />
        </div>
      </Section>

      <Section
        id="live-context"
        title="Live context"
        description="Keeps the last minute of the frontmost window in memory on this Mac. Nothing is saved unless you ask."
      >
        <div className="flex flex-col">
          <Row
            label="Live context"
            help="Watching pauses with Pause captures, and stops on Low Power Mode or a sleeping display."
            side={
              <Toggle
                label="Live context"
                on={settings.live_context.enabled}
                onChange={(next) =>
                  setField({
                    live_context: { ...settingsRef.current.live_context, enabled: next },
                  })
                }
              />
            }
          />
          <Row
            label="Window"
            help="How much recent screen the buffer holds in memory. Older frames are dropped first."
            side={
              <select
                aria-label="Live context window"
                value={String(settings.live_context.window_secs)}
                onChange={(event) =>
                  setField({
                    live_context: {
                      ...settingsRef.current.live_context,
                      window_secs: Number(event.target.value),
                    },
                  })
                }
                className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
              >
                {liveContextWindowOptions(settings.live_context.window_secs).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            }
          />
          <Row
            label="Never watch these apps"
            help="Comma-separated app names. They never enter the buffer, whatever the switch says."
            side={
              <>
                <input
                  aria-label="Apps to never watch"
                  spellCheck={false}
                  autoComplete="off"
                  value={offListDraft ?? settings.live_context.off_list.join(", ")}
                  onChange={(event) => setOffListDraft(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      commitOffList();
                    }
                  }}
                  className={`h-7 w-48 rounded-sm border border-border bg-card px-2 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
                />
                <button type="button" onClick={commitOffList} className={CHANGE_BUTTON}>
                  Save apps
                </button>
              </>
            }
          />
        </div>
      </Section>

      <Section
        id="watch"
        title="Coach watch"
        description="How a nominated window is sampled and how its answers come back while you watch."
      >
        <div className="flex flex-col">
          <Row
            label="Answer mode"
            help="HUD draws the answer over the watched window; Voice speaks it and paints nothing."
            side={
              <Segmented
                ariaLabel="Watch answer mode"
                value={settings.watch.answer}
                onChange={(next) =>
                  setField({
                    watch: { ...settingsRef.current.watch, answer: next },
                  })
                }
                options={[
                  { value: "hud", label: "HUD" },
                  { value: "voice", label: "Voice" },
                ]}
              />
            }
          />
          <Row
            label="Frame budget"
            help="At most one frame this often; ticks between frames are dropped and counted."
            side={
              <select
                aria-label="Watch frame budget"
                value={String(settings.watch.interval_ms)}
                onChange={(event) =>
                  setField({
                    watch: {
                      ...settingsRef.current.watch,
                      interval_ms: Number(event.target.value),
                    },
                  })
                }
                className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
              >
                {watchIntervalOptions(settings.watch.interval_ms).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            }
          />
        </div>
      </Section>

      <Section id="startup" title="Startup">
        <div className="flex flex-col">
          <Row
            label="Launch at login"
            help="Ruoxi waits in the menu bar when you sign in. Development builds are never registered."
            side={
              <Toggle
                label="Launch at login"
                on={settings.launch_at_login}
                onChange={(next) => void commitLaunchAtLogin(next)}
              />
            }
          />
          {startupNote ? (
            <p role="alert" className="mt-1 font-ui text-[12px] leading-[1.5] text-destructive">
              {startupNote}
            </p>
          ) : null}
        </div>
      </Section>

      <Section id="voice" title="Voice and answers">
        <div className="flex flex-col">
          <HotkeyRow
            label="Push-to-talk hotkey"
            help="Hold to talk, release to send."
            prompt="Press the key you want to hold to talk"
            ariaLabel="Press the key you want to hold to talk. Modifiers optional. Escape cancels."
            value={settings.ptt_hotkey}
            onCommit={commitHotkey}
          />
          <HotkeyRow
            label="Dismiss hotkey"
            help="Hides the result panel. Esc stays reserved for stopping the read-aloud."
            prompt="Press the key that should dismiss the panel"
            ariaLabel="Press the key that should dismiss the panel. Modifiers optional. Escape cancels."
            value={settings.dismiss_hotkey}
            onCommit={commitDismissHotkey}
          />
          <p className="pt-1 font-ui text-[12px] leading-[1.5] text-muted-foreground">
            Applies on the next start.
          </p>
          <Row
            label="Read answers aloud"
            help="Esc always stops the audio."
            side={
              <Toggle
                label="Read answers aloud"
                on={settings.read_aloud}
                onChange={(next) => setField({ read_aloud: next })}
              />
            }
          />
          <Row
            label="Answer length"
            help="Short answers unless you pick Normal."
            side={
              <Segmented
                ariaLabel="Answer length"
                value={settings.answer_length}
                onChange={(next) => setField({ answer_length: next })}
                options={[
                  { value: "short", label: "Short" },
                  { value: "normal", label: "Normal" },
                ]}
              />
            }
          />
          <LiveConversationRows
            settings={settings}
            onChange={(patch) => setField(patch)}
          />
        </div>
      </Section>

      <Section
        id="annotations"
        title="Annotations"
        description="How answers draw on screen when they point at something."
      >
        <div className="flex flex-col">
          <Row
            label="Annotation colour"
            help="Used when an answer does not name a colour from the fixed palette."
            side={
              <select
                aria-label="Annotation colour"
                value={settings.annotation.color}
                onChange={(event) =>
                  setField({
                    annotation: {
                      ...settingsRef.current.annotation,
                      color: pick(ANNOTATION_COLORS, event.target.value, DEFAULT_ANNOTATION.color),
                    },
                  })
                }
                className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
              >
                {ANNOTATION_COLORS.map((token) => (
                  <option key={token} value={token}>
                    {ANNOTATION_COLOR_LABELS[token]}
                  </option>
                ))}
              </select>
            }
          />
          <Row
            label="Stroke width"
            help="Thin for underlines, medium for marks, thick for spotlights."
            side={
              <select
                aria-label="Annotation stroke width"
                value={settings.annotation.width}
                onChange={(event) =>
                  setField({
                    annotation: {
                      ...settingsRef.current.annotation,
                      width: pick(ANNOTATION_WIDTHS, event.target.value, DEFAULT_ANNOTATION.width),
                    },
                  })
                }
                className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
              >
                {ANNOTATION_WIDTHS.map((token) => (
                  <option key={token} value={token}>
                    {ANNOTATION_WIDTH_LABELS[token]}
                  </option>
                ))}
              </select>
            }
          />
          <Row
            label="Lifetime"
            help="How long a drawing stays before it fades out. ⌥⇧D clears it immediately."
            side={
              <select
                aria-label="Annotation lifetime"
                value={String(settings.annotation.ttl_ms)}
                onChange={(event) =>
                  setField({
                    annotation: {
                      ...settingsRef.current.annotation,
                      ttl_ms: normalizeAnnotation({
                        ...settingsRef.current.annotation,
                        ttl_ms: Number(event.target.value),
                      }).ttl_ms,
                    },
                  })
                }
                className={`h-7 rounded-sm border border-border bg-card px-1 font-ui text-[11px] text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus:border-primary ${FOCUS_RING}`}
              >
                {annotationLifetimeOptions(settings.annotation.ttl_ms).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            }
          />
        </div>
      </Section>

      <ModelsSection
        offline={settings.offline}
        onTurnOffOffline={() => setField({ offline: false })}
        brain={
          <BrainSidecarRows
            sidecarCommand={settings.sidecar_command}
            sidecarArgs={settings.sidecar_args}
            onSaved={applyFromShell}
          />
        }
      />
      <MemorySection refreshKey={memoryKey} />

      <Section
        id="notes"
        title="Meetings"
        description="A meeting is transcribed on this Mac. What it writes down goes into your own Obsidian vault."
      >
        <VaultRow vaultPath={settings.vault_path} onSaved={applyFromShell} />
        <Row
          label="Meeting context summary"
          help="When a meeting stops, ask the brain for a grounded Summary, Decisions and Action items; off writes the flat transcript note."
          side={
            <Toggle
              label="Meeting context summary"
              on={settings.meeting_context_summary}
              onChange={(next) => void commitMeetingContextSummary(next)}
            />
          }
        />
        {meetingSummaryNote ? (
          <p role="alert" className="mt-1 font-ui text-[12px] leading-[1.5] text-destructive">
            {meetingSummaryNote}
          </p>
        ) : null}
      </Section>

      <Section id="displays" title="Displays">
        <div className="flex flex-col gap-3">
          <Row
            label="Full-screen capture"
            help="Which display the whole-screen scope uses."
            side={<Tag>{displays === null ? "…" : `${displays.length} Connected`}</Tag>}
          />
          {displays !== null && displays.length === 0 ? (
            <p className="font-ui text-[12px] leading-[1.5] text-muted-foreground">No displays found.</p>
          ) : null}
          {displays !== null && displays.length > 0 ? (
            <div className="flex flex-col gap-2">
              {displays.map((display, index) => {
                const displayNumber = Number(display.id);
                const valid = Number.isInteger(displayNumber) && display.id.trim() !== "";
                const picked = valid && settings.fullscreen_display_id === displayNumber;
                return (
                  <AppRow
                    key={display.id || String(index)}
                    mark={String(index + 1)}
                    name={display.name || "Display"}
                    caption={displayCaption(display)}
                    side={
                      <button
                        type="button"
                        aria-pressed={picked}
                        disabled={!valid}
                        onClick={() => void commitFullscreenDisplay(displayNumber)}
                        className={PICK_BUTTON}
                      >
                        Use for full screen
                      </button>
                    }
                  />
                );
              })}
            </div>
          ) : null}
          {displayNote ? (
            <p role="alert" className="mt-1 font-ui text-[12px] leading-[1.5] text-destructive">
              {displayNote}
            </p>
          ) : null}
        </div>
        <div className="flex flex-col">
          <Row
            label="Result panel"
            help="Where the floating panel appears. Near the capture keeps it beside what you pointed at."
            side={
              <Segmented
                ariaLabel="Panel placement"
                value={settings.panel_placement}
                onChange={(next) => setField({ panel_placement: next })}
                options={[
                  { value: "near", label: "Near the capture" },
                  { value: "fixed", label: "Fixed position" },
                  { value: "custom", label: "Where I put it" },
                ]}
              />
            }
          />
          {settings.panel_placement === "fixed" ? (
            <Row
              label="Fixed corner"
              help="Where it sits when it is not following a capture."
              side={<AnchorPicker value={settings.panel_anchor} onChange={(next) => setField({ panel_anchor: next })} />}
            />
          ) : settings.panel_placement === "custom" ? (
            <p className="pt-1 font-ui text-[12px] leading-[1.5] text-muted-foreground">
              Drag the mini mark anywhere on screen.
            </p>
          ) : null}
          <Row
            label="Open captures as"
            help="Captures open as the small mark; click it to read the answer."
            side={
              <Segmented
                ariaLabel="Open captures as"
                value={settings.panel_open_as}
                onChange={(next) => setField({ panel_open_as: next })}
                options={[
                  { value: "mini", label: "Mini" },
                  { value: "panel", label: "Panel" },
                ]}
              />
            }
          />
          <Row
            label="Default capture scope"
            help={`What ${pttHotkey} captures when you do not box anything.`}
            side={
              <Segmented
                ariaLabel="Default capture scope"
                value={settings.default_scope}
                onChange={(next) => void commitDefaultScope(next)}
                options={[
                  { value: "window", label: "Active window" },
                  { value: "fullscreen", label: "Whole screen" },
                ]}
              />
            }
          />
          {scopeNote ? (
            <p role="alert" className="mt-1 font-ui text-[12px] leading-[1.5] text-destructive">
              {scopeNote}
            </p>
          ) : null}
        </div>
      </Section>

      <Section id="appearance" title="Appearance" description="Both themes use the same components.">
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap gap-3" role="group" aria-label="Theme">
            <ThemeSwatch
              selected={settings.theme === "dawn"}
              label="Light Mode"
              caption="Cool paper canvas, dawn-blue accent"
              preview={DAWN_PREVIEW}
              onSelect={() => setField({ theme: "dawn" })}
            />
            <ThemeSwatch
              selected={settings.theme === "night"}
              label="Dark Mode"
              caption="Deep night-blue, brighter blue accent"
              preview={NIGHT_PREVIEW}
              onSelect={() => setField({ theme: "night" })}
            />
            <ThemeSwatch
              selected={settings.theme === "system"}
              label="Follow System Settings"
              caption="Switches with macOS appearance"
              preview={SYSTEM_PREVIEW}
              onSelect={() => setField({ theme: "system" })}
            />
          </div>
          <p className="font-ui text-[12px] leading-[1.5] text-muted-foreground">
            Ruoxi follows the system by default.
          </p>
        </div>
      </Section>

      <Section id="access" title="Access" description="Revoking one shows which features stop.">
        <div className="flex flex-col">
          {PERMISSION_ROWS.map((row) => {
            const granted = permissionGranted(row.kind, permissions);
            return (
              <Row
                key={row.kind}
                label={row.name}
                help={row.help}
                side={
                  <>
                    <Tag tone={granted ? "ok" : "neutral"}>{granted ? "Granted" : "Not Granted"}</Tag>
                    <button type="button" onClick={() => openPane(row.kind)} className={PERMISSION_ACTION_BUTTON}>
                      {granted ? "Revoke" : "Grant"}
                    </button>
                  </>
                }
              />
            );
          })}
          <div className="flex flex-wrap items-center gap-3 pt-4">
            <button type="button" onClick={runOnboarding} className={SECONDARY_BUTTON}>
              Run setup again
            </button>
            <span aria-live="polite" className="font-ui text-[12px] leading-[1.5] text-muted-foreground">
              {permissionNote}
            </span>
          </div>
        </div>
      </Section>

      <section
        id="about"
        className="scroll-mt-24 flex items-start gap-4 rounded-xl border border-border bg-card p-5"
      >
        <span
          aria-hidden="true"
          className="h-11 w-11 flex-none rounded-xl bg-gradient-to-br from-primary to-primary-active shadow-e1"
        />
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          <span className="font-ui text-[17px] font-semibold leading-[1.3] tracking-[-0.01em] text-foreground">
            Ruoxi
          </span>
          <p className="font-ui text-[13px] leading-[1.45] text-muted-foreground">
            A menu-bar assistant for macOS and Windows. Open source, MIT.
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <span className="font-mono text-[11px] font-medium text-foreground">M0 · v0.1</span>
            <span className="font-mono text-[11px] font-medium text-muted-foreground">Local-first</span>
          </div>
        </div>
      </section>

      {confirmOpen ? (
        <ConfirmDeleteDialog
          count={stats?.count ?? 0}
          onCancel={() => setConfirmOpen(false)}
          onConfirm={handleDeleteAll}
        />
      ) : null}
    </div>
  );
}
