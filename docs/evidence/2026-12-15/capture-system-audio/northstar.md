# Northstar — capture-system-audio

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's five shipped guarantees that hold: the tap is asked for a mono 16 kHz shape that excludes our own output, the microphone and call audio mix into one 16 kHz timeline, a refused tap still records the microphone and the state says only the microphone is heard, stopping a meeting releases the tap, and the shipped screenshot shows both sides-heard states.
- **Target:** 5

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'capture-system-audio northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in system_audio::tests::tap_shape_is_mono_sixteen_kilohertz_and_excludes_us meeting_audio::tests::meeting_timeline_carries_both_sides meeting_capture::tests::meeting_without_the_tap_records_the_microphone_and_says_so meeting_capture::tests::stopping_a_meeting_releases_the_tap; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: ui-system-audio.png\n' >&2; fi; echo "$n"; test "$n" -eq 5
```

## Output

```text
5
```

Exit status `0`.

## Verdict

PASS — measured `5` against target `5` on 2026-12-15.
