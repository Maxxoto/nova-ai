# Northstar — gpu-speech-backend

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Real-time factor (p50) of transcribing the committed 3.219 s push-to-talk clip on the shipping default build with `--backend auto`, the default Whisper model (`ggml-base-q5_1.bin`) — lower is faster, 1.0 is real time
- **Target:** ≤ 0.25 RTF p50

## Command

Prerequisite: the default Whisper model (`ggml-base-q5_1.bin`, 56.9 MB) must already be
downloaded by the app to `~/Library/Application Support/com.ruoxi.shell/models/`. On a fresh
clone the command exits non-zero and prints the bench's error to stderr.

This file records the 2026-12-20 measurement with the command form used then; the command
block is kept aligned with the PRD after the 2026-12-23 review follow-up.

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) && cd "$root" && log=$(mktemp) && { out=$(cd shell/src-tauri && cargo run --release --quiet --example stt_bench -- --audio fixtures/stt/ptt.wav --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin" --backend auto --runs 5 2>"$log") || { cat "$log" >&2; rm -f "$log"; false; }; } && rtf=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: rtf p50=\([0-9.]*\).*/\1/p' | head -n1) && cold=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: pass=1 wall=\([0-9.]*\) ms.*/\1/p' | head -n1) && { test -n "$rtf" && test -n "$cold" || { printf 'stt_bench report did not match the expected format\nstdout:\n%s\nstderr:\n' "$out"; cat "$log"; rm -f "$log"; false; }; } && rm -f "$log" && printf 'cold pass=1 wall=%s ms\n' "$cold" >&2 && printf '%s\n' "$rtf" && awk "BEGIN{exit !($rtf <= 0.25)}"
```

## Output

Re-run on 2026-12-20 on this tree:

```text
0.060
```

Exit status `0`.

The full benchmark report behind that number:

```text
stt_bench: audio=fixtures/stt/ptt.wav duration=3.219 s samples=51501
stt_bench: model=/Users/automation-mac/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin file=56.9 MB
stt_bench: backend=metal (--backend auto)
stt_bench: flash-attn=off
stt_bench: pass=1 wall=14572 ms
stt_bench: pass=2 wall=196 ms
stt_bench: pass=3 wall=192 ms
stt_bench: pass=4 wall=192 ms
stt_bench: pass=5 wall=191 ms
stt_bench: resident start=10.1 MB after-load=128.6 MB (+118.6 MB) mean=138.0 MB
stt_bench: runs=5 wall p50=192 ms p95=14572 ms mean=3068 ms min=191 max=14572
stt_bench: rtf p50=0.060 p95=4.527 mean=0.953
stt_bench: transcript="said a reminder to call the dentist tomorrow morning at 9."
```

## Usability audit

At target, the feature's user-visible path was audited:

- The `stt.backend` profile value is read by `voice::transcribe_with_settings` and reaches
  both engine loaders through `stt_backend::decide_for_engine_with_flash`; `auto` resolved to
  `metal` on this Mac's default build (`backend=metal` above).
- The `ruoxi: stt family=… backend=… flash=… reason=…` line is logged before the model
  loads (`voice.rs`), so the reason appears above ggml's device enumeration.
- `settings::normalize` keeps `auto | metal | blas` and repairs any other value to `auto`,
  matching the values the resolver accepts.
- No Settings row for the backend exists, as the PRD's *Out of scope* says, so there is no
  dead control to wire.

No dead control or friction was found on this path; no code change was needed in this run.

## Verdict

PASS — measured `0.060` against target `≤ 0.25` on 2026-12-20.

The repository gate on this head, re-run at review on 2026-12-20 to settle the
recorded Rust test count (an earlier draft recorded `rust: 350 passed`; the run
on the same head printed `rust: 352 passed`):

```text
130 passed, 10 warnings in 22.62s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 352 passed
GATE: PASS
```
