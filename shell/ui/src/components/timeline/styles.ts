/**
 * Button surfaces shared by the timeline and the capture viewer it opens.
 *
 * The class strings are DESIGN.md's button specs; they live here, once, so the
 * viewer's controls sit on the same surface as the timeline's and a token
 * change does not have to be made twice.
 */

/** Focus-visible ring per DESIGN.md — 2px primary, offset 2. */
export const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring";

export const SECONDARY_BUTTON = `inline-flex h-8 items-center justify-center whitespace-nowrap rounded border border-border bg-card px-3 font-ui text-[13px] font-semibold text-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-muted ${FOCUS_RING}`;
export const GHOST_BUTTON_SM = `inline-flex h-8 items-center justify-center rounded px-3 font-ui text-[13px] font-semibold text-muted-foreground transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-muted hover:text-foreground ${FOCUS_RING}`;
export const DANGER_BUTTON = `inline-flex h-8 items-center justify-center rounded border border-destructive bg-card px-3 font-ui text-[13px] font-semibold text-destructive transition-colors duration-[120ms] ease-[cubic-bezier(.4,0,.2,1)] hover:bg-destructive/10 disabled:cursor-default disabled:border-border disabled:text-muted-foreground disabled:opacity-70 ${FOCUS_RING}`;
export const CARD_BUTTON = `${SECONDARY_BUTTON} hover:border-primary`;
