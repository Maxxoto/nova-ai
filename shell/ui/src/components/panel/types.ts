export type PanelState =
  | "idle"
  | "ask"
  | "listening"
  | "transcribing"
  | "thinking"
  | "speaking"
  | "streaming"
  | "complete"
  | "error"
  | "degraded";

export type NetState = "online" | "local_only" | "offline";

export const PANEL_STATES: PanelState[] = [
  "idle",
  "ask",
  "listening",
  "transcribing",
  "thinking",
  "speaking",
  "streaming",
  "complete",
  "error",
  "degraded",
];

/** The OD's four canonical states; the finer `PanelState` phase collapses onto one. */
export type CanonicalState = "idle" | "listening" | "thinking" | "answered";

/** `PHASE_STATE` from the OD (capture-and-ask.frag:440), extended to every phase. */
export const CANONICAL_STATE: Record<PanelState, CanonicalState> = {
  idle: "idle",
  ask: "idle",
  listening: "listening",
  transcribing: "thinking",
  thinking: "thinking",
  speaking: "answered",
  streaming: "thinking",
  complete: "answered",
  error: "idle",
  degraded: "idle",
};

export function canonicalStateOf(state: PanelState): CanonicalState {
  return CANONICAL_STATE[state];
}

export type CaptureScope = "region" | "window" | "screen";

/** R6 of `docs/prd/live-companion.md`: the context row for an answer the shell
    read from the live buffer — the window and the seconds it used. The shell
    composes the words, so the panel and the answer name the same window; the
    panel draws the row it is handed instead of a capture it never had. */
export type ContextRowInfo = { live: boolean; label: string };

export function isContextRowInfo(v: unknown): v is ContextRowInfo {
  if (!v || typeof v !== "object") return false;
  const row = v as { live?: unknown; label?: unknown };
  return (
    typeof row.live === "boolean" &&
    typeof row.label === "string" &&
    row.label.trim().length > 0
  );
}

export type CaptureInfo = {
  id: string;
  time: string;
  scope: CaptureScope;
  width: number;
  height: number;
};

export const NET_STATES: NetState[] = ["online", "local_only", "offline"];

export function isPanelState(v: string | null): v is PanelState {
  return v !== null && (PANEL_STATES as string[]).includes(v);
}

export function isNetState(v: string | null): v is NetState {
  return v !== null && (NET_STATES as string[]).includes(v);
}
