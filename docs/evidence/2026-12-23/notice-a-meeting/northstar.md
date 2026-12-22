# Northstar — notice-a-meeting

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's eleven guarantees that hold: a match offers a prompt and starts nothing, the indicator names the meeting, counts and stops, **Not now** is remembered per rule for the session, no offer is raised while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, a stopped meeting is not asked about again (whether started from the prompt or manually), stopping a prompt-started meeting does not re-offer it, a manual start carries the matching window's rule, **⌥⇧D** stops a running meeting, and both windows reach the shipping app — the four notice commands registered in the invoke handler, the watcher started at setup, and the image that shows them in the tree
- **Target:** 11

## Command

Run from the repository root:

```bash
bash scripts/verify-northstar-notice-a-meeting.sh
```

## Output

Re-run on 2026-12-23 on this tree (cargo diagnostics on stderr):

```text
11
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

## Review answer (2026-12-23)

The non-blocking findings on PR #225 were answered in the same day's follow-up commit:

- a tray- or panel-started meeting now records the matching window's rule
  (`recorded_rule` scans open windows when no prompt rule was supplied), so stopping it
  declines the rule that would have re-offered it rather than the unrelated `manual` label;
- `RecordingStop` keeps every rule seen while recording, so a second meeting started
  between two polls does not overwrite the stopped meeting's rule;
- the prompt answer hand-off is extracted into `answer_choice` and the test drives that
  seam, so a wrong rule at the call site fails the test;
- `stop_meeting_notified` / `dismiss_shortcut_notified` are the app-handle wrappers every
  shell stop uses, making the `notify_state` invariant impossible to forget;
- the setup wiring leg now stops at the closing `})` of `.setup(`, and
  `meeting:state`'s flattened payload is pinned to include the panel's `sources` string;
- the northstar counts the four stop guarantees as legs (10 test legs + the wiring/image
  leg = 11), and the dated meeting-secretary evidence uses the PRD's stderr-preserving
  command.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
140 passed, 10 warnings in 28.14s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 372 passed
GATE: PASS
```

Verdict: PASS — 11/11 guarantees hold; stopping any meeting started from the prompt or
manually does not ask about it again, and ⌥⇧D stops a running meeting.
