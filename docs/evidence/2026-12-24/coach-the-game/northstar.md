# Northstar — coach-the-game

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's seven shipped guarantees that hold: the watcher captures only on the frame budget and records its drops, it idles while the nominated window loses focus and resumes when frontmost, an ask answers from the buffered frames with no screen capture or crop, the sidecar carries those inline frames oldest-first within the vision budget, the HUD/voice answer mode round-trips through `Settings`, only `http(s)` guide links open from one keystroke, and the tray marks a watch, stops it, drops the buffer and writes no capture row (R7's painter and HUD screenshot are blocked and not counted).
- **Target:** 7

## Command

Run from the repository root:

```bash
bash scripts/northstar/coach-the-game.sh
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-24.
