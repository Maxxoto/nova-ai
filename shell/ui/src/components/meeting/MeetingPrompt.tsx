import { useEffect, useState } from "react";
import { GHOST_BUTTON_SM, PRIMARY_BUTTON_SM } from "../settings/primitives";
import { invokeTauriAsync, listenTauri } from "../../tauri";
import type { TauriUnlisten } from "../../tauri";

/** What the shell offers: the meeting it matched, the rule that matched it, and
 *  the two answers the prompt draws, in the shell's own words. */
export type MeetingPromptOffer = {
  title: string;
  rule: string;
  actions: string[];
};

function readOffer(raw: unknown): MeetingPromptOffer | null {
  if (typeof raw !== "object" || raw === null) return null;
  const value = raw as Record<string, unknown>;
  const title = typeof value.title === "string" ? value.title.trim() : "";
  const rule = typeof value.rule === "string" ? value.rule.trim() : "";
  const actions = Array.isArray(value.actions)
    ? value.actions.filter((action): action is string => typeof action === "string")
    : [];
  if (!title || actions.length < 2) return null;
  return { title, rule, actions };
}

function MicGlyph() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true" className="h-[13px] w-[13px]">
      <path
        d="M12 3.5a2.6 2.6 0 0 1 2.6 2.6v5.1a2.6 2.6 0 0 1-5.2 0V6.1A2.6 2.6 0 0 1 12 3.5Z"
        fill="currentColor"
      />
      <path
        d="M6.4 11.2a.9.9 0 0 1 .9.9 4.7 4.7 0 0 0 9.4 0 .9.9 0 1 1 1.8 0 6.5 6.5 0 0 1-5.6 6.4v1.2a.9.9 0 1 1-1.8 0v-1.2a6.5 6.5 0 0 1-5.6-6.4.9.9 0 0 1 .9-.9Z"
        fill="currentColor"
      />
    </svg>
  );
}

/**
 * The prompt a matched meeting window raises (R1 of `notice-a-meeting`): the
 * meeting's own title, the rule that matched, and **Record** / **Not now**.
 * Nothing records until Record is the answer — the offer is read from the shell
 * and the answer goes back to it, so this view never opens a microphone itself.
 */
export default function MeetingPrompt({ preview }: { preview?: MeetingPromptOffer }) {
  const [offer, setOffer] = useState<MeetingPromptOffer | null>(preview ?? null);

  useEffect(() => {
    if (preview) return;
    let live = true;
    const unlisteners: TauriUnlisten[] = [];
    invokeTauriAsync("meeting_prompt_state")?.then(
      (raw) => {
        if (live) setOffer(readOffer(raw));
      },
      () => undefined,
    );
    listenTauri<unknown>("meeting:prompt", (payload) => {
      if (live) setOffer(readOffer(payload));
    }).then((off) => {
      if (live) unlisteners.push(off);
      else off();
    });
    return () => {
      live = false;
      unlisteners.forEach((off) => off());
    };
  }, [preview]);

  const answer = (record: boolean) => {
    // The shell hides the prompt and, for Record, starts the meeting: the view
    // says nothing about the outcome it does not read.
    invokeTauriAsync("meeting_prompt_answer", { record })?.catch(() => undefined);
    setOffer(null);
  };

  if (!offer) return null;

  const [record, notNow] = offer.actions;

  return (
    <div className="meeting-prompt-shell">
      <div
        role="dialog"
        aria-labelledby="meeting-prompt-title"
        aria-describedby="meeting-prompt-rule"
        className="panel-surface flex flex-col gap-3 rounded-lg border border-border p-3.5 shadow-e2"
      >
        <div className="flex items-start gap-2.5">
          <span
            aria-hidden="true"
            className="mt-0.5 flex h-6 w-6 flex-none items-center justify-center rounded-full bg-primary-soft text-primary"
          >
            <MicGlyph />
          </span>
          <div className="flex min-w-0 flex-col gap-1">
            <span className="font-ui text-[12px] font-semibold leading-[1.35] text-muted-foreground">
              Record this meeting?
            </span>
            <span
              id="meeting-prompt-title"
              title={offer.title}
              className="truncate font-companion text-[14px] font-bold leading-[1.3] text-foreground"
            >
              {offer.title}
            </span>
            <span id="meeting-prompt-rule" className="truncate font-ui text-[11px] leading-[1.35] text-muted-foreground">
              Matches {offer.rule} · nothing is recording yet
            </span>
          </div>
        </div>
        <div className="flex items-center justify-end gap-2">
          <button type="button" className={GHOST_BUTTON_SM} onClick={() => answer(false)}>
            {notNow}
          </button>
          <button type="button" className={PRIMARY_BUTTON_SM} onClick={() => answer(true)}>
            {record}
          </button>
        </div>
      </div>
    </div>
  );
}
