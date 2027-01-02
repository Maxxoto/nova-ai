/**
 * Shared Models surface — the real STT/TTS/LLM wiring used by BOTH
 * Settings → Models (`settings/ModelSetup.tsx`) and the onboarding Models step
 * (`onboarding/ModelsStep.tsx`), so the two surfaces can never drift.
 *
 * Data comes from the shipped Tauri commands (`stt_catalog`,
 * `tts_model_catalog`, `tts_kokoro_voices`, `get_settings`,
 * `tts_bundle_bytes`) and the `model:progress` / `model:done` / `model:error`
 * events. Nothing here is mocked; outside Tauri `invokeTauriAsync` returns
 * null and the rows fall back to the static "Available in the desktop app."
 * state.
 */

import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import {
  CHANGE_BUTTON,
  FOCUS_RING,
  GHOST_BUTTON_SM,
  PRIMARY_BUTTON_SM,
  Row,
  Tag,
  Toggle,
} from "../settings/primitives";

export type ModelKind = "stt" | "tts_model" | "tts_voices";

export type CatalogModel = {
  id: string;
  kind: ModelKind;
  family: string;
  name: string;
  file: string;
  size_bytes: number;
  /**
   * Resident MiB with the model loaded, measured by `examples/stt_bench.rs`.
   * Absent or `null` for a row nobody measured — the list then says nothing
   * about its cost rather than inventing an estimate.
   */
  resident_mb?: number | null;
  /**
   * Measured CPU latency p50 in ms for the R5 benchmark clip. Kept separate
   * from `resident_mb`: a RAM figure never implies a latency claim.
   * Absent or `null` where nobody measured it.
   */
  cpu_p50_ms?: number | null;
  zh: string;
  note: string;
  /** The `stt_language` names this model serves — `auto`, `en`, `id`. */
  languages?: string[];
  downloaded: boolean;
  selected: boolean;
};

export type KokoroVoice = {
  id: string;
  label: string;
  description: string;
  group: string;
};
/** What `tts_flash` answers: the loaded graph's fused-node count (R7's row). */
export type TtsFlash = { nodes: number; not_used: string | null };
export type LlmConfig = { base_url: string; model: string; vision_model: string; api_key_set: boolean };
export type SearchConfig = { search_key_set: boolean };
export type TestResult = { ok: boolean; message?: string; model?: string; reply?: string };
export type ModelProgress = { id: string; downloaded: number; total: number };

/** RFC-0004 §4.6: a ≤ 10 s clip should answer within 800 ms p50 on CPU. */
export const CPU_P50_BUDGET_MS = 800;

/** The failed-download sentence both Models surfaces show in a `role="alert"`. */
export function ModelErrorAlert({ message }: { message?: string }) {
  if (!message) return null;
  return (
    <p className="pb-1 pt-0.5 font-ui text-[12px] leading-[1.45] text-destructive" role="alert">
      {message}
    </p>
  );
}

/** GB with up to two decimals, trailing zeros trimmed — the design's fmt(). */
export function gbValue(bytes: number): string {
  return (Math.round((bytes / 1_000_000_000) * 100) / 100).toString();
}

/** The shell's own refusal sentence off a rejected invoke, or a plain fallback. */
function failureReason(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim().length > 0) return error.trim();
  if (error instanceof Error && error.message.trim().length > 0) return error.message.trim();
  return fallback;
}

export function hostLabel(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return "the configured endpoint";
  }
}

export function familyLabel(family: string): string {
  if (!family) return "Models";
  return family.charAt(0).toUpperCase() + family.slice(1);
}

/** `stt_language` as a person reads it; `auto` is detection, not a language. */
export function languageLabel(name: string): string {
  if (name === "en") return "English";
  if (name === "id") return "Indonesian";
  if (name === "auto") return "detection";
  return name;
}

/**
 * The languages a model can transcribe, as the shipped catalog reports them.
 * A row that lists none predates the field, so nothing is claimed about it.
 */
export function servedLanguages(entry?: CatalogModel | null): string[] {
  return entry?.languages ?? [];
}

/**
 * Pinned languages a model serves, spelled for a sentence: `auto` is a request
 * to detect, so it is never what a model *only* speaks.
 */
export function pinnedLanguages(entry?: CatalogModel | null): string[] {
  return servedLanguages(entry).filter((name) => name !== "auto");
}

/** A model whose only language is English — Parakeet, in today's catalog. */
export function englishOnly(entry?: CatalogModel | null): boolean {
  const pinned = pinnedLanguages(entry);
  return pinned.length === 1 && pinned[0] === "en";
}

/**
 * Why a `(model, language)` pair cannot work, in the words the shell's own
 * refusal uses (`voice.rs` `ensure_language_served`), so Settings says it
 * before a recording fails instead of after (PRD `transcribe-my-language` R5).
 * `null` when the pair is fine, including a model whose row lists no
 * languages.
 */
export function languageRefusal(
  entry: CatalogModel | null | undefined,
  language: string,
): string | null {
  const served = servedLanguages(entry);
  if (!entry || language === "auto" || served.length === 0) return null;
  if (served.includes(language)) return null;
  const names = pinnedLanguages(entry).map(languageLabel);
  const serves = names.join(" or ");
  const fallback = names[0] ?? "English";
  return `${entry.name} cannot transcribe ${languageLabel(language)}: it serves ${serves} only. Pick a Whisper model in Settings → Models, or set the language to ${fallback}.`;
}

export type PickerOption = { value: string; label: string; disabled?: boolean };
export type PickerGroup = { label: string; options: PickerOption[] };

export function Picker({
  ariaLabel,
  value,
  groups,
  onChange,
  disabled = false,
}: {
  ariaLabel: string;
  value: string;
  groups: PickerGroup[];
  onChange: (next: string) => void;
  disabled?: boolean;
}) {
  return (
    <span className="relative inline-flex items-center">
      <select
        aria-label={ariaLabel}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value)}
        className={`h-7 max-w-[230px] appearance-none rounded border border-border-strong bg-card pl-2.5 pr-7 font-ui text-[12px] font-medium text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:border-primary disabled:cursor-default disabled:opacity-50 ${FOCUS_RING}`}
      >
        {groups.map((group) => (
          <optgroup key={group.label} label={group.label}>
            {group.options.map((option) => (
              <option key={option.value} value={option.value} disabled={option.disabled}>
                {option.label}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
      <svg
        className="pointer-events-none absolute right-2 h-3 w-3 text-muted-foreground"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={2}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d="m7 10 5 5 5-5" />
      </svg>
    </span>
  );
}

export function Field({
  label,
  value,
  onChange,
  placeholder,
  type = "text",
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
  placeholder?: string;
  type?: string;
}) {
  return (
    <label className="flex flex-col gap-1">
      <span className="font-mono text-[11px] uppercase tracking-[0.06em] text-muted-foreground">
        {label}
      </span>
      <input
        type={type}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        spellCheck={false}
        className="rounded-lg border border-border bg-background px-3 py-2 font-mono text-[13px] text-foreground outline-none placeholder:text-muted-foreground focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring"
      />
    </label>
  );
}

export function DownloadProgress({
  pct,
  label,
  onCancel,
}: {
  pct: number;
  label: string;
  onCancel: () => void;
}) {
  return (
    <span className="flex flex-none items-center gap-2">
      <span className="font-ui text-[12px] leading-none text-muted-foreground">Downloading…</span>
      <span
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct}
        className="h-1 w-[104px] overflow-hidden rounded-pill bg-muted"
      >
        <span
          className="block h-full bg-primary transition-[width] duration-[120ms] ease-linear"
          style={{ width: `${pct}%` }}
        />
      </span>
      <span className="min-w-[36px] text-right font-mono text-[11px] tabular-nums text-muted-foreground">
        {pct}%
      </span>
      <button
        type="button"
        onClick={onCancel}
        className={`rounded px-1 py-0.5 font-ui text-[12px] text-muted-foreground underline decoration-border-strong underline-offset-2 transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:text-foreground ${FOCUS_RING}`}
      >
        Cancel
      </button>
    </span>
  );
}

/**
 * The whole Models data layer: catalogs, download progress, TTS voices,
 * and the LLM config. Both the Settings section and the onboarding step mount
 * this so their wiring is byte-for-byte the same.
 */
export function useModelSetup() {
  const [sttModels, setSttModels] = useState<CatalogModel[]>([]);
  const [ttsModels, setTtsModels] = useState<CatalogModel[]>([]);
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [ttsBundleBytes, setTtsBundleBytes] = useState(0);

  const [voice, setVoice] = useState("");
  const [defaultVoice, setDefaultVoice] = useState("");
  const [rate, setRate] = useState(1);
  const [kokoroVoices, setKokoroVoices] = useState<KokoroVoice[]>([]);
  const [ttsLanguage, setTtsLanguage] = useState("en");
  const [ttsBackend, setTtsBackend] = useState("metal");
  const [flashAttn, setFlashAttn] = useState("on");
  const [ttsFlash, setTtsFlash] = useState<TtsFlash | null>(null);

  const [sttChoice, setSttChoice] = useState<string | null>(null);
  const [sttLanguage, setSttLanguage] = useState("auto");
  const [sttLanguageError, setSttLanguageError] = useState<string>();
  const [ttsRequested, setTtsRequested] = useState(false);
  const [testState, setTestState] = useState<"idle" | "testing">("idle");
  const [testError, setTestError] = useState<string>();
  const [voiceError, setVoiceError] = useState<string>();
  const [modelError, setModelError] = useState<string>();

  const [llm, setLlm] = useState<LlmConfig | null>(null);
  const [llmOpen, setLlmOpen] = useState(false);
  const [baseUrl, setBaseUrl] = useState("");
  const [model, setModel] = useState("");
  const [visionModel, setVisionModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [keySet, setKeySet] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<TestResult>();

  // research-assistant R1: the Brave Search key, held in the Keychain by the
  // shell and injected into the brain at spawn — never in settings.json.
  const [searchKey, setSearchKey] = useState("");
  const [searchKeySet, setSearchKeySet] = useState(false);
  const [searchSaving, setSearchSaving] = useState(false);
  const [searchError, setSearchError] = useState<string>();

  const sttDlRef = useRef<string | null>(null);
  const [sttDlId, setSttDlId] = useState<string | null>(null);
  const [sttRemoving, setSttRemoving] = useState(false);
  const [ttsRemoving, setTtsRemoving] = useState(false);
  const pendingTtsSelectRef = useRef<string | null>(null);
  const pendingTtsCancelRef = useRef<string[]>([]);
  const rateTimerRef = useRef<number | null>(null);

  const setSttDownload = (id: string | null) => {
    sttDlRef.current = id;
    setSttDlId(id);
  };

  const refreshStt = () => {
    invokeTauriAsync("stt_catalog")?.then(
      (raw) => setSttModels((raw as CatalogModel[]) ?? []),
      () => setSttModels([]),
    );
  };
  const refreshTtsModels = () => {
    invokeTauriAsync("tts_model_catalog")?.then(
      (raw) => setTtsModels((raw as CatalogModel[]) ?? []),
      () => setTtsModels([]),
    );
  };
  const refreshVoices = () => {
    invokeTauriAsync("tts_kokoro_voices")?.then(
      (raw) => setKokoroVoices((raw as KokoroVoice[]) ?? []),
      () => setKokoroVoices([]),
    );
    // The flash row's state is the graph's, not the switch's: it says the switch
    // is idle on a model with no fused attention instead of promising a speedup.
    invokeTauriAsync("tts_flash")?.then(
      (raw) => setTtsFlash((raw as TtsFlash) ?? null),
      () => setTtsFlash(null),
    );
  };
  const refreshSettings = () => {
    invokeTauriAsync("get_settings")?.then(
      (raw) => {
        const settings = raw as {
          tts?: {
            voice?: string;
            rate?: number;
            language?: string;
            backend?: string;
            flash_attn?: string;
          };
          stt?: { language?: string };
          llm?: LlmConfig;
          search_key_set?: boolean;
        } | null;
        if (typeof settings?.stt?.language === "string") {
          setSttLanguage(settings.stt.language);
        }
        if (settings?.tts) {
          setVoice(settings.tts.voice ?? "");
          setRate(typeof settings.tts.rate === "number" ? settings.tts.rate : 1);
          setTtsLanguage("en");
          setTtsBackend(settings.tts.backend === "cpu" ? "cpu" : "metal");
          setFlashAttn(settings.tts.flash_attn === "off" ? "off" : "on");
          // The shell owns the language default (`default_voice`); asking for
          // it keeps the picker and the engine speaking the same voice.
          invokeTauriAsync("tts_default_voice", { language: settings.tts.language ?? "en" })?.then(
            (raw) => {
              if (typeof raw === "string" && raw) setDefaultVoice(raw);
            },
            () => undefined,
          );
        }
        const llmConfig = settings?.llm ?? null;
        setLlm(llmConfig);
        if (llmConfig) {
          setBaseUrl(llmConfig.base_url ?? "");
          setModel(llmConfig.model ?? "");
          setVisionModel(llmConfig.vision_model ?? "");
          setKeySet(Boolean(llmConfig.api_key_set));
        }
        setSearchKeySet(Boolean(settings?.search_key_set));
        // The Keychain is the truth, not the flag: `settings.search_key_set` is
        // only written when this app sets or clears the key, so an entry removed
        // outside it would leave this row saying "Ready" over a spawn that
        // injects nothing. `search_key_set` reads the entry itself.
        invokeTauriAsync("search_key_set")?.then(
          (raw) => setSearchKeySet(raw === true),
          () => undefined,
        );
      },
      () => undefined,
    );
  };

  useEffect(() => {
    refreshStt();
    refreshTtsModels();
    refreshVoices();
    refreshSettings();
    invokeTauriAsync("tts_bundle_bytes")?.then(
      (raw) => setTtsBundleBytes(typeof raw === "number" ? raw : 0),
      () => undefined,
    );
    let active = true;
    const offs: Array<() => void> = [];
    const track = (off: () => void) => {
      if (active) offs.push(off);
      else off();
    };
    void (async () => {
      track(
        await listenTauri<ModelProgress>("model:progress", (p) => {
          if (!p || p.total <= 0) return;
          setProgress((prev) => ({ ...prev, [p.id]: p.downloaded / p.total }));
        }),
      );
      track(
        await listenTauri<{ id: string }>("model:done", (p) => {
          setModelError(undefined);
          setProgress((prev) => {
            const next = { ...prev };
            delete next[p.id];
            return next;
          });
          refreshStt();
          refreshTtsModels();
          refreshVoices();
          if (sttDlRef.current === p.id) {
            setSttDownload(null);
            invokeTauriAsync("stt_select", { id: p.id });
          }
          if (pendingTtsSelectRef.current === p.id) {
            pendingTtsSelectRef.current = null;
            invokeTauriAsync("tts_model_select", { id: p.id });
          }
        }),
      );
      track(
        await listenTauri<{ id: string; message: string }>("model:error", (p) => {
          const message = p?.message?.trim();
          // A cancel ends the download thread with `model:error` "cancelled";
          // the person asked for it, so it is not a failure to report.
          if ((message ?? "").toLowerCase() !== "cancelled") {
            setModelError(message ? `Download failed — ${message}` : "The model download failed.");
          }
          setProgress((prev) => {
            const next = { ...prev };
            delete next[p?.id ?? ""];
            return next;
          });
          if (sttDlRef.current === p?.id) {
            // Keep the picked row: a failed 574 MB download should leave
            // Download one click away instead of snapping back to the model
            // that is already selected.
            setSttDownload(null);
          }
          if (pendingTtsSelectRef.current === p?.id) pendingTtsSelectRef.current = null;
          if (sttDlRef.current !== p?.id) setTtsRequested(false);
        }),
      );
    })();
    return () => {
      active = false;
      offs.forEach((off) => off());
      if (rateTimerRef.current !== null) window.clearTimeout(rateTimerRef.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const sttSelected = sttModels.find((m) => m.selected);
  const sttChosenId = sttChoice ?? sttSelected?.id ?? "";
  const sttChosen = sttModels.find((m) => m.id === sttChosenId);
  const sttChosenMissing = Boolean(sttChosen && !sttChosen.downloaded);
  const sttPct = sttDlId !== null ? Math.round((progress[sttDlId] ?? 0) * 100) : 0;

  const kokoroModelEntry =
    ttsModels.find((m) => m.kind === "tts_model" && m.selected) ??
    ttsModels.find((m) => m.kind === "tts_model" && m.downloaded);
  const ttsVoicesEntry = ttsModels.find((m) => m.kind === "tts_voices");
  const ttsAnyDownloaded = ttsModels.some((m) => m.downloaded);
  const kokoroReady = Boolean(kokoroModelEntry?.downloaded && ttsVoicesEntry?.downloaded);
  // A fresh profile stores `tts.voice = ""` and the shell speaks the language
  // default. Show that effective voice in the picker and let Test use it
  // instead of waiting for a manual pick; the catalogue's first entry is only
  // the older-shell fallback, not the authority on what speaks.
  const effectiveVoice = voice || defaultVoice || (kokoroVoices[0]?.id ?? "");
  const ttsDownloading = ttsRequested || ttsModels.some((m) => progress[m.id] !== undefined);
  const ttsActiveIds = ttsModels.filter((m) => progress[m.id] !== undefined).map((m) => m.id);
  const ttsPct =
    ttsActiveIds.length > 0
      ? Math.round(
          (ttsActiveIds.reduce((sum, id) => sum + (progress[id] ?? 0), 0) / ttsActiveIds.length) *
            100,
        )
      : 0;

  useEffect(() => {
    if (kokoroReady) setTtsRequested(false);
  }, [kokoroReady]);

  const pickSttModel = (id: string) => {
    const entry = sttModels.find((m) => m.id === id);
    if (!entry) return;
    setSttChoice(id);
    if (entry.downloaded) {
      invokeTauriAsync("stt_select", { id })?.then(refreshStt);
    }
  };

  // The language the next transcript is taken in (PRD `transcribe-my-language`
  // R1): the shell stores the closed set, so the picker sends the chosen name
  // and re-reads the stored value rather than trusting a string this component
  // guessed.
  const pickSttLanguage = (picked: string) => {
    const next = picked === "en" || picked === "id" ? picked : "auto";
    setSttLanguage(next);
    setSttLanguageError(undefined);
    invokeTauriAsync("stt_save_language", { language: next })?.then(
      () => {
        setSttLanguageError(undefined);
        refreshSettings();
      },
      (error: unknown) => {
        const reason =
          typeof error === "string" && error.trim().length > 0
            ? error.trim()
            : error instanceof Error && error.message.trim().length > 0
              ? error.message.trim()
              : "the write was refused";
        setSttLanguageError(`Couldn't change the speech to text language — ${reason}`);
        refreshSettings();
      },
    );
  };

  const startSttDownload = () => {
    const id = sttChosen?.id;
    if (!id) return;
    setModelError(undefined);
    setSttDownload(id);
    invokeTauriAsync("stt_download", { id })?.catch((error: unknown) => {
      setSttDownload(null);
      setModelError(`Download failed — ${failureReason(error, "the shell refused the download")}`);
    });
  };

  const cancelSttDownload = () => {
    const id = sttDlRef.current;
    if (!id) return;
    invokeTauriAsync("download_cancel", { id });
    setSttDownload(null);
    setSttChoice(null);
    setProgress((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
  };

  // R3 recovery path: a corrupt model is refused by the engine while Settings
  // still reports it On-Device, so the person could not recover without
  // deleting the file by hand. `stt_delete` already removes the file and clears
  // the saved selection; keeping the removed row picked leaves Download one
  // click away, matching the failed-download state.
  const removeSttModel = () => {
    const id = sttChosen?.id;
    if (!id) return;
    setModelError(undefined);
    setSttRemoving(true);
    const pending = invokeTauriAsync("stt_delete", { id });
    if (!pending) {
      setSttRemoving(false);
      return;
    }
    pending.then(
      () => {
        setSttRemoving(false);
        setSttChoice(id);
        refreshStt();
      },
      (error: unknown) => {
        setSttRemoving(false);
        setModelError(
          `Couldn't remove the model — ${failureReason(error, "the delete was refused")}`,
        );
      },
    );
  };

  // R4 recovery path: a corrupt Kokoro model or voicepack is refused by the
  // engine while Settings still reports the bundle On-Device, so Remove clears
  // both files through the shell's shared delete command and leaves Download
  // one click away.
  const removeKokoroModel = () => {
    const ids = ttsModels.filter((m) => m.family === "kokoro").map((m) => m.id);
    if (ids.length === 0) return;
    setModelError(undefined);
    setTtsRemoving(true);
    const pendings = ids.map((id) => invokeTauriAsync("stt_delete", { id }));
    if (pendings.some((pending) => !pending)) {
      setTtsRemoving(false);
      return;
    }
    Promise.allSettled(pendings as Promise<unknown>[]).then((results) => {
      setTtsRemoving(false);
      refreshTtsModels();
      refreshVoices();
      const rejected = results.find(
        (result): result is PromiseRejectedResult => result.status === "rejected",
      );
      if (rejected) {
        setModelError(
          `Couldn't remove the model — ${failureReason(rejected.reason, "the delete was refused")}`,
        );
      }
    });
  };

  const pickVoice = (picked: string) => {
    setVoice(picked);
    setTestError(undefined);
    setVoiceError(undefined);
    invokeTauriAsync("tts_save_voice", { voice: picked })?.then(
      () => undefined,
      (error: unknown) => {
        setVoiceError(
          `Couldn't change the voice — ${failureReason(error, "the write was refused")}`,
        );
        refreshSettings();
      },
    );
  };

  // R7: the language row resets the voice to that language's default, in the
  // shell (`tts_save_language`), so the two controls cannot disagree — the
  // value read back is the shell's, not this component's guess.
  const pickLanguage = (picked: string) => {
    setTtsLanguage(picked === "en" ? "en" : "en");
    invokeTauriAsync("tts_save_language", { language: picked })?.then(
      () => refreshSettings(),
      () => undefined,
    );
  };

  const pickBackend = (picked: string) => {
    const next = picked === "cpu" ? "cpu" : "metal";
    setTtsBackend(next);
    invokeTauriAsync("tts_save_backend", { backend: next })?.then(
      () => refreshSettings(),
      () => refreshSettings(),
    );
  };

  const toggleFlashAttn = (on: boolean) => {
    const next = on ? "on" : "off";
    setFlashAttn(next);
    invokeTauriAsync("tts_save_flash_attn", { flashAttn: next })?.then(
      () => refreshSettings(),
      () => refreshSettings(),
    );
  };

  const downloadKokoro = () => {
    setTtsRequested(true);
    setModelError(undefined);
    const voicePackIds = ttsModels.filter((m) => m.kind === "tts_voices").map((m) => m.id);
    invokeTauriAsync("tts_download_kokoro")?.then(
      (raw) => {
        if (typeof raw === "string") {
          pendingTtsSelectRef.current = raw;
          pendingTtsCancelRef.current = [raw, ...voicePackIds];
        } else {
          pendingTtsCancelRef.current = voicePackIds;
        }
      },
      () => setTtsRequested(false),
    );
  };

  const cancelKokoroDownload = () => {
    const ids = new Set<string>(pendingTtsCancelRef.current);
    for (const id of ttsActiveIds) ids.add(id);
    for (const id of ids) invokeTauriAsync("download_cancel", { id });
    pendingTtsSelectRef.current = null;
    pendingTtsCancelRef.current = [];
    setTtsRequested(false);
    setProgress((prev) => {
      const next = { ...prev };
      for (const id of ids) delete next[id];
      return next;
    });
  };

  const changeRate = (next: number) => {
    setRate(next);
    if (rateTimerRef.current !== null) window.clearTimeout(rateTimerRef.current);
    rateTimerRef.current = window.setTimeout(() => {
      invokeTauriAsync("tts_save_rate", { rate: next });
    }, 250);
  };

  const testVoice = () => {
    setTestState("testing");
    setTestError(undefined);
    const pending = invokeTauriAsync("tts_synthesize", { text: "", voice: effectiveVoice });
    if (!pending) {
      setTestState("idle");
      return;
    }
    pending.then(
      () => setTestState("idle"),
      (raw: unknown) => {
        setTestState("idle");
        setTestError(
          typeof raw === "string" && raw.trim().length > 0
            ? raw
            : "The voice didn't play — see the app logs for details.",
        );
      },
    );
  };

  const saveLlm = () => {
    invokeTauriAsync("llm_save_config", {
      baseUrl,
      model,
      visionModel,
      apiKey: apiKey.trim() ? apiKey : null,
    })?.then(
      (raw) => {
        const saved = raw as LlmConfig | null;
        setKeySet(Boolean(saved?.api_key_set));
        setApiKey("");
        setLlm((prev) => (prev && saved ? { ...prev, ...saved } : saved));
      },
      () => setTestResult({ ok: false, message: "save failed" }),
    );
  };

  const testLlm = () => {
    setTesting(true);
    setTestResult(undefined);
    invokeTauriAsync("llm_test", {
      baseUrl: baseUrl.trim() || null,
      model: model.trim() || null,
      apiKey: apiKey.trim() || null,
    })?.then(
      (raw) => setTestResult((raw as TestResult) ?? { ok: false, message: "no response" }),
      () => setTestResult({ ok: false, message: "the brain isn't responding — try again in a moment" }),
    );
    setTesting(false);
  };

  const clearLlmKey = () => {
    invokeTauriAsync("llm_clear_api_key")?.then(() => setKeySet(false));
  };

  const saveSearchKey = () => {
    if (!searchKey.trim()) return;
    setSearchSaving(true);
    setSearchError(undefined);
    const pending = invokeTauriAsync("search_save_key", { key: searchKey });
    if (!pending) {
      setSearchSaving(false);
      return;
    }
    pending.then(
      (raw) => {
        setSearchKeySet(Boolean(raw));
        setSearchKey("");
        setSearchSaving(false);
      },
      (error: unknown) => {
        setSearchSaving(false);
        setSearchError(
          `Couldn't save the search key — ${failureReason(error, "the write was refused")}`,
        );
      },
    );
  };

  const clearSearchKey = () => {
    setSearchError(undefined);
    invokeTauriAsync("search_clear_key")?.then(
      (raw) => setSearchKeySet(Boolean(raw)),
      (error: unknown) => {
        setSearchError(
          `Couldn't clear the search key — ${failureReason(error, "the delete was refused")}`,
        );
      },
    );
  };

  const voiceValue = effectiveVoice;
  // R7 (RFC-0014 §4.6): two headings, five voices each, and every option
  // carries the one line the catalogue owns. A native `<option>` is one line,
  // so the description travels with the name in the list (`Heart — Warm and
  // natural…`) and is repeated under the row for the voice that is selected;
  // the pack's other 44 voices are not built into options at all.
  const voiceGroups: PickerGroup[] = [];
  if (kokoroReady && kokoroVoices.length > 0) {
    for (const item of kokoroVoices) {
      let group = voiceGroups.find((entry) => entry.label.startsWith(item.group));
      if (!group) {
        group = { label: item.group, options: [] };
        voiceGroups.push(group);
      }
      group.options.push({
        value: item.id,
        label: item.description ? `${item.label} — ${item.description}` : item.label,
      });
    }
    for (const group of voiceGroups) group.label = `${group.label} · ${group.options.length}`;
    if (voiceValue === "" && voiceGroups.length > 0) {
      voiceGroups[0].options.unshift({ value: "", label: "Choose a voice", disabled: true });
    }
  }
  const chosenVoice = kokoroVoices.find((item) => item.id === voiceValue);
  const voiceLine = chosenVoice
    ? `${chosenVoice.group} · ${chosenVoice.description}`
    : kokoroVoices.length > 0
      ? "Ten English voices, five female and five male."
      : "The voice speaks with the model's default.";

  const languageGroups: PickerGroup[] = [
    { label: "Languages", options: [{ value: "en", label: "English" }] },
  ];
  const sttLanguageGroups: PickerGroup[] = [
    {
      label: "Languages",
      options: [
        { value: "auto", label: "Detect automatically" },
        { value: "en", label: "English" },
        { value: "id", label: "Indonesian" },
      ],
    },
  ];
  const backendGroups: PickerGroup[] = [
    {
      label: "Devices",
      options: [
        { value: "metal", label: "GPU (Metal)" },
        { value: "cpu", label: "CPU (Accelerated)" },
      ],
    },
  ];

  const sttGroups: PickerGroup[] = [];
  for (const entry of sttModels) {
    const label = familyLabel(entry.family);
    const group = sttGroups.find((item) => item.label === label);
    // The limit belongs on the choice, not on the failure: a model that serves
    // English only says so before it is picked (PRD `transcribe-my-language` R5).
    const name = englishOnly(entry) ? `${entry.name} · English only` : entry.name;
    // A row that carries a measured resident cost says it in the list, beside
    // its download size and the latency it was measured to miss, so the price
    // of the big multilingual model is on the choice instead of arriving as a
    // slow transcript (PRD `offer-whisper-large-v3-turbo` R2; R5 measured
    // 7031 ms p50 on CPU). The slow claim reads its own latency field, never
    // the RAM measurement. A row nobody measured stays a plain name.
    const slowOnCpu = entry.cpu_p50_ms != null && entry.cpu_p50_ms > CPU_P50_BUDGET_MS;
    const cost =
      entry.resident_mb != null
        ? ` · ${gbValue(entry.size_bytes)} GB download · ${Math.round(entry.resident_mb)} MB RAM${slowOnCpu ? " · slow on CPU" : ""}`
        : "";
    const option: PickerOption = { value: entry.id, label: `${name}${cost}` };
    if (group) group.options.push(option);
    else sttGroups.push({ label, options: [option] });
  }
  if (!sttChosen && sttGroups.length > 0) {
    sttGroups[0].options.unshift({ value: "", label: "Choose a model", disabled: true });
  }

  const installedBytes = [...sttModels, ...ttsModels]
    .filter((m) => m.downloaded)
    .reduce((sum, m) => sum + m.size_bytes, 0);
  const runningBytes =
    (sttDlId ? (sttModels.find((m) => m.id === sttDlId)?.size_bytes ?? 0) : 0) +
    (ttsDownloading ? ttsBundleBytes : 0);
  const incomingBytes = sttChosenMissing && sttChosen ? sttChosen.size_bytes : 0;
  const storeLine =
    runningBytes > 0
      ? `${gbValue(installedBytes)} GB installed · ${gbValue(runningBytes)} GB downloading.`
      : incomingBytes > 0
        ? `${gbValue(installedBytes)} GB installed · ${gbValue(incomingBytes)} GB to download.`
        : installedBytes > 0
          ? `${gbValue(installedBytes)} GB installed and kept on this Mac. Switching models downloads the new one once.`
          : "Nothing downloaded yet — files arrive only with your consent.";

  const endpointHost = llm?.base_url ? hostLabel(llm.base_url) : null;

  return {
    sttModels,
    ttsModels,
    ttsBundleBytes,
    voice,
    rate,
    kokoroVoices,
    sttDlId,
    sttRemoving,
    ttsRemoving,
    testState,
    testError,
    voiceError,
    modelError,
    llm,
    llmOpen,
    setLlmOpen,
    baseUrl,
    setBaseUrl,
    model,
    setModel,
    visionModel,
    setVisionModel,
    apiKey,
    setApiKey,
    keySet,
    testing,
    testResult,
    sttChosenId,
    sttChosen,
    sttChosenMissing,
    sttLanguage,
    sttLanguageGroups,
    sttLanguageError,
    pickSttLanguage,
    sttPct,
    kokoroReady,
    ttsAnyDownloaded,
    ttsDownloading,
    ttsPct,
    pickSttModel,
    startSttDownload,
    cancelSttDownload,
    removeSttModel,
    removeKokoroModel,
    pickVoice,
    downloadKokoro,
    cancelKokoroDownload,
    changeRate,
    testVoice,
    saveLlm,
    testLlm,
    clearLlmKey,
    searchKey,
    setSearchKey,
    searchKeySet,
    searchSaving,
    searchError,
    saveSearchKey,
    clearSearchKey,
    voiceValue,
    voiceGroups,
    voiceLine,
    ttsLanguage,
    languageGroups,
    pickLanguage,
    ttsBackend,
    backendGroups,
    pickBackend,
    flashAttn,
    ttsFlash,
    toggleFlashAttn,
    sttGroups,
    installedBytes,
    storeLine,
    endpointHost,
  };
}

export type ModelSetup = ReturnType<typeof useModelSetup>;

/** Speech to text — real `stt_catalog` + `stt_download` / `stt_select`. */
export function SttRow({ setup }: { setup: ModelSetup }) {
  const {
    sttModels,
    sttDlId,
    sttRemoving,
    sttPct,
    sttChosen,
    sttChosenMissing,
    sttChosenId,
    sttGroups,
    sttLanguage,
    sttLanguageGroups,
    sttLanguageError,
    pickSttLanguage,
    cancelSttDownload,
    startSttDownload,
    removeSttModel,
    pickSttModel,
  } = setup;

  // The language the next transcript is taken in (PRD `transcribe-my-language`
  // R1) sits next to the model, because the pair is what a recording is taken
  // with — and the pair is what can be wrong.
  const refusal = languageRefusal(sttChosen, sttLanguage);

  return (
    <>
      <Row
        label="Speech to text"
        help={
          refusal ? (
            <>
              Whisper or Parakeet, running on this Mac.{" "}
              <span className="text-destructive">{refusal}</span>
            </>
          ) : (
            "Whisper or Parakeet, running on this Mac."
          )
        }
        side={
          <>
            <Picker
              ariaLabel="Speech to text language"
              value={sttLanguage}
              onChange={pickSttLanguage}
              disabled={sttDlId !== null}
              groups={sttLanguageGroups}
            />
            {englishOnly(sttChosen) ? <Tag tone="warn">English only</Tag> : null}
            {sttModels.length > 0 ? (
              sttDlId !== null ? (
                <DownloadProgress
                  pct={sttPct}
                  label="Downloading speech to text model"
                  onCancel={cancelSttDownload}
                />
              ) : (
                <>
                  {sttChosen ? (
                    sttChosen.downloaded ? (
                      <Tag tone="ok">On-Device</Tag>
                    ) : (
                      <Tag>Not Installed · {gbValue(sttChosen.size_bytes)} GB</Tag>
                    )
                  ) : null}
                  {sttChosen?.downloaded ? (
                    <button
                      type="button"
                      onClick={removeSttModel}
                      disabled={sttRemoving}
                      className={CHANGE_BUTTON}
                    >
                      {sttRemoving ? "Removing…" : "Remove"}
                    </button>
                  ) : null}
                  {sttChosenMissing ? (
                    <button type="button" onClick={startSttDownload} className={CHANGE_BUTTON}>
                      Download
                    </button>
                  ) : null}
                </>
              )
            ) : null}
            {sttModels.length > 0 ? (
              <Picker
                ariaLabel="Speech to text model"
                value={sttChosenId}
                onChange={pickSttModel}
                disabled={sttDlId !== null}
                groups={sttGroups}
              />
            ) : (
              <span className="font-ui text-[12px] text-muted-foreground">
                Available in the desktop app.
              </span>
            )}
          </>
        }
      />
      {sttLanguageError ? (
        <p className="pb-1 pt-0.5 font-ui text-[12px] leading-[1.45] text-destructive" role="alert">
          {sttLanguageError}
        </p>
      ) : null}
    </>
  );
}

/** Text to speech — real Kokoro download bundle + the ten-voice catalogue. */
export function TtsRow({ setup, help }: { setup: ModelSetup; help: ReactNode }) {
  const {
    ttsModels,
    ttsDownloading,
    ttsPct,
    kokoroReady,
    ttsAnyDownloaded,
    ttsRemoving,
    ttsBundleBytes,
    voiceValue,
    voiceGroups,
    voiceLine,
    voiceError,
    cancelKokoroDownload,
    downloadKokoro,
    removeKokoroModel,
    pickVoice,
    testVoice,
    testState,
  } = setup;

  return (
    <>
      <Row
        label="Text to speech"
        help={
          <>
            {help} {voiceLine}
          </>
        }
        side={
          <>
            {ttsModels.length > 0 ? (
              ttsDownloading ? (
                <DownloadProgress
                  pct={ttsPct}
                  label="Downloading voice model"
                  onCancel={cancelKokoroDownload}
                />
              ) : (
                <>
                  {!kokoroReady ? (
                    <Tag>
                      {ttsAnyDownloaded
                        ? "Incomplete"
                        : `Not Installed · ${gbValue(ttsBundleBytes)} GB`}
                    </Tag>
                  ) : (
                    <Tag tone="ok">On-Device</Tag>
                  )}
                  {ttsAnyDownloaded ? (
                    <button
                      type="button"
                      onClick={removeKokoroModel}
                      disabled={ttsRemoving}
                      className={CHANGE_BUTTON}
                    >
                      {ttsRemoving ? "Removing…" : "Remove"}
                    </button>
                  ) : null}
                  {!kokoroReady ? (
                    <button type="button" onClick={downloadKokoro} className={CHANGE_BUTTON}>
                      Download
                    </button>
                  ) : null}
                </>
              )
            ) : null}
            {voiceGroups.length > 0 ? (
              <Picker
                ariaLabel="Text to speech voice"
                value={voiceValue}
                onChange={pickVoice}
                disabled={ttsDownloading}
                groups={voiceGroups}
              />
            ) : (
              <span className="font-ui text-[12px] text-muted-foreground">
                Available in the desktop app.
              </span>
            )}
            {voiceValue ? (
              <button
                type="button"
                onClick={testVoice}
                disabled={testState === "testing"}
                className={GHOST_BUTTON_SM}
              >
                {testState === "testing" ? "Testing…" : "Test"}
              </button>
            ) : null}
          </>
        }
      />
      {voiceError ? (
        <p className="pb-1 pt-0.5 font-ui text-[12px] leading-[1.45] text-destructive" role="alert">
          {voiceError}
        </p>
      ) : null}
    </>
  );
}

/**
 * The device, the graph and the language the voice speaks (RFC-0014 §4.4, §4.5,
 * §4.6). Each decision in the PRD has a control that undoes it, so the rollback
 * a bug report needs is one click instead of an edit of `settings.json`.
 *
 * The flash row reports the graph's own answer (`tts_flash`): on a model with
 * no fused attention node it says the switch is not used by this model instead
 * of implying a speedup, which is R4's requirement and the reason the row
 * exists at all.
 */
export function TtsEngineRows({ setup }: { setup: ModelSetup }) {
  const {
    ttsLanguage,
    languageGroups,
    pickLanguage,
    ttsBackend,
    backendGroups,
    pickBackend,
    flashAttn,
    ttsFlash,
    toggleFlashAttn,
  } = setup;
  const flashHelp = ttsFlash?.not_used
    ? `Use flash-attention for speed-up. Not used by the current voice model (${ttsFlash.nodes} fused attention nodes).`
    : "Use flash-attention for speed-up.";
  return (
    <>
      <Row
        label="Voice language"
        help="More languages arrive with their voices. Each one needs a voice in the pack."
        side={
          <Picker
            ariaLabel="Voice language"
            value={ttsLanguage}
            onChange={pickLanguage}
            groups={languageGroups}
          />
        }
      />
      <Row
        label="Voice device"
        help="Where the voice model runs. Metal uses the GPU through Core ML; CPU runs ONNX Runtime's accelerated kernels."
        side={
          <Picker
            ariaLabel="Voice device"
            value={ttsBackend}
            onChange={pickBackend}
            groups={backendGroups}
          />
        }
      />
      <Row
        label="Flash attention"
        help={flashHelp}
        side={
          <Toggle
            label="Flash attention"
            on={flashAttn === "on"}
            onChange={toggleFlashAttn}
          />
        }
      />
    </>
  );
}

/**
 * Language model summary row. The design mock shows a 2-option DeepSeek
 * select; we keep the real config surface instead — host + configured model +
 * a Configure… toggle that expands {@link LlmConfigPanel}.
 */
export function LlmRow({ setup }: { setup: ModelSetup }) {
  const { llm, llmOpen, setLlmOpen, endpointHost } = setup;
  return (
    <Row
      label="Language model"
      help={
        endpointHost
          ? `${endpointHost} in the cloud. Each question sends the capture and your question.`
          : "No endpoint yet — add any OpenAI-compatible service."
      }
      side={
        <>
          <Tag tone="warn">Cloud</Tag>
          {llm?.model ? (
            <span className="max-w-[160px] truncate font-mono text-[11px] text-muted-foreground">
              {llm.model}
            </span>
          ) : null}
          <button type="button" onClick={() => setLlmOpen((open) => !open)} className={CHANGE_BUTTON}>
            {llmOpen ? "Close" : "Configure…"}
          </button>
        </>
      }
    />
  );
}

/** The real LLM config panel (Base URL / Model / Vision model / API key). */
export function LlmConfigPanel({ setup }: { setup: ModelSetup }) {
  const {
    baseUrl,
    setBaseUrl,
    model,
    setModel,
    visionModel,
    setVisionModel,
    apiKey,
    setApiKey,
    keySet,
    saveLlm,
    testLlm,
    testing,
    testResult,
    clearLlmKey,
  } = setup;

  return (
    <div className="flex flex-col gap-3 rounded-lg border border-border bg-background p-4">
      <Field
        label="Base URL"
        value={baseUrl}
        onChange={setBaseUrl}
        placeholder="https://api.openai.com/v1"
      />
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label="Model" value={model} onChange={setModel} placeholder="gpt-4o-mini" />
        <Field
          label="Vision model (optional)"
          value={visionModel}
          onChange={setVisionModel}
          placeholder="same as text model if empty"
        />
      </div>
      <Field
        label={keySet ? "API key (stored in Keychain — type to replace)" : "API key (stored in Keychain)"}
        type="password"
        value={apiKey}
        onChange={setApiKey}
        placeholder={keySet ? "••••••••" : "sk-…"}
      />
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" onClick={saveLlm} className={PRIMARY_BUTTON_SM}>
          Save
        </button>
        <button type="button" onClick={testLlm} disabled={testing} className={GHOST_BUTTON_SM}>
          {testing ? "Testing…" : "Test connection"}
        </button>
        {keySet ? (
          <button type="button" onClick={clearLlmKey} className={GHOST_BUTTON_SM}>
            Clear key
          </button>
        ) : null}
        {testResult ? (
          <span
            className={`font-ui text-[12px] ${testResult.ok ? "text-success" : "text-destructive"}`}
          >
            {testResult.ok
              ? `Connected — ${testResult.model ?? ""} replied`
              : `Couldn't connect — ${testResult.message ?? "unknown error"}`}
          </span>
        ) : null}
      </div>
      <span className="font-ui text-[12px] leading-[1.5] text-muted-foreground">
        Test sends one small request. Saved settings apply on the next start.
      </span>
    </div>
  );
}

/**
 * Web search (research-assistant R1). The Brave Search key is the one thing a
 * research job needs that this app cannot supply itself: it is held in the
 * Keychain beside the model key and injected into the brain as
 * `BRAVE_API_KEY` when the sidecar spawns, so a launch from the menu bar — with
 * no shell export anywhere — can still search.
 */
export function SearchRow({ setup }: { setup: ModelSetup }) {
  const { searchKey, setSearchKey, searchKeySet, searchSaving, searchError, saveSearchKey, clearSearchKey } =
    setup;
  const [open, setOpen] = useState(false);

  return (
    <>
      <Row
        label="Web search"
        help={
          searchKeySet
            ? "Brave Search key in the Keychain — a research job can search the web."
            : "No search key yet — a research job can fetch a page it is given, but cannot look one up."
        }
        side={
          <>
            <Tag tone={searchKeySet ? "ok" : "warn"}>{searchKeySet ? "Ready" : "No key"}</Tag>
            <button type="button" onClick={() => setOpen((value) => !value)} className={CHANGE_BUTTON}>
              {open ? "Close" : "Configure…"}
            </button>
          </>
        }
      />
      {open ? (
        <div className="flex flex-col gap-3 rounded-lg border border-border bg-background p-4">
          <Field
            label={
              searchKeySet
                ? "Search key (stored in Keychain — type to replace)"
                : "Search key (stored in Keychain)"
            }
            type="password"
            value={searchKey}
            onChange={setSearchKey}
            placeholder={searchKeySet ? "••••••••" : "BSA…"}
          />
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={saveSearchKey}
              disabled={searchSaving || !searchKey.trim()}
              className={PRIMARY_BUTTON_SM}
            >
              {searchSaving ? "Saving…" : "Save"}
            </button>
            {searchKeySet ? (
              <button type="button" onClick={clearSearchKey} className={GHOST_BUTTON_SM}>
                Clear key
              </button>
            ) : null}
          </div>
          <span className="font-ui text-[12px] leading-[1.5] text-muted-foreground">
            Brave Search issues a free key. It reaches the brain as BRAVE_API_KEY — saving or clearing it
            recycles the brain at its next quiet point, so nothing needs a shell export or an app restart.
          </span>
        </div>
      ) : null}
      {searchError ? (
        <p className="pb-1 pt-0.5 font-ui text-[12px] leading-[1.45] text-destructive" role="alert">
          {searchError}
        </p>
      ) : null}
    </>
  );
}
