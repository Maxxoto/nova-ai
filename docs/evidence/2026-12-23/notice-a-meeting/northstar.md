# Northstar — notice-a-meeting

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's seven guarantees that hold: a match offers a prompt and starts nothing, the indicator names the meeting, counts and stops, **Not now** is remembered per rule for the session, no offer is raised while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, and both windows reach the shipping app — the four notice commands registered in the invoke handler, the watcher started at setup, and the image that shows them in the tree
- **Target:** 7

## Command

Run from the repository root:

```bash
bash scripts/verify-northstar-notice-a-meeting.sh
```

## Output

Re-run on 2026-12-23 on this tree (cargo diagnostics on stderr):

```text
7
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was audited as a
user would. The prompt's **Record** started the recorder under the manual default rule
(`MANUAL_RULE`), not the rule the prompt matched. Pressing **Stop** on the pill therefore
declined `manual`, `prune_declines` dropped it because no window matched that label, and
the very next poll offered *Record this meeting?* again for the meeting the user had just
recorded and stopped — the exact behaviour the 2026-12-20 stop fix intended to remove, but
the test crafted an indicator directly instead of carrying the prompt's rule through the
start path.

Closed test-first: the prompt's answer now carries both the matched title and the matched
rule into `meeting_capture::meeting_start_with_rule` (validated by `recorded_rule`), and the
recorder's indicator keeps that rule so `RecordingStop::observe` declines the rule on stop.
The new Rust test `a_prompt_started_meeting_stops_without_asking_again` was red before the
change (it calls `chosen_start` and `recorded_rule`, which did not exist):

```text
error[E0425]: cannot find function `chosen_start` in this scope
error[E0425]: cannot find function `recorded_rule` in this scope
```

and passes after it:

```text
running 1 test
test meeting_notice::tests::a_prompt_started_meeting_stops_without_asking_again ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 372 filtered out; finished in 0.01s
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
140 passed, 10 warnings in 31.40s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 371 passed
GATE: PASS
```

Verdict: PASS — 7/7 guarantees hold and stopping a meeting started from the prompt does
not ask about it again.
