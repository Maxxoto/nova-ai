# northstar — notice-a-meeting

- **Date:** 2026-12-15
- **Metric:** count of the meeting-notice guarantees that hold (a match offers a prompt and starts nothing, the indicator names the meeting and counts and stops, **Not now** is remembered per rule for the session, no offer while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, both windows reach the shipping app — four notice commands in the invoke handler, the watcher at setup, and R7's image in the tree)
- **Target:** 7

## Command

```bash
bash scripts/verify-northstar-notice-a-meeting.sh
```

## Output

```
7
```

Exit status: 0

## Verdict

PASS — measured `7` against the target `7`.
