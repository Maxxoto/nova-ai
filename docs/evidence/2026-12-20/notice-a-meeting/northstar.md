# Northstar — notice-a-meeting

- **Requirement:** measure job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's seven guarantees that hold: a match offers a prompt and starts nothing, the indicator names the meeting, counts and stops, **Not now** is remembered per rule for the session, no offer is raised while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, and both windows reach the shipping app — the four notice commands registered in the invoke handler, the watcher started at setup, and the image that shows them in the tree
- **Target:** 7

## Command

Run from the repository root:

```bash
bash scripts/verify-northstar-notice-a-meeting.sh
```

## Output

Re-run on 2026-12-20 on this tree (cargo diagnostics on stderr):

```text
7
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. The prompt's **Not now** was remembered per rule until the meeting ended
(`SessionDeclines`), but pressing **Stop** on the pill (or the tray's **Stop Meeting**)
was not. Because the call's window stays open after a stop, the watcher's next five-second
poll matched the same window and showed *Record this meeting?* again — asking the user to
record the meeting they had just explicitly stopped. The fix answers only the rule that
was recording, so a second meeting window that opened during the recording is still offered.

Closed test-first: `meeting_notice` now records the rule that was recording across polls
(`RecordingStop::observe`) so a stop answers only that rule — not every meeting window on
screen — with the same expiry as a *Not now*: the hold is dropped once that meeting's window
is gone, so a new meeting asks again. The Rust test
`stopping_a_meeting_does_not_ask_about_it_again` drives that transition and was red before
the change (it names `RecordingStop`, which did not exist:

```text
error[E0433]: cannot find type `RecordingStop` in this scope
```

), and passes after it:

```text
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 354 filtered out; finished in 0.00s
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
130 passed, 10 warnings in 23.67s
ALL CHECKS PASSED
rust: 353 passed
GATE: PASS
```

Verdict: PASS — 7/7 guarantees hold and the stop path no longer re-prompts for the
meeting it just ended.
