/**
 * What the panel draws about a meeting (R9 of `docs/prd/meeting-secretary.md`).
 *
 * The shape is `meeting_recorder::MeetingState`: the shell's `MeetingIndicator`
 * flattened into one object, plus the `label` both surfaces say it in. The words
 * are the shell's — the panel renders them, it never composes its own — so the
 * tray and the panel cannot disagree about whether a call is being recorded.
 */
export type MeetingState = {
  active: boolean;
  id: string;
  title: string;
  rule: string;
  started_ms: number;
  ended_ms: number | null;
  transcript_chunks: number;
  label: string;
  /** Which sides of the call are heard, in the shell's words (R3): "Microphone
   *  + call audio", or "Microphone only — allow Screen Recording". */
  sources: string;
  /** The stop accelerator the shell registered, formatted for the keys a person
   *  sees: a rebound dismiss hotkey is not hidden behind the default ⌥⇧D. */
  shortcut: string;
};

/** Nothing is recording: what the panel shows before a meeting and after one. */
export const IDLE_MEETING: MeetingState = {
  active: false,
  id: "",
  title: "",
  rule: "",
  started_ms: 0,
  ended_ms: null,
  transcript_chunks: 0,
  label: "Not recording",
  sources: "",
  shortcut: "⌥⇧D",
};

/** The clock the shortcuts actually carry (`DISMISS_ACCELERATOR` = ⌥⇧D). */
export const MEETING_STOP_KEY = "⌥⇧D";

const SHORTCUT_MODIFIER_GLYPHS: Record<string, string> = {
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

/** A Tauri accelerator (`Alt+Shift+M`) as the keys a person reads (`⌥⇧M`). */
export function formatMeetingStopKey(accelerator: unknown): string {
  const raw = typeof accelerator === "string" ? accelerator.trim() : "";
  const parts = raw
    .split("+")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  if (parts.length === 0) return MEETING_STOP_KEY;
  return parts.map((part) => SHORTCUT_MODIFIER_GLYPHS[part.toLowerCase()] ?? part).join("");
}

function asNumber(raw: unknown, fallback: number): number {
  return typeof raw === "number" && Number.isFinite(raw) ? raw : fallback;
}

function asText(raw: unknown, fallback: string): string {
  return typeof raw === "string" ? raw : fallback;
}

/** The shell's answer, read defensively: a preview with no shell is idle. */
export function normalizeMeeting(raw: unknown): MeetingState {
  if (!raw || typeof raw !== "object") return IDLE_MEETING;
  const record = raw as Record<string, unknown>;
  return {
    active: record.active === true,
    id: asText(record.id, ""),
    title: asText(record.title, ""),
    rule: asText(record.rule, ""),
    started_ms: asNumber(record.started_ms, 0),
    ended_ms: typeof record.ended_ms === "number" ? record.ended_ms : null,
    transcript_chunks: asNumber(record.transcript_chunks, 0),
    label: asText(record.label, IDLE_MEETING.label),
    sources: asText(record.sources, ""),
    shortcut: formatMeetingStopKey(record.shortcut),
  };
}

/** How long the call has run: to its end once it ended, to `now` while it runs. */
export function meetingElapsedSeconds(meeting: MeetingState, now: number): number {
  if (meeting.started_ms <= 0) return 0;
  const until = meeting.ended_ms ?? now;
  return Math.max(0, Math.floor((until - meeting.started_ms) / 1000));
}

/** `m:ss` for an hour or less, `h:mm:ss` past it — the way a call's clock reads. */
export function formatElapsed(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  const mmss = `${hours > 0 ? String(minutes).padStart(2, "0") : minutes}:${String(rest).padStart(2, "0")}`;
  return hours > 0 ? `${hours}:${mmss}` : mmss;
}
