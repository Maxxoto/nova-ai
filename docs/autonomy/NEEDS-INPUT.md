# Needs input

Questions the autonomy loop cannot answer alone. One dated section per question, with the
command or file involved and exactly what the owner must provide. A requirement that waits
on an answer is marked `(blocked: reason)` in its PRD.

## 2026-12-08 — signing needs an Apple Developer ID

`docs/prd/sign-and-notarize-builds.md` is blocked on credentials only the owner can buy or
issue:

- an Apple Developer Program membership, and the **Developer ID Application** certificate
  and team id exported for `codesign`;
- a `notarytool` credential set (Apple ID, team id, app-specific password).

No code change can substitute for either.
