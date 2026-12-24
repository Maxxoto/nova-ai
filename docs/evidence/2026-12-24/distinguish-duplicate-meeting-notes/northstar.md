# Northstar — distinguish-duplicate-meeting-notes

- **Metric:** Count of the three shipped guarantees that hold: duplicate-titled sections are listed with distinct 1-based positions, reading a listed section by position returns its own heading and body, and a duplicate title-only read returns an error while unique-title and whole-day reads stay unchanged
- **Command:** `bash scripts/northstar/distinguish-duplicate-meeting-notes.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-24

## Output

```
$ bash scripts/northstar/distinguish-duplicate-meeting-notes.sh
3
$ echo $?
0
```

- **Verdict:** 3/3 at target — all three guarantees hold on this tree; no improvement needed.
