# R3 visual evidence — live context picks the titled content window over an untitled layer-0 strip

- **Requirement:** R3 of `docs/prd/skip-auxiliary-windows.md`
- **Date:** 2026-12-24
- **Branch:** `feat/skip-auxiliary-windows`
- **Build:** debug `nova-shell` built from this branch, launched through
  `NOVA_REPO=~/orca/workspaces/nova-ai/feature-lane-2 bash ~/.orca/automations/nova-ai-loop/qa-app.sh start`
- **Screenshot:** [`ui-live-context-window.png`](ui-live-context-window.png)
- **Redactions:** personal details were black-boxed before commit — the browser sidebar,
  Gmail inbox rows, the panel transcript, the Gmail address and the unread count — keeping
  the tray row `Live Context: Yab — last 55 s` and the panel context row
  `Yab — "Inbox - Gmail" — last 18 s` visible.
- **QA #296 tie:** the same Electron/Chromium layer-0 auxiliary strip pattern QA reported
  (an untitled 1512-wide strip beside the app's titled content window). On this Mac the
  reproduction ran with Yab fullscreen on Gmail; QA #296 recorded Yab among the apps whose
  window list carries the same layer-0 strip.

## Reproduction steps

1. In the running app, `live_context.enabled` is on with a 60 s window and **Never watch
   these apps** empty (`settings.json`: `"live_context": {"enabled": true, "window_secs":
   60, "off_list": []}`).
2. Put Yab (Chromium/Electron) fullscreen on its Gmail inbox so the window server lists the
   untitled 1512×68 layer-0 auxiliary strip beside the titled 1512×949 Gmail content window.
3. Open **Ruoxi — Timeline** from the tray while Yab is on screen, so an own-process Ruoxi
   window is focused (the same own-window-focus condition as QA #296's focused Ruoxi —
   Settings). No foreign window is focused, so the picker must skip the untitled strip and
   choose the titled content window.
4. Wait ~5 s: the tray row reads `Live Context: Yab — last 55 s`. The picker holds Yab's
   Gmail content window, not its untitled strip.
5. Double-click the mini orb to expand the panel, then hold `Alt+Shift+V` while `say`
   speaks `What is on my screen?` at 50% output volume. The sidecar attached five frames of
   `3024×1898` (1512×949 @2x, the Gmail content window) and no `3024×136` strip frames.
6. Capture the full desktop with the panel and the open tray menu in one image:
   `screencapture -x docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png`.
   The tray menu shows `Live Context: Yab — last 55 s`; the panel context row shows
   `Yab — "Inbox - Gmail" — last 18 s`.

## Window-server list

`/tmp/listwin` (`CGWindowListCopyWindowInfo` with `.optionOnScreenOnly |
.excludeDesktopElements`, the scope the picker reads) captured just before the screenshot:

```
win 110882 owner=Window Server name=StatusIndicator layer=2147483630 x=1491 y=7 w=10 h=18
win 110880 owner=Ruoxi QA name=Ruoxi layer=101 x=1060 y=454 w=424 h=480
win 111179 owner=Yab name= layer=26 x=0 y=0 w=1512 h=33
win 81369 owner=Notification Center name=Notification Center layer=25 x=0 y=0 w=1512 h=982
win 111102 owner=Window Server name=Menubar layer=24 x=0 y=0 w=1512 h=33
win 111168 owner=Ruoxi QA name=Ruoxi — Timeline layer=0 x=266 y=128 w=980 h=760
win 111085 owner=Yab name= layer=0 x=0 y=33 w=1512 h=68
win 74015 owner=Yab name=Inbox ([redacted]) - [redacted] - Gmail layer=0 x=0 y=33 w=1512 h=949
```

- **Untitled layer-0 strip (skipped):** `win 111085 owner=Yab name= layer=0 x=0 y=33
  w=1512 h=68` — on-screen, non-minimized, non-zero size, foreign pid, layer 0, Yab is not
  a system app, so the pre-fix picker would have accepted it; its blank title now fails the
  content-window check even though its height is ≥ 64.
- **Chosen titled content window:** `win 74015 owner=Yab name=Inbox ([redacted]) -
  [redacted] - Gmail layer=0 x=0 y=33 w=1512 h=949` — the next eligible
  layer-0 window, which the tray and panel name (`Yab` / `Inbox ([redacted]) - ... - Gmail`).

## App log excerpt

```
ruoxi: ptt pressed
ruoxi: ptt released
ruoxi: ask captured 61300 samples (3.8s) rms=0.0071
ruoxi: ask transcript: What is on my screen?
py   | ask ans_6a61ed540de1 | transcript='What is on my screen?' captures=0
py   | live frame (3024, 1898) → (1568, 984) for the model
py   | live frame (3024, 1898) → (1568, 984) for the model
py   | live frame (3024, 1898) → (1568, 984) for the model
py   | live frame (3024, 1898) → (1568, 984) for the model
py   | live frame (3024, 1898) → (1568, 984) for the model
```

No `live frame (3024, 136)` (the 1512×68 strip @2x) appears.
