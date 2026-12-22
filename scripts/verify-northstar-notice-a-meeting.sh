#!/usr/bin/env bash
# Northstar for notice-a-meeting (docs/prd/notice-a-meeting.md).
#
# Prints one number on stdout: how many of the feature's eleven guarantees hold.
# Exits 0 only when the count equals the target (11). Cargo diagnostics stay on
# stderr so a red build or a failing test can be diagnosed.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || exit 2
cd "$root" || exit 2

n=0
list="$(cd shell/src-tauri && cargo test --lib -- --list)" || list=""

tests=(
  meeting_notice::tests::a_match_offers_a_prompt_and_starts_nothing
  meeting_notice::tests::the_indicator_names_counts_and_stops
  meeting_notice::tests::not_now_is_remembered_per_rule_for_the_session
  meeting_notice::tests::no_offer_while_paused_or_offline
  meeting_notice::tests::indicator_stop_keeps_the_partial_transcript
  meeting_notice::tests::the_notice_windows_never_take_focus
  meeting_notice::tests::stopping_a_meeting_does_not_ask_about_it_again
  meeting_notice::tests::a_prompt_started_meeting_stops_without_asking_again
  meeting_capture::tests::a_manual_start_carries_the_matching_rule
  meeting_capture::tests::the_dismiss_shortcut_stops_a_running_meeting
)

for t in "${tests[@]}"; do
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'northstar: %s is not in the test list\n' "$t" >&2
    continue
  fi
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t")" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    n=$((n + 1))
  else
    printf 'northstar: %s did not pass\n' "$t" >&2
  fi
done

wired=1

handlers="$(awk '/generate_handler!\[/{f=1} f{print} f&&/^[[:space:]]*\]\)/{exit}' shell/src-tauri/src/lib.rs)"
for command in \
  meeting_prompt_state \
  meeting_prompt_answer \
  meeting_indicator_state \
  meeting_indicator_stop; do
  if ! printf '%s\n' "$handlers" | grep -Eq "^[[:space:]]*meeting_notice::${command}[[:space:]]*,?[[:space:]]*$"; then
    printf 'northstar: invoke handler is missing meeting_notice::%s\n' "$command" >&2
    wired=0
  fi
done

if ! awk '
  /\.setup\(/ { in_setup = 1; next }
  in_setup && /^        \}\)[[:space:]]*$/ { in_setup = 0 }
  in_setup && $0 ~ /^[[:space:]]*meeting_notice::watch\(app\.handle\(\)\.clone\(\)\);[[:space:]]*$/ { found = 1 }
  END { exit !found }
' shell/src-tauri/src/lib.rs; then
  printf 'northstar: meeting_notice::watch is not called live in setup\n' >&2
  wired=0
fi

image="docs/evidence/2026-12-10/notice-a-meeting/ui-meeting-notice.png"
image_ok=0
if [ -s "$image" ] &&
  [ "$(head -c 8 "$image" | od -An -tx1 | tr -d ' \n')" = "89504e470d0a1a0a" ]; then
  case "$(file "$image")" in
  *"PNG image data, 1398 x 654"*) image_ok=1 ;;
  esac
fi
if [ "$image_ok" -ne 1 ]; then
  printf 'northstar: R7 image %s is not the 1398 x 654 PNG\n' "$image" >&2
  wired=0
fi

if [ "$wired" -eq 1 ]; then
  n=$((n + 1))
fi

echo "$n"
test "$n" -eq 11
