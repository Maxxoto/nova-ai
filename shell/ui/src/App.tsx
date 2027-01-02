import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { IDLE_CONCEPTS, TRAY_STATES } from "./tray-icons";
import ConceptCard from "./components/ConceptCard";
import MenuBar from "./components/MenuBar";
import OnboardingRitual from "./components/onboarding/OnboardingRitual";
import { parseRitualStep } from "./components/onboarding/types";
import type { RitualStep } from "./components/onboarding/types";
import CaptureOverlay from "./components/overlay/CaptureOverlay";
import type { OverlaySelection } from "./components/overlay/CaptureOverlay";
import MeetingPrompt from "./components/meeting/MeetingPrompt";
import type { MeetingPromptOffer } from "./components/meeting/MeetingPrompt";
import MeetingPill from "./components/meeting/MeetingPill";
import type { MeetingPillState } from "./components/meeting/MeetingPill";
import CaptureNote from "./components/meeting/CaptureNote";
import { IDLE_MEETING, normalizeMeeting } from "./components/panel/meeting";
import type { MeetingState } from "./components/panel/meeting";
import MiniMark from "./components/panel/MiniMark";
import { PAUSED_WORDS } from "./components/panel/paused";
import ResultPanel from "./components/panel/ResultPanel";
import type { LivePhase, LiveTurn } from "./components/panel/LiveConversationView";
import { isLiveSessionState, isNetState, isPanelState, isRestingPhase, NET_STATES, PANEL_STATES } from "./components/panel/types";
import type { CaptureInfo, CaptureScope, LiveSessionState, NetState, PanelState, ResearchStep, ResearchView, RestingPhase } from "./components/panel/types";
import Section from "./components/Section";
import SettingsWindow from "./components/settings/SettingsWindow";
import StateSet from "./components/StateSet";
import TimelineView from "./components/timeline/TimelineView";
import TemplateCompare from "./components/TemplateCompare";
import TrayMark from "./components/TrayMark";
import { invokeTauri, invokeTauriAsync, listenTauri } from "./tauri";
import type { TauriUnlisten } from "./tauri";

const SHIPPED_IDLE = IDLE_CONCEPTS[1]; /* board record — the tray's resting mark is the v4 capture frame */
const MAX_LIVE_TURNS = 200;

/** The refusal `BrainLink::send` returns before it queues anything while the
 *  link is down (`shell/src-tauri/src/brain.rs:52-58`). A rejection carrying it
 *  is the app's own dead child process, not a model or a key: RFC-0016 §5 keeps
 *  `is_online()` the send-time truth, so the panel reads it off the refusal. */
const LINK_REFUSAL = "brain offline";

function isLinkRefusal(reason: unknown): boolean {
  const text =
    typeof reason === "string"
      ? reason
      : reason instanceof Error
        ? reason.message
        : typeof reason === "object" && reason !== null && "message" in reason
          ? String((reason as { message?: unknown }).message ?? "")
          : "";
  /* An exact match, not a substring: only this string is the link's own
     refusal, and a model or key failure whose prose happens to contain the
     words must keep the error banner that sends a person to look at it. */
  return text.trim().toLowerCase() === LINK_REFUSAL;
}

type CapturePayload = {
  id: string;
  at_ms?: number;
  time?: string;
  scope?: string;
  width?: number;
  height?: number;
};
type CaptureSkippedPayload = { reason?: string };
type TranscriptPayload = { text: string };
type TokenPayload = { delta: string };
type CompletePayload = {
  answer: string;
  live_source?: { window?: string; seconds?: number; refs?: string[]; context_row?: string };
};
type ErrorPayload = { message: string };
type ResearchPlanPayload = { questions?: string[] };
type ToolStepPayload = { step?: number; of?: number; tool?: string };
type AbortedPayload = { answer?: string };
type LiveStatePayload = { state?: unknown; room?: unknown; error?: unknown; muted?: unknown };
type LiveLevelPayload = { mic?: unknown };
type LivePhasePayload = { phase?: unknown };
type LiveTurnPayload = { role?: unknown; text?: unknown; at?: unknown; citations?: unknown };

function isLivePhase(value: unknown): value is LivePhase {
  return value === "listening" || value === "thinking" || value === "speaking";
}

/** R2 of `docs/prd/live-conversation.md`: adopt the shell's `live:state`
 *  payload (`{ state, room, error, muted }`) with a conservative fallback. */
function parseLiveSession(raw: unknown): {
  state: LiveSessionState;
  error: string | null;
  muted: boolean;
} {
  const record = raw && typeof raw === "object" ? (raw as LiveStatePayload) : {};
  const state =
    typeof record.state === "string" && isLiveSessionState(record.state) ? record.state : null;
  const error =
    typeof record.error === "string" && record.error.trim().length > 0
      ? record.error.trim()
      : null;
  return { state: state ?? "idle", error, muted: record.muted === true };
}

function liveRefusal(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error.trim();
  if (error && typeof error === "object" && typeof (error as { message?: unknown }).message === "string") {
    const message = (error as { message: string }).message.trim();
    if (message) return message;
  }
  return "Ruoxi could not start the live conversation.";
}

function formatHHMM(atMs: number): string {
  const d = new Date(atMs);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

const SCOPE_DIM: Record<CaptureScope, { width: number; height: number }> = {
  region: { width: 412, height: 96 },
  window: { width: 1440, height: 900 },
  screen: { width: 2560, height: 1600 },
};

const HOTKEY_MODIFIER_GLYPHS: Record<string, string> = {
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

function formatHotkey(accelerator: unknown): string {
  const raw = typeof accelerator === "string" ? accelerator.trim() : "";
  const parts = raw.split("+").map((part) => part.trim()).filter((part) => part.length > 0);
  if (parts.length === 0) return "⌥⇧V";
  return parts.map((part) => HOTKEY_MODIFIER_GLYPHS[part.toLowerCase()] ?? part).join("");
}

function readScope(raw: unknown): CaptureScope {
  if (raw === "window") return "window";
  if (raw === "screen" || raw === "fullscreen") return "screen";
  return "region";
}

/** Map the settings `offline` toggle onto the design's net semantics. Per OD
 *  (components.css:296-300): `online` = requests may reach the cloud,
 *  `local_only` = the cloud is switched off, `offline` = no network at all.
 *  The toggle turns the cloud *off*, so ON → `local_only`; OFF → `online`. */
function netFromOffline(offline: boolean): NetState {
  return offline ? "local_only" : "online";
}

/** The pulsing cloud chip is live egress — in flight while the model thinks or
 *  writes (OD `data-inflight`, components.css:296-300). */
function isInflight(state: PanelState): boolean {
  return state === "thinking" || state === "streaming";
}

function parseDimension(raw: string | null, fallback: number): number {
  if (raw === null) return fallback;
  const value = Number(raw);
  return Number.isFinite(value) && value > 0 ? Math.round(value) : fallback;
}

const THEMES = ["system", "dawn", "night"] as const;
type ThemeName = (typeof THEMES)[number];

/** Cross-window event: the Settings window fires it so the root theme effect
 *  can re-bind its `prefers-color-scheme` listener after a manual pick. */
const THEME_EVENT = "ruoxi:theme";

function readTheme(raw: unknown): ThemeName {
  if (raw && typeof raw === "object") {
    const value = (raw as { theme?: unknown }).theme;
    if (typeof value === "string" && (THEMES as readonly string[]).includes(value)) return value as ThemeName;
  }
  return "system";
}

/** Dev QA static selection for `?view=overlay&sel=x,y,w,h`; undefined when absent/invalid. */
function parseOverlaySelection(raw: string | null): OverlaySelection | undefined {
  if (!raw) return undefined;
  const parts = raw.split(",").map((n) => Number(n));
  if (parts.length !== 4 || parts.some((n) => !Number.isFinite(n))) return undefined;
  const [x, y, w, h] = parts;
  return { x, y, w, h };
}

/** Panel presentation: the full surface, or the collapsed 44px disc. */
type PanelMode = "panel" | "mini";

function readPanelMode(raw: string | null): PanelMode {
  return raw === "mini" ? "mini" : "panel";
}

const DEMO_ANSWER =
  "Here's what the capture shows: the test suite is failing on the **sidecar handshake** — the JSON-RPC read loop times out before the first ping returns. Same class as the earlier respawn failure, which points at the supervisor's **restart backoff** rather than the protocol itself.";

const DEMO_CAPTURE: CaptureInfo = {
  id: "cap_20250923140200",
  time: "14:02",
  scope: "region",
  width: 412,
  height: 96,
};

const DEMO_TRANSCRIPT = "explain this simply";

/** Dev QA (`?meeting=<title>`): the panel with a call recording. In the app the
 *  shell sends the words — `MeetingIndicator::label` — and this constant is the
 *  harness's stand-in, like `DEMO_ANSWER`. The start is fixed so a capture shows
 *  one moment instead of racing the wall clock. */
const DEMO_MEETING_STARTED_MS = 1_700_000_000_000;

/** The sub-questions a research job writes before its first search. In the app
 *  the plan arrives on `panel:research_plan`; here it is the harness's stand-in. */
const DEMO_RESEARCH_PLAN = [
  "What did RFC-0009 change about web tools while offline?",
  "Which release notes name the fetch byte cap?",
  "What did the sidecar's step budget look like before this job?",
];

/** The finished brief. Its Sources list is the provenance the citation guard
 *  demands — each finding names the page it came from (`docs/prd/research-assistant.md`
 *  R5), so the deep link and the finding stay in the same paragraph. */
const DEMO_RESEARCH_BRIEF =
  "**Summary.** RFC-0009 made the kill switch cover tools, not just the model: with offline mode on, the sidecar never registers **web_search** or **web_fetch**, so a job started offline has nothing to search with.\n" +
  "**Fetch limits.** One source is read up to 2 MB, and every hop of a redirect has to resolve to a public http(s) address.\n" +
  "**Step budget.** A research job runs 12 steps of its own; a panel ask still stops at 3.\n" +
  "Sources: rfc/0009-offline-mode.md · github.com/Maxxoto/nova-ai/pull/78 · src/app/interfaces/sidecar/research.py";

/** Dev QA (`?research=plan|brief`): a research job in the panel. The shell owns
 *  the job and reports each step; the query only supplies what it would report. */
function readResearchView(params: URLSearchParams): { view: ResearchView | null; brief: boolean } {
  const kind = params.get("research");
  if (kind !== "plan" && kind !== "brief") return { view: null, brief: false };
  const step = parseDimension(params.get("research_step"), 5);
  const of = parseDimension(params.get("research_of"), 12);
  const tool = params.get("research_tool") ?? "web_fetch";
  if (kind === "brief") {
    return { view: { plan: DEMO_RESEARCH_PLAN, step: { step: of, of, tool }, aborted: false }, brief: true };
  }
  return { view: { plan: DEMO_RESEARCH_PLAN, step: { step, of, tool }, aborted: false }, brief: false };
}

const GALLERY: { state: PanelState; net: NetState }[] = [
  { state: "thinking", net: "local_only" },
  { state: "streaming", net: "online" },
  { state: "complete", net: "local_only" },
  { state: "speaking", net: "local_only" },
  { state: "error", net: "offline" },
  { state: "degraded", net: "offline" },
];

function PanelStage({
  label,
  dark = false,
  children,
}: {
  label: string;
  dark?: boolean;
  children: ReactNode;
}) {
  return (
    <div className={`flex flex-col gap-2 rounded-xl border border-border p-4 ${dark ? "dark bg-background" : "bg-muted"}`}>
      <span className="font-mono text-[11px] text-muted-foreground">{label}</span>
      <div className="flex flex-1 justify-center py-4">{children}</div>
    </div>
  );
}

function DemoChip({
  active = false,
  onClick,
  children,
}: {
  active?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`rounded-pill border px-3 py-1.5 font-mono text-[11px] transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring ${
        active ? "border-primary bg-primary-soft text-foreground" : "border-border bg-card text-muted-foreground hover:bg-muted"
      }`}
    >
      {children}
    </button>
  );
}

function DismissedStage({ onShow }: { onShow: () => void }) {
  return (
    <div className="flex min-h-[200px] flex-col items-center justify-center gap-3">
      <span className="font-companion text-[13px] font-semibold text-muted-foreground">panel dismissed — Esc works</span>
      <button
        type="button"
        onClick={onShow}
        className="rounded-pill border border-border bg-card px-3 py-1.5 font-ui text-[13px] font-semibold transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-muted focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
      >
        show again
      </button>
    </div>
  );
}

function ReducedMotionToggle({
  on,
  onChange,
}: {
  on: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className="flex items-center gap-2.5 rounded-pill border border-border bg-card py-1.5 pl-3 pr-2.5 shadow-e1 transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:border-border-strong focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
    >
      <span className="font-ui text-[13px] font-semibold text-foreground">reduced motion</span>
      <span
        className={`relative inline-block rounded-pill transition-colors duration-[80ms] ${
          on ? "bg-primary" : "bg-muted"
        }`}
        style={{ height: 18, width: 32 }}
      >
        <span
          className="absolute top-0.5 h-3.5 w-3.5 rounded-pill bg-card shadow-e1 transition-all duration-[80ms]"
          style={{ left: on ? 16 : 2 }}
        />
      </span>
    </button>
  );
}

export default function App() {
  const params = new URLSearchParams(window.location.search);
  const [reducedMotion, setReducedMotion] = useState(false);
  const [mode, setMode] = useState<PanelMode>(() => readPanelMode(params.get("mode")));
  const [panelState, setPanelState] = useState<PanelState>("thinking");
  const [panelNet, setPanelNet] = useState<NetState>("local_only");
  const [panelVisible, setPanelVisible] = useState(true);
  const [liveState, setLiveStateRaw] = useState<PanelState>("idle");
  /* RFC-0031: the shell's refusal sentence carried from `panel:error` into
     the error banner; null falls back to the generic model-error copy. */
  const [liveErrorMessage, setLiveErrorMessage] = useState<string | null>(null);
  /* Every transition out of the error state drops the carried refusal, so a
     later ask can never inherit an earlier model's sentence. */
  const setLiveState = (next: PanelState, message: string | null = null) => {
    setLiveErrorMessage(next === "error" ? message : null);
    setLiveStateRaw(next);
  };
  const [liveAnswer, setLiveAnswer] = useState("");
  const liveAnswerRef = useRef("");
  liveAnswerRef.current = liveAnswer;
  /* R5 of `docs/prd/live-companion.md`: the frames this answer was read
     from, named but never carried. The panel keeps them so a save records
     which frames the answer used. */
  const [liveRefs, setLiveRefs] = useState<string[]>([]);
  /* R6 of `docs/prd/live-companion.md`: the context row's words while the
     answer came from the live buffer — e.g. `Terminal — last 40 s`. */
  const [liveContextRow, setLiveContextRow] = useState<string>("");
  const [liveTranscript, setLiveTranscript] = useState("");
  const [liveCapture, setLiveCapture] = useState<CaptureInfo | undefined>(undefined);
  const [liveCaptureSkipped, setLiveCaptureSkipped] = useState<string | null>(null);
  const [liveResearch, setLiveResearch] = useState<ResearchView | null>(null);
  const [liveNet, setLiveNet] = useState<NetState>("local_only");
  const [liveOffline, setLiveOffline] = useState(true);
  const [livePaused, setLivePaused] = useState(false);
  const [hotkeyLabel, setHotkeyLabel] = useState("⌥⇧V");
  const [liveMeeting, setLiveMeeting] = useState<MeetingState>(IDLE_MEETING);
  /* R2 of `docs/prd/live-conversation.md`: the shell owns the live session and
     reports it as `live:state`; collapsing the panel leaves it running. */
  const [liveSession, setLiveSession] = useState<LiveSessionState>("idle");
  const [liveSessionError, setLiveSessionError] = useState<string | null>(null);
  const [liveMicLevel, setLiveMicLevel] = useState(0);
  const [livePhase, setLivePhase] = useState<LivePhase>("listening");
  const [liveTurns, setLiveTurns] = useState<LiveTurn[]>([]);
  const [liveMuted, setLiveMuted] = useState(false);
  const [liveStartedAt, setLiveStartedAt] = useState<number | null>(null);
  const [liveEndedAt, setLiveEndedAt] = useState<number | null>(null);
  const [liveEndedDismissed, setLiveEndedDismissed] = useState(false);
  const liveTurnSeq = useRef(0);
  const adoptLiveSession = (raw: unknown) => {
    const next = parseLiveSession(raw);
    setLiveSession(next.state);
    setLiveSessionError(next.error);
    setLiveMuted(next.muted);
    if (next.state !== "live") setLiveMicLevel(0);
    if (next.state === "connecting") setLivePhase("listening");
    if (next.state === "stopped") {
      setLiveEndedAt((prev) => prev ?? Date.now());
    }
  };
  /* R2 of `bring-the-brain-back`: the brain link is the shell's to announce
     (`panel:resting` / `panel:ready`), and it is kept beside `liveState` so
     the banner shows over an answer instead of taking its place. */
  const [liveResting, setLiveResting] = useState<RestingPhase | null>(null);
  const lastSpokenQuestionRef = useRef("");
  const pttHeldRef = useRef(false);

  const panelView = params.get("view") === "panel";
  const isTauri = !!window.__TAURI_INTERNALS__?.invoke;
  const onboardingView = params.get("view") === "onboarding";
  const overlayView = params.get("view") === "overlay";
  const settingsView = params.get("view") === "settings";
  const timelineView = params.get("view") === "timeline";
  /* The meeting prompt's window loads ?view=meeting-prompt; its title and rule
     come from the shell, and from the query only so the design gallery can
     render the card without a meeting on screen. */
  const promptView = params.get("view") === "meeting-prompt";
  const promptPreview: MeetingPromptOffer | undefined =
    promptView && !window.__TAURI_INTERNALS__?.invoke
      ? {
          title: params.get("title") ?? "Meet with Andi",
          rule: params.get("rule") ?? "Google Meet",
          actions: ["Record", "Not now"],
        }
      : undefined;
  const timelineDemo = timelineView && params.get("demo") === "1";
  /* The running indicator's window loads ?view=meeting-indicator; the meeting,
     its start and its control come from the shell, and from the query only so
     the design gallery can render the pill without a meeting on screen. */
  const indicatorView = params.get("view") === "meeting-indicator";
  const indicatorPreview: MeetingPillState | undefined =
    indicatorView && !window.__TAURI_INTERNALS__?.invoke
      ? {
          title: params.get("title") ?? "Meet with Andi",
          started_ms: parseDimension(params.get("meeting_started"), DEMO_MEETING_STARTED_MS),
          control: params.get("control") ?? "Stop",
          shortcut: params.get("shortcut") ?? "\u2325\u21e7D",
        }
      : undefined;
  const indicatorNowParam = params.get("meeting_at")
    ? parseDimension(params.get("meeting_at"), Date.now())
    : undefined;
  /* The refusal note's window loads ?view=capture-note; the words come from
     the shell that refused the gesture, and from the query only so the design
     gallery can draw the line without a shell behind it. */
  const noteView = params.get("view") === "capture-note";
  const notePreview = noteView ? (params.get("words") ?? PAUSED_WORDS) : undefined;
  const overlaySelection = parseOverlaySelection(params.get("sel"));
  const meetingTitle = params.get("meeting");
  const meetingNowParam = params.get("meeting_at");
  const panelViewMeeting: MeetingState | undefined = meetingTitle
    ? {
        ...IDLE_MEETING,
        active: true,
        id: "meeting-preview",
        title: meetingTitle,
        rule: "Google Meet",
        started_ms: parseDimension(params.get("meeting_started"), DEMO_MEETING_STARTED_MS),
        label: `Recording — ${meetingTitle}`,
        // `?meeting_sources=mic` shoots the refused-tap band; anything else is
        // the meeting that hears both sides.
        sources:
          params.get("meeting_sources") === "mic"
            ? "Microphone only — allow Screen Recording"
            : "Microphone + call audio",
      }
    : undefined;
  const panelViewMeetingNow = meetingNowParam ? parseDimension(meetingNowParam, Date.now()) : undefined;
  /* Dev QA (`?live_context=Terminal — last 40 s`): the browser harness has no
     live buffer or `panel:complete` event, so the context row R6 renders is
     seeded here. */
  const rawLiveContext = params.get("live_context");
  const panelViewLiveContextRow =
    rawLiveContext && rawLiveContext.trim() ? rawLiveContext : undefined;
  const vaultParam = params.get("vault");
  const rawStep = params.get("step");
  const onboardingStep: RitualStep = parseRitualStep(rawStep);
  const rawState = params.get("state");
  const rawNet = params.get("net");
  const panelViewResearch = readResearchView(params);
  const panelViewState: PanelState = isPanelState(rawState)
    ? rawState
    : panelViewResearch.brief
      ? "complete"
      : "streaming";
  /* Dev QA (`?resting=restarting|stopped`): the browser harness has no child
     process to kill, so the link state it cannot produce is seeded here. */
  const rawResting = params.get("resting");
  const panelViewResting: RestingPhase | null = isRestingPhase(rawResting) ? rawResting : null;
  const panelViewNet: NetState = isNetState(rawNet) ? rawNet : "local_only";
  /* Dev QA (`?pause=1`): the browser harness has no tray switch, so the paused
     state — the header chip and a skipped-capture context line — is seeded in
     the same way the other window-only states are. */
  const panelViewPaused = params.get("pause") === "1";
  const panelViewCapture: CaptureInfo = (() => {
    const rawScope = params.get("scope");
    const scope = rawScope !== null ? readScope(rawScope) : DEMO_CAPTURE.scope;
    const dim = SCOPE_DIM[scope];
    return {
      ...DEMO_CAPTURE,
      scope,
      width: parseDimension(params.get("w"), dim.width),
      height: parseDimension(params.get("h"), dim.height),
    };
  })();

  useEffect(() => {
    const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
    if (mq.matches) setReducedMotion(true);
    const onChange = (e: MediaQueryListEvent) => setReducedMotion(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    if (!panelView && !onboardingView && !overlayView && !settingsView && !promptView && !indicatorView && !noteView) {
      root.classList.remove("panel-view", "overlay-view", "meeting-prompt-view", "meeting-indicator-view", "capture-note-view");
      return;
    }
    if (panelView) root.classList.add("panel-view");
    if (overlayView) root.classList.add("overlay-view");
    if (promptView) root.classList.add("meeting-prompt-view");
    if (indicatorView) root.classList.add("meeting-indicator-view");
    if (noteView) root.classList.add("capture-note-view");
    return () => {
      root.classList.remove("panel-view", "overlay-view", "meeting-prompt-view", "meeting-indicator-view", "capture-note-view");
    };
  }, [panelView, onboardingView, overlayView, settingsView, promptView, indicatorView, noteView]);

  /* Single source of truth for the root `.dark` class. Product views follow
     the persisted `theme`; the dev board (`/`) stays on dawn, as before. */
  useEffect(() => {
    if (!panelView && !onboardingView && !overlayView && !settingsView && !timelineView && !promptView && !indicatorView) {
      document.documentElement.classList.remove("dark");
      return;
    }
    const root = document.documentElement;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    let detachMq: (() => void) | null = null;
    let active = true;

    const applyTheme = (theme: string) => {
      if (detachMq) {
        detachMq();
        detachMq = null;
      }
      if (theme === "night") root.classList.add("dark");
      else if (theme === "dawn") root.classList.remove("dark");
      else {
        const sync = () => root.classList.toggle("dark", mq.matches);
        sync();
        mq.addEventListener("change", sync);
        detachMq = () => mq.removeEventListener("change", sync);
      }
    };

    const onThemeEvent = (event: Event) => {
      applyTheme(readTheme({ theme: (event as CustomEvent<unknown>).detail }));
    };

    applyTheme("system");
    window.addEventListener(THEME_EVENT, onThemeEvent);
    if (isTauri) {
      invokeTauriAsync("get_settings")?.then(
        (raw) => {
          if (active) applyTheme(readTheme(raw));
        },
        () => undefined,
      );
    }
    return () => {
      active = false;
      window.removeEventListener(THEME_EVENT, onThemeEvent);
      if (detachMq) detachMq();
      root.classList.remove("dark");
    };
  }, [panelView, onboardingView, overlayView, settingsView, timelineView, promptView, indicatorView, isTauri]);

  /* R4 of `bring-the-brain-back`: both the typed ask's rejected promise and
     the voice/PTT ask's `panel:error` refusal end the turn in the link's
     resting banner — never the model-error banner. No phase heard yet means
     this panel mounted after the budget was spent; `stopped` is the phase
     whose action is live, and a revive asked for while a retry is still
     scheduled is refused by the shell (`brain_restart` answers `brain is
     running`) rather than spawning a second sidecar, so the guess cannot cost
     a process. What the person was reading stays: the answer if there is one,
     and otherwise the capture with the prompt to ask about it. */
  const leaveOnLinkRefusal = () => {
    setLiveResting((prev) => prev ?? "stopped");
    setLiveState(liveAnswerRef.current.trim() ? "complete" : "ask");
  };

  useEffect(() => {
    if (!panelView || !isTauri) return;
    let cancelled = false;
    const unlisteners: TauriUnlisten[] = [];
    let meetingTimer: number | null = null;
    const track = (off: TauriUnlisten) => {
      if (cancelled) off();
      else unlisteners.push(off);
    };
    /* A stopped ask is the user's own action, not a model failure: clear the
       partial turn and return to the capture's ready-to-ask state. */
    const returnToAsk = () => {
      setLiveAnswer("");
      setLiveRefs([]);
      setLiveContextRow("");
      setLiveTranscript("");
      lastSpokenQuestionRef.current = "";
      setLiveResearch(null);
      setLiveState("ask");
    };
    const start = async () => {
      track(
        await listenTauri("panel:transcribing", () => {
          setLiveAnswer("");
          setLiveResearch(null);
          setLiveCaptureSkipped(null);
          setLiveState("transcribing");
        }),
      );
      track(
        await listenTauri<CapturePayload>("panel:capture", (p) => {
          const scope = readScope(p.scope);
          const dim = SCOPE_DIM[scope];
          setLiveCapture({
            id: p.id,
            time: typeof p.time === "string" && p.time.trim().length > 0 ? p.time : formatHHMM(p.at_ms ?? Date.now()),
            scope,
            width: typeof p.width === "number" && p.width > 0 ? p.width : dim.width,
            height: typeof p.height === "number" && p.height > 0 ? p.height : dim.height,
          });
          setLiveCaptureSkipped(null);
          setLiveAnswer("");
          setLiveTranscript("");
          lastSpokenQuestionRef.current = "";
          setLiveState("ask");
        }),
      );
      track(
        await listenTauri<CaptureSkippedPayload>("panel:capture_skipped", (p) => {
          const reason =
            typeof p?.reason === "string" && p.reason.trim().length > 0
              ? p.reason.trim()
              : PAUSED_WORDS;
          setLiveCapture(undefined);
          setLiveCaptureSkipped(reason);
          setLiveAnswer("");
          setLiveRefs([]);
          setLiveContextRow("");
          setLiveTranscript("");
          lastSpokenQuestionRef.current = "";
          setLiveState("ask");
        }),
      );
      track(
        await listenTauri("panel:capture_cleared", () => {
          setLiveCapture(undefined);
          setLiveRefs([]);
          setLiveContextRow("");
          setLiveCaptureSkipped(null);
        }),
      );
      track(
        await listenTauri("panel:listening", () => {
          setLiveAnswer("");
          setLiveRefs([]);
          setLiveContextRow("");
          setLiveResearch(null);
          setLiveCaptureSkipped(null);
          setLiveTranscript("");
          lastSpokenQuestionRef.current = "";
          setLiveState("listening");
        }),
      );
      track(
        await listenTauri<TranscriptPayload>("panel:transcript", (p) => {
          setLiveTranscript(p.text);
          lastSpokenQuestionRef.current = p.text;
        }),
      );
      track(await listenTauri("panel:ask_cancelled", returnToAsk));
      track(
        await listenTauri<TokenPayload>("panel:token", (p) => {
          setLiveAnswer((prev) => prev + p.delta);
          setLiveState("streaming");
        }),
      );
      track(
        await listenTauri<CompletePayload>("panel:complete", (p) => {
          setLiveAnswer(p.answer);
          setLiveRefs(p.live_source?.refs ?? []);
          setLiveContextRow(p.live_source?.context_row ?? "");
          setLiveState("complete");
        }),
      );
      /* R6: a research job reports its plan before the first search, every step
         with its tool, and — when Esc stops it — ends aborted with the findings
         it already had, which stay on screen. */
      track(
        await listenTauri<ResearchPlanPayload>("panel:research_plan", (p) => {
          setLiveResearch({
            plan: Array.isArray(p?.questions) ? p.questions : [],
            step: null,
            aborted: false,
          });
          setLiveState("thinking");
        }),
      );
      track(
        await listenTauri<ToolStepPayload>("panel:tool_step", (p) => {
          if (typeof p?.step !== "number" || typeof p?.of !== "number") return;
          const step: ResearchStep = { step: p.step, of: p.of, tool: p.tool ?? "" };
          setLiveResearch((prev) => ({ plan: prev?.plan ?? [], step, aborted: false }));
        }),
      );
      track(
        await listenTauri<AbortedPayload>("panel:aborted", (p) => {
          if (typeof p?.answer === "string" && p.answer.trim()) setLiveAnswer(p.answer);
          setLiveResearch((prev) => ({
            plan: prev?.plan ?? [],
            step: prev?.step ?? null,
            aborted: true,
          }));
          setLiveState("aborted");
        }),
      );
      track(
        await listenTauri<ErrorPayload>("panel:error", (p) => {
          /* Older shell builds reported Esc's abort as `panel:error` with this
             message; a stopped ask must never paint the model-error banner. */
          if (p?.message === "aborted by user") returnToAsk();
          /* A voice/PTT ask refused by the down link arrives here as the exact
             `brain offline` message; prose that only contains it is a model
             error and keeps the model's banner. */
          else if (isLinkRefusal(p?.message)) leaveOnLinkRefusal();
          else {
            const message = typeof p?.message === "string" ? p.message.trim() : "";
            setLiveState("error", message || null);
          }
        }),
      );
      /* R2 of `bring-the-brain-back`: the link announces itself, so the panel
         renders what the shell said rather than guessing from a failed ask. */
      track(
        await listenTauri<{ phase?: string }>("panel:resting", (p) => {
          const phase = p?.phase ?? null;
          if (isRestingPhase(phase)) setLiveResting(phase);
        }),
      );
      track(await listenTauri("panel:ready", () => setLiveResting(null)));
      /* R2: the shell's live session outlives this webview, so the panel both
         listens for transitions and asks for the current state on mount. */
      track(
        await listenTauri<LiveStatePayload>("live:state", (payload) => {
          adoptLiveSession(payload);
        }),
      );
      track(
        await listenTauri<LiveLevelPayload>("live:level", (payload) => {
          const mic =
            typeof payload?.mic === "number" && Number.isFinite(payload.mic)
              ? Math.max(0, Math.min(1, payload.mic))
              : 0;
          setLiveMicLevel(mic);
        }),
      );
      track(
        await listenTauri<LivePhasePayload>("live:phase", (payload) => {
          if (isLivePhase(payload?.phase)) setLivePhase(payload.phase);
        }),
      );
      track(
        await listenTauri<LiveTurnPayload>("live:turn", (payload) => {
          const role = payload?.role;
          const text = typeof payload?.text === "string" ? payload.text.trim() : "";
          if ((role !== "user" && role !== "assistant") || !text) return;
          const at =
            typeof payload?.at === "number" && Number.isFinite(payload.at) ? payload.at : Date.now();
          const citations = Array.isArray(payload?.citations)
            ? payload.citations.filter((item): item is string => typeof item === "string")
            : undefined;
          liveTurnSeq.current += 1;
          const turn: LiveTurn = {
            id: `live-turn-${liveTurnSeq.current}`,
            role,
            text,
            at,
            citations,
          };
          setLiveTurns((prev) => {
            const next = [...prev, turn];
            return next.length > MAX_LIVE_TURNS ? next.slice(-MAX_LIVE_TURNS) : next;
          });
          // The agent normally sends an explicit phase; these are the safe
          // fallbacks if a turn arrives first.
          setLivePhase(role === "user" ? "thinking" : "speaking");
        }),
      );
      const pendingLive = invokeTauriAsync("live_conversation_state");
      pendingLive?.then(
        (raw) => {
          if (!cancelled && raw !== null && raw !== undefined) adoptLiveSession(raw);
        },
        () => undefined,
      );
      const pendingSettings = invokeTauriAsync("get_settings");
      pendingSettings?.then(
        (raw) => {
          const record =
            raw && typeof raw === "object"
              ? (raw as { offline?: unknown; ptt_hotkey?: unknown; pause_captures?: unknown })
              : {};
          setLiveOffline(Boolean(record.offline));
          setLiveNet(netFromOffline(Boolean(record.offline)));
          setHotkeyLabel(formatHotkey(record.ptt_hotkey));
          setLivePaused(Boolean(record.pause_captures));
        },
        () => undefined,
      );
      track(
        await listenTauri<{ offline?: boolean; pause_captures?: boolean }>("settings:changed", (s) => {
          setLiveOffline(Boolean(s?.offline));
          setLiveNet(netFromOffline(Boolean(s?.offline)));
          setLivePaused(Boolean(s?.pause_captures));
        }),
      );
      track(
        await listenTauri<{ mode?: string }>("panel:mode", (p) => {
          setMode(readPanelMode(p?.mode ?? null));
        }),
      );

      /* R9: the panel shows the meeting the shell is recording. It is read on
         show and refreshed on the interval a call's clock needs — the shell
         owns the state, the panel only renders it. Every start and stop emits
         `meeting:state`, so a hotkey or tray stop redraws the band now instead
         of waiting for the next poll. */
      track(
        await listenTauri<unknown>("meeting:state", (payload) => {
          setLiveMeeting(normalizeMeeting(payload));
        }),
      );
      const readMeeting = () => {
        const pending = invokeTauriAsync("meeting_indicator");
        pending?.then(
          (raw) => {
            if (!cancelled) setLiveMeeting(normalizeMeeting(raw));
          },
          () => undefined,
        );
      };
      if (panelView) readMeeting();
      if (panelView && !meetingTimer) meetingTimer = window.setInterval(readMeeting, 5000);
    };
    void start();
    return () => {
      cancelled = true;
      for (const off of unlisteners) off();
      unlisteners.length = 0;
      if (meetingTimer !== null) window.clearInterval(meetingTimer);
      meetingTimer = null;
    };
  }, [panelView, isTauri]);

  const pttStart = () => {
    pttHeldRef.current = true;
    invokeTauriAsync("voice_ask_start");
  };
  const pttStop = () => {
    pttHeldRef.current = false;
    invokeTauriAsync("voice_ask_stop");
  };
  const pttCancel = () => {
    pttHeldRef.current = false;
    invokeTauriAsync("voice_ask_cancel");
  };

  /* R4 of `bring-the-brain-back`: Retry is the panel's one way to ask again, so
     it is where a dead link is met. With the resting banner up it asks the
     shell for a fresh budget instead — an ask into a dead link can only be
     refused again — and a refusal that does arrive ends the orbit in that
     banner: the link's own refusal is not a model failure, so it must not
     paint the error banner that sends a person auditing a key or a quota. */
  const retryAsk = () => {
    if (liveResting) {
      /* Only the phase whose action is live: while a retry is still scheduled
         the shell refuses the ask (`brain_restart` answers `brain is
         running`), so the click is not sent to be dropped — the banner above
         already says the core is coming back. */
      if (liveResting === "stopped") invokeTauri("brain_restart");
      return;
    }
    setLiveState("thinking");
    const pending = invokeTauriAsync("session_ask", {
      transcript: lastSpokenQuestionRef.current || "what is this?",
      captureIds: liveCapture ? [liveCapture.id] : [],
    });
    pending?.catch((reason) => {
      if (!isLinkRefusal(reason)) return;
      leaveOnLinkRefusal();
    });
  };

  /* R2: the live session controls. Start asks the shell to join the configured
     room; a refusal (offline mode, missing credentials) is the panel's alert,
     never a silent no-op. Collapsing or hiding never calls stop. */
  const startLive = () => {
    /* R6: offline mode refuses before any command can spawn the cloud room
       client or the Resemble-backed agent. The shell enforces this too. */
    if (liveOffline) {
      setLiveSession("error");
      setLiveSessionError("live conversation is disabled in offline mode");
      return;
    }
    setLiveSession("connecting");
    setLiveSessionError(null);
    setLivePhase("listening");
    setLiveTurns([]);
    setLiveMuted(false);
    setLiveStartedAt(Date.now());
    setLiveEndedAt(null);
    setLiveEndedDismissed(false);
    const pending = invokeTauriAsync("live_conversation_start");
    pending?.then(
      (raw) => adoptLiveSession(raw),
      (error) => {
        setLiveSession("error");
        setLiveSessionError(liveRefusal(error));
      },
    );
  };

  const stopLive = () => {
    const pending = invokeTauriAsync("live_conversation_stop");
    pending?.then(
      (raw) => adoptLiveSession(raw),
      (error) => {
        setLiveSession("error");
        setLiveSessionError(liveRefusal(error));
      },
    );
  };

  const toggleLiveMute = () => {
    const next = !liveMuted;
    setLiveMuted(next);
    if (next) setLiveMicLevel(0);
    const pending = invokeTauriAsync("live_conversation_set_mute", { muted: next });
    pending?.then(
      (raw) => adoptLiveSession(raw),
      () => setLiveMuted(!next),
    );
  };

  /* R9: the panel's stop control, the same stop ⌥⇧D performs. The answer is the
     state after the stop, so the band redraws from the shell, not from a guess. */
  const stopMeeting = () => {
    const pending = invokeTauriAsync("meeting_stop");
    pending?.then(
      (raw) => setLiveMeeting(normalizeMeeting(raw)),
      (error) => console.warn("ruoxi: meeting stop refused", error),
    );
  };

  /* Adopt the mode locally first (so the disc swaps instantly), then ask the
     shell to resize the window. The command may not exist yet — swallow. */
  const setPanelMode = (next: PanelMode) => {
    setMode(next);
    invokeTauriAsync("set_panel_mode", { mode: next })?.catch(() => undefined);
  };

  const wizardRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!isTauri || !onboardingView) return;
    const wizard = wizardRef.current;
    if (!wizard) return;

    let lastSent = -1;
    let timer: number | null = null;

    const send = () => {
      const target = wizard.getBoundingClientRect().height;
      if (lastSent >= 0 && Math.abs(target - lastSent) <= 2) return;
      lastSent = target;
      invokeTauriAsync("resize_onboarding", { height: target, contentHeight: window.innerHeight });
    };

    const observer = new ResizeObserver(() => {
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(send, 80);
    });
    observer.observe(wizard);

    return () => {
      observer.disconnect();
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [isTauri, onboardingView]);

  if (promptView) {
    return <MeetingPrompt preview={promptPreview} />;
  }

  if (indicatorView) {
    return <MeetingPill preview={indicatorPreview} now={indicatorNowParam} />;
  }

  if (noteView) {
    return <CaptureNote preview={notePreview} />;
  }

  if (overlayView) {
    return <CaptureOverlay selection={overlaySelection} reducedMotion={reducedMotion} />;
  }

  if (panelView) {
    if (mode === "mini") {
      return (
        <MiniMark
          state={isTauri ? liveState : panelViewState}
          paused={isTauri ? livePaused : panelViewPaused}
          live={isTauri ? liveSession : undefined}
          liveMicLevel={isTauri ? liveMicLevel : undefined}
          onOpen={() => setPanelMode("panel")}
          reducedMotion={reducedMotion}
        />
      );
    }
    const beginDragOffControls = (e: React.MouseEvent<HTMLElement>) => {
      if ((e.target as HTMLElement).closest("button, a, input, textarea, [role='button']")) return;
      invokeTauriAsync("begin_panel_drag")?.catch(() => undefined);
    };
    return (
      /* The wrapper is a drag surface too: the card is shorter than the
         window, and the empty space below it must still move the panel. */
      <div
        data-tauri-drag-region="deep"
        onMouseDown={beginDragOffControls}
        className={`flex min-h-screen items-start justify-center p-3 text-[14px] leading-[1.45]${reducedMotion ? " reduced-motion" : ""}`}
      >
        <ResultPanel
          state={isTauri ? liveState : panelViewState}
          net={isTauri ? liveNet : panelViewNet}
          inflight={isInflight(isTauri ? liveState : panelViewState)}
          answer={isTauri ? liveAnswer : panelViewResearch.brief ? DEMO_RESEARCH_BRIEF : DEMO_ANSWER}
          errorMessage={isTauri ? liveErrorMessage : null}
          liveRefs={isTauri ? liveRefs : undefined}
          liveContextRow={isTauri ? liveContextRow : panelViewLiveContextRow}
          transcript={isTauri ? liveTranscript : DEMO_TRANSCRIPT}
          capture={isTauri ? liveCapture : panelViewPaused ? undefined : panelViewCapture}
          captureSkipped={isTauri ? liveCaptureSkipped : panelViewPaused ? PAUSED_WORDS : undefined}
          paused={isTauri ? livePaused : panelViewPaused}
          hotkeyLabel={hotkeyLabel}
          reducedMotion={reducedMotion}
          meeting={isTauri ? liveMeeting : panelViewMeeting}
          meetingNow={isTauri ? undefined : panelViewMeetingNow}
          resting={isTauri ? liveResting : panelViewResting}
          liveState={isTauri ? liveSession : undefined}
          liveError={isTauri ? liveSessionError : null}
          liveMicLevel={isTauri ? liveMicLevel : undefined}
          livePhase={isTauri ? livePhase : undefined}
          liveTurns={isTauri ? liveTurns : undefined}
          liveMuted={isTauri ? liveMuted : undefined}
          liveStartedAt={isTauri ? liveStartedAt : null}
          liveEndedAt={isTauri ? liveEndedAt : null}
          liveEndedVisible={
            isTauri &&
            liveSession === "stopped" &&
            liveStartedAt !== null &&
            !liveEndedDismissed
          }
          onLiveStart={isTauri ? startLive : undefined}
          onLiveStop={isTauri ? stopLive : undefined}
          onLiveToggleMute={isTauri ? toggleLiveMute : undefined}
          onDismissLiveEnded={() => setLiveEndedDismissed(true)}
          /* R2: the click asks the shell for a fresh budget. `invokeTauri` is
             the shell boundary itself, so the dev harness records the same
             command the app sends instead of a stand-in. */
          onRestartBrain={() => invokeTauri("brain_restart")}
          research={isTauri ? liveResearch : panelViewResearch.view}
          onStopMeeting={isTauri ? stopMeeting : undefined}
          onCollapse={() => setPanelMode("mini")}
          onPttStart={isTauri ? pttStart : undefined}
          onPttStop={isTauri ? pttStop : undefined}
          onPttCancel={isTauri ? pttCancel : undefined}
          onEscape={
            isTauri
              ? () => {
                  if (liveState === "listening" || liveState === "transcribing" || pttHeldRef.current) {
                    pttCancel();
                    return true;
                  }
                  return false;
                }
              : undefined
          }
          onRetry={isTauri ? retryAsk : undefined}
          onCopy={
            isTauri
              ? (text) => {
                  /* The shell owns the pasteboard, so the answer lands there
                     even if the webview has no clipboard permission. The
                     promise is returned so a failed copy shows in the panel
                     instead of claiming "Copied". */
                  return invokeTauriAsync("copy_answer", { text }) ?? undefined;
                }
              : undefined
          }
          onDismiss={
            isTauri
              ? () => {
                  invokeTauri("hide_panel");
                  if (liveState === "thinking" || liveState === "streaming") invokeTauri("session_abort");
                }
              : () => invokeTauri("hide_panel")
          }
        />
      </div>
    );
  }

  if (onboardingView) {
    return (
      <div className={`min-h-screen bg-background${reducedMotion ? " reduced-motion" : ""}`}>
        <div ref={wizardRef} className="w-full">
          <OnboardingRitual initialStep={onboardingStep} reducedMotion={reducedMotion} />
        </div>
      </div>
    );
  }

  if (settingsView) {
    return (
      <div className="min-h-screen bg-background">
        <SettingsWindow reducedMotion={reducedMotion} initialVaultPath={vaultParam} />
      </div>
    );
  }

  if (timelineView) {
    return (
      <div className="min-h-screen bg-background">
        <TimelineView demo={timelineDemo} reducedMotion={reducedMotion} />
      </div>
    );
  }

  return (
    <div className={`min-h-screen${reducedMotion ? " reduced-motion" : ""}`}>
      <div className="mx-auto flex max-w-[1120px] flex-col gap-12 px-6 pb-20 pt-10">
        <header className="flex flex-col gap-6">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-center gap-3">
              <TrayMark svg={TRAY_STATES[0].svg} size={28} />
              <div className="flex flex-col">
                <span className="font-companion text-[15px] font-bold text-foreground">
                  Ruoxi — Tray Icon Review Board
                </span>
                <span className="font-mono text-[11px] text-muted-foreground">
                  docs/DESIGN.md · RFC-0002 §4.2 + §4.4 · menu-bar marks, honest states, and the W4 result panel
                </span>
              </div>
            </div>
            <ReducedMotionToggle on={reducedMotion} onChange={setReducedMotion} />
          </div>

          <div className="flex flex-col gap-2 rounded-lg border border-border bg-card p-4 shadow-e1">
            <MenuBar theme="light">
              <span className="menubar-chip menubar-chip--light">
                <TrayMark svg={TRAY_STATES[1].svg} size={18} />
                <span className="font-companion text-[13px] font-semibold">listening</span>
              </span>
            </MenuBar>
            <MenuBar theme="dark">
              <span className="menubar-chip menubar-chip--dark">
                <TrayMark svg={TRAY_STATES[1].svg} size={18} />
                <span className="font-companion text-[13px] font-semibold">listening</span>
              </span>
            </MenuBar>
            <p className="font-mono text-[11px] text-muted-foreground">
              The bar it lives in — 18px mark, selected-item chrome, honest label next to the mark.
            </p>
          </div>
        </header>

        <Section
          eyebrow="§ 1 · idle mark"
          title="Three candidates for the resting mark"
          lede="The tray idle state is the dawn dot (DESIGN.md AI State System: “tray = dawn dot”). Each concept below is the resting Ruoxi at real menu-bar sizes, on both bars."
        >
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            {IDLE_CONCEPTS.map((c) => (
              <ConceptCard key={c.id} concept={c} recommended={c.id === SHIPPED_IDLE.id} />
            ))}
          </div>
          <p className="rounded-md border border-border bg-muted p-3 text-[13px] leading-[1.45] text-foreground">
            <span className="font-semibold">Verdict — kept as history.</span> The v4 design replaced the
            resting mark with the capture-frame glyph (§ 2); B · Dawn Dot lives on as the panel avatar's
            tray-scale ancestor, and A / C stay on the board as idle-mark history.
          </p>
        </Section>

        <Section
          eyebrow="§ 2 · tray glyph"
          title="One frame, three shapes"
          lede="The v4 design carries tray state by shape alone: ready, listening, captures paused. Offline and every other state are confirmed in words (tray menu + tooltip); colour stays in the panel, not the bar. The reduced-motion switch still freezes board loops, per the motion law."
        >
          <StateSet reducedMotion={reducedMotion} />
          <p className="font-mono text-[11px] text-muted-foreground">
            calling-cloud mirrors listening’s ember pulse — egress is live egress; the cloud glyph carries the
            difference. Tray mirrors offline + paused (F-09, F-13) so the tray alone tells the truth.
          </p>
        </Section>

        <Section
          eyebrow="§ 3 · macOS template"
          title="Colored vs template, side by side"
          lede="Template images are pure black + alpha; macOS tints them for light/dark menus. The tinted column simulates that tint with {colors.dark-ink} — the shipped PNG stays black."
        >
          <TemplateCompare />
        </Section>

        <Section
          eyebrow="§ 4 · result panel"
          title="The floating panel — W4"
          lede="DESIGN.md panel-shell: 400px, radius 14, e3 shadow, vibrancy at 78% over the user's work with a 97% fallback. Header = orb + her state label + cloud chip + esc hint; Esc dismisses in 120ms with no side effects (AC-06). M0 content is placeholder — the live pipe lands with the IPC wiring."
        >
          <div className="flex flex-wrap items-center gap-2">
            {PANEL_STATES.map((s) => (
              <DemoChip
                key={s}
                active={s === panelState}
                onClick={() => {
                  setPanelState(s);
                  setPanelVisible(true);
                }}
              >
                {s}
              </DemoChip>
            ))}
            <span className="mx-1 h-5 w-px bg-border" />
            {NET_STATES.map((n) => (
              <DemoChip key={n} active={n === panelNet} onClick={() => setPanelNet(n)}>
                {n}
              </DemoChip>
            ))}
            <DemoChip onClick={() => setPanelVisible((v) => !v)}>
              {panelVisible ? "dismiss (esc works too)" : "show panel"}
            </DemoChip>
          </div>

          <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
            <PanelStage label="interactive · dawn">
              {panelVisible ? (
                <ResultPanel
                  state={panelState}
                  net={panelNet}
                  answer={DEMO_ANSWER}
                  capture={DEMO_CAPTURE}
                  transcript={DEMO_TRANSCRIPT}
                  reducedMotion={reducedMotion}
                  onRetry={() => setPanelState("thinking")}
                  onDismiss={() => setPanelVisible(false)}
                />
              ) : (
                <DismissedStage onShow={() => setPanelVisible(true)} />
              )}
            </PanelStage>
            <PanelStage label="interactive · night before dawn" dark>
              {panelVisible ? (
                <ResultPanel
                  state={panelState}
                  net={panelNet}
                  answer={DEMO_ANSWER}
                  capture={DEMO_CAPTURE}
                  transcript={DEMO_TRANSCRIPT}
                  reducedMotion={reducedMotion}
                  onRetry={() => setPanelState("thinking")}
                  onDismiss={() => setPanelVisible(false)}
                />
              ) : (
                <DismissedStage onShow={() => setPanelVisible(true)} />
              )}
            </PanelStage>
          </div>

          <div className="flex flex-col gap-4">
            <span className="font-mono text-[11px] text-muted-foreground">state gallery — dawn / night</span>
            <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
              {GALLERY.flatMap(({ state, net }) => [
                <PanelStage key={`dawn-${state}`} label={`${state} · ${net} · dawn`}>
                  <ResultPanel
                    state={state}
                    net={net}
                    inflight={isInflight(state)}
                    answer={DEMO_ANSWER}
                    capture={DEMO_CAPTURE}
                    transcript={DEMO_TRANSCRIPT}
                    reducedMotion={reducedMotion}
                      onRetry={() => undefined}
                  />
                </PanelStage>,
                <PanelStage key={`night-${state}`} label={`${state} · ${net} · night`} dark>
                  <ResultPanel
                    state={state}
                    net={net}
                    inflight={isInflight(state)}
                    answer={DEMO_ANSWER}
                    capture={DEMO_CAPTURE}
                    transcript={DEMO_TRANSCRIPT}
                    reducedMotion={reducedMotion}
                      onRetry={() => undefined}
                  />
                </PanelStage>,
              ])}
            </div>
          </div>
        </Section>

        <footer className="flex flex-col gap-1 border-t border-border pt-5">
          <p className="font-mono text-[11px] text-muted-foreground">
            Sources: shell/ui/src/tray-icons/svg/ + src/components/panel/ · Export: pnpm export:tray-icons →
            shell/src-tauri/icons/tray/ · Panel window: shell/src-tauri label “panel” loads ?view=panel
          </p>
        </footer>
      </div>
    </div>
  );
}
