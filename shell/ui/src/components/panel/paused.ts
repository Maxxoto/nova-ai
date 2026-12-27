/**
 * The switch's words on the window side (RFC-0017 §3, R3/R6). The shell owns
 * the refusal sentence (`capture::PAUSED_WORDS`); these constants keep the
 * window's own fallbacks and chrome from spelling it three different ways.
 */
export const PAUSED_WORDS = "captures are paused";
export const PAUSED_CHIP = "captures paused";
