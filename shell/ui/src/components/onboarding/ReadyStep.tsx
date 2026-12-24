import { useState } from "react";
import { invokeTauriAsync } from "../../tauri";
import { PAUSED_WORDS } from "../panel/paused";
import { BODY, CAPTION, EYEBROW, GHOST_BUTTON, KBD, SECONDARY_BUTTON, STEP_HEADING } from "./styles";
import { formatMacHotkey } from "./types";
import type { CaptureHotkeys } from "./types";
import type { ReactNode } from "react";

function ShortcutRow({ label, keys }: { label: string; keys: string }) {
  return (
    <div className="flex items-center justify-between gap-4">
      <span className="font-ui text-[13px] leading-[1.45] text-body">{label}</span>
      <kbd className={KBD}>{keys}</kbd>
    </div>
  );
}

function ArrowButton({
  children,
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <button type="button" onClick={onClick} className={`group ${GHOST_BUTTON}`}>
      {children}
      <span aria-hidden className="transition-transform duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] group-hover:translate-x-0.5">
        →
      </span>
    </button>
  );
}

export default function ReadyStep({
  pttHotkey,
  dismissHotkey,
  captureHotkeys,
  offline,
}: {
  pttHotkey: string;
  dismissHotkey: string;
  captureHotkeys: CaptureHotkeys;
  offline: boolean;
}) {
  const pttKeys = formatMacHotkey(pttHotkey);
  const readyLine = offline ? "Ruoxi is in your menu bar." : "Cloud answers are allowed on request.";
  const [openError, setOpenError] = useState<string | null>(null);

  const openCapture = () => {
    setOpenError(null);
    invokeTauriAsync("start_region_capture")?.catch((error: unknown) => {
      const message = String(error);
      // The shell raises its own paused note; only a real failure needs words here.
      if (message !== PAUSED_WORDS) setOpenError(message);
    });
  };

  return (
    <div className="flex flex-col">
      <span className={EYEBROW}>Step 6 of 6</span>
      <h2 data-step-heading tabIndex={-1} className={STEP_HEADING}>
        You&apos;re set up.
      </h2>
      <p className={`${BODY} mt-2.5 max-w-[50ch]`}>{readyLine}</p>

      <div className="mt-[18px] rounded-lg border border-border bg-muted p-4">
        <div className="flex flex-col gap-2.5 [&>*+*]:mt-3">
          <ShortcutRow label="Ask by voice" keys={pttKeys} />
          <ShortcutRow label="Capture a region" keys={formatMacHotkey(captureHotkeys.region)} />
          <ShortcutRow label="Capture a window" keys={formatMacHotkey(captureHotkeys.window)} />
          <ShortcutRow label="Capture the full screen" keys={formatMacHotkey(captureHotkeys.fullscreen)} />
          <ShortcutRow label="Dismiss any panel" keys={formatMacHotkey(dismissHotkey)} />
        </div>
      </div>

      <div className="mt-5 flex flex-wrap items-center gap-3">
        <button type="button" onClick={openCapture} className={SECONDARY_BUTTON}>
          Open capture
        </button>
        <ArrowButton onClick={() => invokeTauriAsync("show_settings")}>Settings</ArrowButton>
      </div>
      {openError && (
        <p role="alert" className={`${CAPTION} mt-2 text-destructive`}>
          {openError}
        </p>
      )}
    </div>
  );
}
