# Northstar — gpu-speech-backend

- **Requirement:** `measure` job — the northstar was due a measurement (7 days since 2026-12-23).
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

Measured on 2026-12-30 on this tree:

```text
stdout:
0.063
stderr:
cold pass=1 wall=270 ms
```

Exit status `0`.

A directly captured full benchmark report from the same tree, binary, model and backend
(each run re-measures; the cold `pass=1` is reported next to the warm p50 target):

```text
stt_bench: audio=fixtures/stt/ptt.wav duration=3.219 s samples=51501
stt_bench: model=/Users/automation-mac/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin file=56.9 MB
stt_bench: backend=metal (--backend auto)
stt_bench: flash-attn=off
stt_bench: pass=1 wall=257 ms
stt_bench: pass=2 wall=201 ms
stt_bench: pass=3 wall=200 ms
stt_bench: pass=4 wall=199 ms
stt_bench: pass=5 wall=206 ms
stt_bench: resident start=10.4 MB after-load=110.7 MB (+100.3 MB) mean=120.1 MB
stt_bench: runs=5 wall p50=201 ms p95=257 ms mean=213 ms min=199 max=257
stt_bench: rtf p50=0.063 p95=0.080 mean=0.066
stt_bench: transcript="said a reminder to call the dentist tomorrow morning at 9."
```

The one cold outlier on first invocation (`cold pass=1 wall=15761 ms`) was a fresh
Metal-kernel compile; the command's recorded run after that printed `270 ms` and `0.063`.

## Usability audit

At target, the feature's user-visible path was audited again:

- `auto` resolved to `metal` on this Mac's default build (`backend=metal (--backend auto)`
  above), and the `stt_backend` profile value reaches both engine loaders through
  `stt_backend::decide_for_engine_with_flash`.
- The `ruoxi: stt family=… backend=… flash=… reason=…` line is logged before the model
  loads, above ggml's device enumeration.
- No Settings row is in scope (PRD §4 Out of scope); the setting ships as `stt.backend`
  in the profile, and no dead control or friction was found.
