# Northstar — gpu-speech-backend

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Real-time factor (p50) of transcribing the committed 3.219 s push-to-talk clip on the shipping default build with `--backend auto`, the default Whisper model (`ggml-base-q5_1.bin`) and the recorded verdict — lower is faster, 1.0 is real time
- **Target:** ≤ 0.25 RTF p50

## Command

Prerequisite: the default Whisper model (`ggml-base-q5_1.bin`, 56.9 MB) must already be
downloaded by the app to `~/Library/Application Support/com.ruoxi.shell/models/`. On a fresh
clone the command exits non-zero with empty stdout because the bench's stderr is discarded.

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) && cd "$root" && out=$(cd shell/src-tauri && cargo run --release --quiet --example stt_bench -- --audio fixtures/stt/ptt.wav --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin" --backend auto --runs 5 2>/dev/null) && rtf=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: rtf p50=\([0-9.]*\).*/\1/p' | head -n1) && echo "$rtf" && test -n "$rtf" && awk "BEGIN{exit !($rtf <= 0.25)}"
```

## Output

Re-run on 2026-12-23 on this tree:

```text
0.061
```

Exit status `0`.

The full benchmark report behind that number:

```text
stt_bench: audio=fixtures/stt/ptt.wav duration=3.219 s samples=51501
stt_bench: model=/Users/automation-mac/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin file=56.9 MB
stt_bench: backend=metal (--backend auto)
stt_bench: flash-attn=off
stt_bench: pass=1 wall=352 ms
stt_bench: pass=2 wall=195 ms
stt_bench: pass=3 wall=197 ms
stt_bench: pass=4 wall=194 ms
stt_bench: pass=5 wall=193 ms
stt_bench: resident start=10.1 MB after-load=109.7 MB (+99.6 MB) mean=119.1 MB
stt_bench: runs=5 wall p50=195 ms p95=352 ms mean=226 ms min=193 max=352
stt_bench: rtf p50=0.061 p95=0.109 mean=0.070
stt_bench: transcript="said a reminder to call the dentist tomorrow morning at 9."
```

## Usability audit

At target, the feature's user-visible path was audited again:

- `auto` resolved to `metal` on this Mac's default build (`backend=metal (--backend auto)`
  above), and the `stt_backend` profile value reaches both engine loaders through
  `stt_backend::decide_for_engine_with_flash`.
- The `ruoxi: stt family=… backend=… flash=… reason=…` line is logged before the model
  loads, above ggml's device enumeration.
- `settings::normalize` keeps `auto | metal | blas` and repairs other values to `auto`.
- No Settings row for the backend exists, as the PRD's *Out of scope* says, so there is no
  dead control to wire.

No dead control or friction was found on this path; no code change was needed in this run.

## Verdict

PASS — measured `0.061` against target `≤ 0.25` on 2026-12-23.

The repository gate on this head:

```text
140 passed, 10 warnings in 23.04s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 370 passed
GATE: PASS
```
