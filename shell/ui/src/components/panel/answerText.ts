/**
 * The answer as the panel draws it, which is not the answer the sidecar keeps.
 *
 * A live-context answer opens with its provenance — `Live context: Terminal —
 * "make test", last 14 s.` (R2 of `docs/prd/live-companion.md`) — because the
 * transcript and a follow-up turn have to know which window an answer was read
 * from. The panel already says that in its context row (R6), one line above the
 * answer, so the body that repeats it reads as a log file:
 *
 *     Terminal — last 14 s
 *     Live context: Terminal — "make test", last 14 s.
 *     The build failed because …
 *
 * Here the row keeps the fact and the body loses the repeat. Nothing else does:
 * the transcript, the saved note and the model's own history keep the line, so
 * a follow-up ask still knows what it was answered from.
 */
const PROVENANCE = /^\s*Live context:[^\n]*\n*/i;

export function answerProse(answer: string): string {
  return answer.replace(PROVENANCE, "");
}

/** A citation id the answer carries for the eye: `[mem_…]` or `[cap_…]`. */

/**
 * What a citation looks like inside the prose: the kind and enough of the id to
 * find it again in Memory, in the panel's muted mono, never the literal
 * brackets. The full id stays in the title, and in the text the transcript
 * keeps (`docs/prd/keep-tool-found-citations.md` R1).
 */
export function citationLabel(id: string): string {
  const [kind] = id.split("_");
  return `${kind} · ${id.slice(kind.length + 1, kind.length + 6)}`;
}
