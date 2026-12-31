export type PanelState =
  | "idle"
  | "ask"
  | "listening"
  | "transcribing"
  | "thinking"
  | "speaking"
  | "streaming"
  | "complete"
  | "aborted"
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
  "aborted",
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
  aborted: "answered",
  error: "idle",
  degraded: "idle",
};

export function canonicalStateOf(state: PanelState): CanonicalState {
  return CANONICAL_STATE[state];
}

export type CaptureScope = "region" | "window" | "screen";

export type CaptureInfo = {
  id: string;
  time: string;
  scope: CaptureScope;
  width: number;
  height: number;
};

/** Which half of the resting state the brain link is in (RFC-0016 §5): a
 *  retry is still scheduled, or the restart budget is spent. It is the link's
 *  property, not a `PanelState`, so an answer on screen stays readable. */
export type RestingPhase = "restarting" | "stopped";

export const RESTING_PHASES: RestingPhase[] = ["restarting", "stopped"];

export const NET_STATES: NetState[] = ["online", "local_only", "offline"];

export function isPanelState(v: string | null): v is PanelState {
  return v !== null && (PANEL_STATES as string[]).includes(v);
}

export function isNetState(v: string | null): v is NetState {
  return v !== null && (NET_STATES as string[]).includes(v);
}

export function isRestingPhase(v: string | null): v is RestingPhase {
  return v !== null && (RESTING_PHASES as string[]).includes(v);
}

/** One executed step of a research job, as the shell reports it (`panel:tool_step`). */
export type ResearchStep = { step: number; of: number; tool: string };

/** What the panel knows about the running research job: the shell owns it, the
    panel only renders it (`docs/prd/research-assistant.md` R6). `aborted` is the
    job stopped by Esc, whose findings stay on screen. */
export type ResearchView = { plan: string[]; step: ResearchStep | null; aborted: boolean };

/** R2 of `docs/prd/live-conversation.md`: the shell's live-session state.
 *  The session itself lives in the shell process, so collapsing or hiding the
 *  panel never changes it. */
export type LiveSessionState = "idle" | "connecting" | "live" | "stopped" | "error";

export const LIVE_SESSION_STATES: LiveSessionState[] = [
  "idle",
  "connecting",
  "live",
  "stopped",
  "error",
];

export function isLiveSessionState(v: string | null): v is LiveSessionState {
  return v !== null && (LIVE_SESSION_STATES as string[]).includes(v);
}
