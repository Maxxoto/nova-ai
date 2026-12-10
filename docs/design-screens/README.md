# Ruoxi — design screens

Every Ruoxi surface, captured from the shipping UI so the design can be reviewed or
re-imported without launching the app.

- **Source of truth:** `shell/ui` (React + Tailwind), rendered at the window sizes in
  `shell/src-tauri/src/{panel,settings,timeline}.rs` — panel 424×480, setup 640×620,
  settings 900×700, timeline 980×760, overlay = display.
- **How:** `node shell/ui/scripts/capture-design-screens.mjs` against the dev server
  (`pnpm --dir shell/ui dev`). The script walks the app's own harness params and
  writes these files plus `manifest.json` and `index.html` (open the gallery to browse).
- **Scale:** 2× device pixels (`--scale`), light = dawn theme, `*-night` = night theme.
- **Transparency:** `panel/**` PNGs are alpha crops of the floating card, so they drop
  onto any background.

## Files (54)

| File | What it shows |
|---|---|
| `board/00-board.png` | Review board: menu-bar marks, state sets, template compare |
| `board/01-board-dark.png` | Review board, night theme |
| `panel/01-idle.png` | Panel phase "idle" (local only) |
| `panel/02-ask.png` | Panel phase "ask" (local only) |
| `panel/03-listening.png` | Panel phase "listening" (local only) |
| `panel/04-transcribing.png` | Panel phase "transcribing" (local only) |
| `panel/05-thinking.png` | Panel phase "thinking" (local only) |
| `panel/06-streaming.png` | Panel phase "streaming" (local only) |
| `panel/07-complete.png` | Panel phase "complete" (local only) |
| `panel/08-speaking.png` | Panel phase "speaking" (local only) |
| `panel/09-error.png` | Panel phase "error" (local only) |
| `panel/10-degraded.png` | Panel phase "degraded" (local only) |
| `panel/101-complete-online.png` | Complete phase, trust chip "online" |
| `panel/102-complete-local_only.png` | Complete phase, trust chip "local_only" |
| `panel/103-complete-offline.png` | Complete phase, trust chip "offline" |
| `panel/201-complete-scope-region.png` | Capture context row, scope "region" |
| `panel/202-complete-scope-window.png` | Capture context row, scope "window" |
| `panel/203-complete-scope-screen.png` | Capture context row, scope "screen" |
| `panel/30-mini.png` | Collapsed 44 px mini mark |
| `panel/31-mini-thinking.png` | Mini mark while thinking |
| `panel/401-complete-night.png` | Panel phase "complete", night theme |
| `panel/402-thinking-night.png` | Panel phase "thinking", night theme |
| `panel/403-listening-night.png` | Panel phase "listening", night theme |
| `overlay/00-overlay.png` | Region overlay, nothing selected |
| `overlay/01-overlay-selection.png` | Region overlay with a mid-drag selection and live w × h chip |
| `overlay/02-overlay-selection-night.png` | Region overlay with selection, night theme |
| `onboarding/01-welcome.png` | Setup ritual step "welcome" (window) |
| `onboarding/card-01-welcome.png` | Setup ritual step "welcome" (card crop, no empty window background) |
| `onboarding/02-permissions.png` | Setup ritual step "permissions" (window) |
| `onboarding/card-02-permissions.png` | Setup ritual step "permissions" (card crop, no empty window background) |
| `onboarding/03-first-capture.png` | Setup ritual step "first-capture" (window) |
| `onboarding/card-03-first-capture.png` | Setup ritual step "first-capture" (card crop, no empty window background) |
| `onboarding/04-preferences.png` | Setup ritual step "preferences" (window) |
| `onboarding/card-04-preferences.png` | Setup ritual step "preferences" (card crop, no empty window background) |
| `onboarding/05-models.png` | Setup ritual step "models" (window) |
| `onboarding/card-05-models.png` | Setup ritual step "models" (card crop, no empty window background) |
| `onboarding/06-ready.png` | Setup ritual step "ready" (window) |
| `onboarding/card-06-ready.png` | Setup ritual step "ready" (card crop, no empty window background) |
| `onboarding/07-welcome-night.png` | Setup ritual, welcome, night theme |
| `onboarding/08-permissions-night.png` | Setup ritual, permissions, night theme |
| `settings/00-settings.png` | Settings window, full scroll length |
| `settings/01-settings-night.png` | Settings window, night theme |
| `settings/02-section-privacy.png` | Settings section "privacy" |
| `settings/03-section-voice.png` | Settings section "voice" |
| `settings/04-section-displays.png` | Settings section "displays" |
| `settings/05-section-appearance.png` | Settings section "appearance" |
| `settings/06-section-access.png` | Settings section "access" |
| `settings/07-section-about.png` | Settings section "about" |
| `settings/08-section-memory.png` | Settings section "memory" |
| `settings/20-dialog-delete-all.png` | Confirm dialog behind the Local store row |
| `timeline/00-timeline-demo.png` | Timeline with labelled sample rows (demo mode) |
| `timeline/01-timeline-demo-night.png` | Timeline, sample rows, night theme |
| `timeline/02-timeline-empty.png` | Timeline outside the app — the honest no-store state |
| `timeline/03-timeline-dialog-delete-all.png` | Timeline 'Delete everything' confirm dialog |
