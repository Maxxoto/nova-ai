# Northstar — gpu-speech-backend

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Real-time factor (p50) of transcribing the committed 3.219 s push-to-talk clip on the shipping default build with `--backend auto`, the default Whisper model (`ggml-base-q5_1.bin`) — lower is faster, 1.0 is real time
- **Target:** ≤ 0.25 RTF p50

## Command

Prerequisite: the default Whisper model (`ggml-base-q5_1.bin`, 56.9 MB) must already be
downloaded by the app to `~/Library/Application Support/com.ruoxi.shell/models/`. On a fresh
clone the command exits non-zero and prints the bench's error to stderr.

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) && cd "$root" && log=$(mktemp) && { out=$(cd shell/src-tauri && cargo run --release --quiet --example stt_bench -- --audio fixtures/stt/ptt.wav --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin" --backend auto --runs 5 2>"$log") || { cat "$log" >&2; rm -f "$log"; false; }; } && rtf=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: rtf p50=\([0-9.]*\).*/\1/p' | head -n1) && cold=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: pass=1 wall=\([0-9.]*\) ms.*/\1/p' | head -n1) && { test -n "$rtf" && test -n "$cold" || { printf 'stt_bench report did not match the expected format\nstdout:\n%s\nstderr:\n' "$out"; cat "$log"; rm -f "$log"; false; }; } && rm -f "$log" && printf 'cold pass=1 wall=%s ms\n' "$cold" >&2 && printf '%s\n' "$rtf" && awk "BEGIN{exit !($rtf <= 0.25)}"
```

## Output

Review follow-up re-run on 2026-12-23 on this tree, after the command began capturing the
bench's stderr to a temp file (printed on failure) and reporting `pass=1` separately:

```text
stdout:
0.059
stderr:
cold pass=1 wall=309 ms
```

Exit status `0`.

A directly captured full benchmark report from the same tree, binary, model and backend
(each run re-measures; the cold `pass=1` is reported next to the warm p50 target):

```text
stt_bench: audio=fixtures/stt/ptt.wav duration=3.219 s samples=51501
stt_bench: model=/Users/automation-mac/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin file=56.9 MB
stt_bench: backend=metal (--backend auto)
stt_bench: flash-attn=off
stt_bench: pass=1 wall=259 ms
stt_bench: pass=2 wall=194 ms
stt_bench: pass=3 wall=192 ms
stt_bench: pass=4 wall=191 ms
stt_bench: pass=5 wall=196 ms
stt_bench: resident start=10.1 MB after-load=109.7 MB (+99.6 MB) mean=123.0 MB
stt_bench: runs=5 wall p50=194 ms p95=259 ms mean=206 ms min=191 max=259
stt_bench: rtf p50=0.060 p95=0.080 mean=0.064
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

PASS — measured `0.059` against target `≤ 0.25` on 2026-12-23 (cold `pass=1` `309 ms`, reported separately).

The repository gate on this head:

```text
140 passed, 10 warnings in 33.43s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 370 passed
GATE: PASS
```
