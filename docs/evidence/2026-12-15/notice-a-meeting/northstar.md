# northstar — notice-a-meeting

- **Date:** 2026-12-15
- **Metric:** count of the meeting-notice guarantees that hold (a match offers a prompt and starts nothing, the indicator names the meeting and counts and stops, **Not now** is remembered per rule for the session, no offer while paused or offline, the pill's **Stop** keeps the partial transcript, neither notice window takes focus, both windows reach the shipping app — four notice commands in the invoke handler, the watcher at setup, and R7's image in the tree)
- **Target:** 7

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in meeting_notice::tests::a_match_offers_a_prompt_and_starts_nothing meeting_notice::tests::the_indicator_names_counts_and_stops meeting_notice::tests::not_now_is_remembered_per_rule_for_the_session meeting_notice::tests::no_offer_while_paused_or_offline meeting_notice::tests::indicator_stop_keeps_the_partial_transcript meeting_notice::tests::the_notice_windows_never_take_focus; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; h="$(awk '/generate_handler!\[/{f=1} f{print} f&&/^[[:space:]]*\]\)/{exit}' shell/src-tauri/src/lib.rs)"; if printf '%s\n' "$h" | grep -q 'meeting_notice::meeting_prompt_state' && printf '%s\n' "$h" | grep -q 'meeting_notice::meeting_prompt_answer' && printf '%s\n' "$h" | grep -q 'meeting_notice::meeting_indicator_state' && printf '%s\n' "$h" | grep -q 'meeting_notice::meeting_indicator_stop' && grep -q 'meeting_notice::watch(app.handle().clone());' shell/src-tauri/src/lib.rs && test -s docs/evidence/2026-12-10/notice-a-meeting/ui-meeting-notice.png; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 7
```

## Output

```
7
```

Exit status: 0

## Verdict

PASS — measured `7` against the target `7`.
