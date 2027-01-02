---
feature: offer-the-meeting-summary-switch
branch: feat/offer-the-meeting-summary-switch
base: stage
rfc: docs/rfc/RFC-0019-meeting-context-notes.md
surface: ui
visual: true
order: 225
depends: []
---

# Offer the meeting summary switch

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA improvement #268 · `shell/src-tauri/src/settings.rs:333-336`
  (`meeting_context_summary`, default on at `:488`) ·
  `shell/src-tauri/src/meeting_capture.rs:721` (the stop path already reads it) ·
  `shell/ui/src/components/settings/SettingsWindow.tsx:1914-1920` (Settings → Meetings
  carries only the vault row) · RFC-0019 §4.5 and §5 (the rollback setting)

## 1. Problem

RFC-0019 §4.5 makes `meeting_context_summary` the advertised rollback from structured
meeting notes back to the flat transcript note, and the shell honours it: the field exists
with an on default and the live stop path reads it.

```
$ grep -rn "meeting_context_summary" shell/src-tauri/src
shell/src-tauri/src/meeting_capture.rs:721:    let structured_summary = settings.meeting_context_summary;
shell/src-tauri/src/meeting_capture.rs:1196:    fn meeting_context_summary_off_writes_flat_note() {
shell/src-tauri/src/meeting_capture.rs:1197:        // R7: with `meeting_context_summary` off, stopping a meeting writes the
shell/src-tauri/src/meeting_capture.rs:1224:            default_settings.meeting_context_summary,
shell/src-tauri/src/meeting_capture.rs:1228:            meeting_context_summary: false,
shell/src-tauri/src/meeting_capture.rs:1240:                    settings.meeting_context_summary,
shell/src-tauri/src/settings.rs:336:    pub meeting_context_summary: bool,
shell/src-tauri/src/settings.rs:488:            meeting_context_summary: true,
shell/src-tauri/src/settings.rs:1127:            meeting_context_summary: false,
shell/src-tauri/src/settings.rs:1136:        assert!(!back.meeting_context_summary);
```

The UI never exposes that field. Settings → Meetings contains only the Obsidian vault row,
and no source file in `shell/ui/src` even names the setting:

```
$ grep -rn "meeting_context_summary" shell/ui/src | wc -l
       0
$ sed -n '1914,1920p' shell/ui/src/components/settings/SettingsWindow.tsx
      <Section
        id="notes"
        title="Meetings"
        description="A meeting is transcribed on this Mac. What it writes down goes into your own Obsidian vault."
      >
        <VaultRow vaultPath={settings.vault_path} onSaved={applyFromShell} />
      </Section>
```

QA improvement #268 reproduced the friction in the running app: with Settings → Meetings
showing only the vault row, a person who wants the flat-transcript note must find and
hand-edit `~/Library/Application Support/com.ruoxi.shell/settings.json`. Cost: a promised
rollback is effectively unreachable for anyone who does not edit application-support JSON,
so a user who dislikes structured notes cannot turn them off while looking at the row that
writes the notes.

## 2. Solution

Add an on-by-default **Meeting context summary** switch to **Settings → Meetings**, beside
the existing vault row. It reads and writes the same `meeting_context_summary` field through
the existing `set_settings` command and full-settings payload; no new shell command or
storage path is added. The switch updates optimistically like the other Settings controls,
confirms the value only after the shell accepts it, and restores the shell-confirmed value
with the shell's refusal sentence when a write is rejected. With the switch off, stopping a
meeting keeps using the existing flat-transcript path RFC-0019 §4.5 already owns.

| Rejected | Reason |
| --- | --- |
| Add a new dedicated shell command for the toggle | `set_settings` already persists and returns `meeting_context_summary`; a second command would duplicate validation and drift from the field the stop path reads |
| Leave the rollback as a hand-edited `settings.json` value | The setting is user-facing and affects every written meeting note; hiding it behind application-support JSON is the friction QA #268 reported |
| Show the switch only in onboarding or only before the first meeting | A person changes their mind after reading a structured note, so the control must live in Settings → Meetings beside the vault it writes to |
| Default the switch off and ask users to opt in | Structured notes are the shipped default in RFC-0019 §4.5; the rollback is off-by-choice, not an onboarding decision |
| Bundle this with new summary options or meeting-language controls | Those are different product decisions with their own evidence; this PRD only surfaces the existing rollback |

## Northstar

- **Metric:** Count of the three guarantees that hold: Settings → Meetings draws a `Meeting context summary` switch from the saved `meeting_context_summary` value with an on default, toggling persists through `set_settings` and survives reload with a refused write rolled back and explained, and the committed Settings image shows the switch in the Meetings section in both themes
- **Command:** `bash scripts/northstar/offer-the-meeting-summary-switch.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — In **Settings → Meetings**, the UI shall draw a `Meeting context summary` switch
  from the saved `meeting_context_summary` setting, shown on when the shell value is true
  or when the field is absent, and shown off when the shell reports false.
  - Serves: the rollback setting is invisible in the only Settings section that writes meeting notes.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts --grep "Meeting context summary shows the saved state and defaults on"` → `1 passed`
- [x] R2 — When the `Meeting context summary` switch is changed, the UI shall send the full
  settings through `set_settings` with the new `meeting_context_summary` value, reload the
  saved state after a successful write, and — when the shell rejects the write — restore the
  shell-confirmed value and show the shell's refusal sentence instead of claiming the change
  was saved.
  - Serves: a rollback control must save honestly and never show an off state the shell never stored.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts --grep "Meeting context summary persists its toggle and rolls back a refused write"` → `1 passed`
  - Evidence: docs/evidence/2026-12-24/offer-the-meeting-summary-switch/R2.md
- [x] R3 — The PRD shall show **Settings → Meetings** with the `Meeting context summary`
  switch on and off in the dawn and night themes.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/offer-the-meeting-summary-switch/ui-meeting-summary.png` → exit 0
  - Evidence: docs/evidence/2026-12-24/offer-the-meeting-summary-switch/R3.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1, R2 and R3 touch
the UI and name their own Playwright/image commands above; the `shell/ui` build must also
stay green.

## 4. Visual

![Settings → Meetings with the Meeting context summary switch on and off in the dawn and night themes](docs/evidence/2026-12-24/offer-the-meeting-summary-switch/ui-meeting-summary.png)

The target image shows the shipping `SettingsWindow` at the Meetings section: the Obsidian
vault row above the `Meeting context summary` switch, captured with the switch on in the
dawn theme and with it off in the night theme (or the two saved states across both themes).
Once R3 lands, capture it from the shipping components with
`node shell/ui/scripts/capture-design-screens.mjs --only meeting-summary --out docs/evidence/2026-12-24/offer-the-meeting-summary-switch`.

## 5. Out of scope

- Changing the structured summary, transcript preprocessing, offline fallback, citation
  guard or vault writing owned by `contextual-meeting-notes`.
- Changing the `meeting_context_summary` default or its persistence format.
- Adding other meeting settings such as language, keyterms or summarization model.
- Exposing the switch outside Settings → Meetings.

## 6. History

- 2026-12-24 — PRD written from QA improvement #268 and the grep over `shell/ui/src`
  showing no control or type entry for `meeting_context_summary`.
- 2026-12-24 — R1 done: Settings → Meetings draws the `Meeting context summary`
  switch from `meeting_context_summary`, defaulting on when absent
  (`docs/evidence/2026-12-24/offer-the-meeting-summary-switch/R1.md`).
- 2026-12-24 — R2 done: toggling persists the full settings through `set_settings`,
  reloads the saved profile after success, and rolls back with the shell's refusal
  sentence when the write is rejected
  (`docs/evidence/2026-12-24/offer-the-meeting-summary-switch/R2.md`).
- 2026-12-24 — R3 done: the `meeting-summary` capture group renders the shipping
  Settings → Meetings section with the switch on and off in the dawn and night themes
  (`docs/evidence/2026-12-24/offer-the-meeting-summary-switch/ui-meeting-summary.png`).
- 2026-12-24 — Northstar measured 3/3: added the missing checked-in command, both
  Meeting context summary Settings tests pass, and the committed image is linked from
  the PRD (`docs/evidence/2026-12-24/offer-the-meeting-summary-switch/northstar.md`).
- 2026-12-31 — Northstar re-measured 3/3 (`docs/evidence/2026-12-31/offer-the-meeting-summary-switch/northstar.md`).
  Settings audit found the Privacy → Offline mode switch swallowed a refused
  `set_settings`; fixed test-first so it rolls back and explains the refusal.
