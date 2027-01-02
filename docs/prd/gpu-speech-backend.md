---
feature: gpu-speech-backend
branch: feat/gpu-speech-backend
base: stage
rfc: docs/rfc/RFC-0012-gpu-speech-backends.md
surface: shell
visual: false
order: 90
depends: []
---

# Speech on the GPU

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 7/7 requirements ticked, merged in [#74](https://github.com/Maxxoto/nova-ai/pull/74); evidence in [`docs/evidence/2026-12-10/gpu-speech-backend/`](../evidence/2026-12-10/gpu-speech-backend/)
- **Refs:** [RFC-0012](../rfc/RFC-0012-gpu-speech-backends.md) (the design this
  PRD implements) · `shell/src-tauri/Cargo.toml:26` (`whisper-rs = "0.16.0"`,
  no features, so no Metal) · `shell/src-tauri/vendor/whisper-rs-sys/build.rs:260-266`
  (`GGML_METAL=ON` only behind the `metal` feature, `OFF` otherwise) · `:251-257`
  (BLAS when its own feature is on) · `:336` (static `ggml-metal` link) ·
  `vendor/whisper-rs-sys/whisper.cpp/src/parakeet.cpp:833`, `:847`, `:863`
  (device search, the "no GPU found" log, the CPU fallback) ·
  `shell/src-tauri/examples/parakeet_probe.rs` (already times a synthetic tone) ·
  RFC-0004 §4.6 (≤ 800 ms p50, ≤ 2 s p95 for ≤ 10 s) and §4.7 (< 150 MB envelope)

## 1. Problem

Every transcription this app has ever done ran on the CPU, and nobody decided
that. The build simply never asked for the GPU:

```
$ grep -n 'whisper-rs' shell/src-tauri/Cargo.toml
26:whisper-rs = "0.16.0"          # no features — and `metal` is a feature
$ sed -n '260,266p' shell/src-tauri/vendor/whisper-rs-sys/build.rs
    if cfg!(feature = "metal") { config.define("GGML_METAL", "ON"); … }
    else                       { config.define("GGML_METAL", "OFF"); }
```

So at engine init ggml enumerates two devices and parakeet.cpp reports what it
could not find (`parakeet.cpp:833`, `:847`, `:863`):

```
parakeet_backend_init_gpu: device 0: BLAS (type: 3)
parakeet_backend_init_gpu: device 1: CPU (type: 0)
parakeet_backend_init_gpu: no GPU found
parakeet_backend_init: using BLAS backend
```

On an M4 Pro, that line is a contradiction the user can read in their own
logs. The cost is no longer per-question: `meeting-secretary` and
`start-a-meeting` transcribe a meeting **continuously**, 30 seconds at a time,
for an hour on a laptop — the workload where the GPU is supposed to matter.

## 2. Solution

Make the backend a decision instead of a build accident: compile the Metal path
behind a feature, resolve the backend at engine init from a recorded verdict,
log which one was chosen and why, and record the measurement that justified it
in `docs/evidence/`. `auto` is the default and it is allowed to choose BLAS —
this PRD asks for a defensible number, not for Metal.

| Rejected | Reason |
| --- | --- |
| Turn Metal on everywhere and ship it | The reference machine is an M4 Pro, and ggml's per-op CPU fallback inserts inter-backend copy nodes that are known to crash on pre-M5 Metal devices. Enabling it without a measurement trades a working CPU path for a possible crash on the developer's own hardware. |
| Benchmark at launch and pick the faster backend | A launch-time benchmark costs the launch and produces a different answer on every machine; the verdict belongs in the repository where it can be reviewed. |
| CoreML/ANE instead of Metal | A different runtime and a different weight format; it is the question after this one, not a substitute for measuring the cheap path. |
| Ask the user to choose in Settings | A person cannot answer "Metal or BLAS" without the numbers either. The knob ships as a setting value; a UI row is a later PRD if the measurement shows a person should ever care. |
| Leave it alone and document the log line | The line is honest but the app still cannot tell whether GPU work would help an hour-long meeting. Documentation is not a measurement. |

## Northstar

- **Metric:** Real-time factor (p50) of transcribing the committed 3.219 s push-to-talk clip on the shipping default build with `--backend auto`, the default Whisper model (`ggml-base-q5_1.bin`) — lower is faster, 1.0 is real time
- **Command:** `root=$(git rev-parse --show-toplevel) && cd "$root" && log=$(mktemp) && { out=$(cd shell/src-tauri && cargo run --release --quiet --example stt_bench -- --audio fixtures/stt/ptt.wav --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin" --backend auto --runs 5 2>"$log") || { cat "$log" >&2; rm -f "$log"; false; }; } && rtf=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: rtf p50=\([0-9.]*\).*/\1/p' | head -n1) && cold=$(printf '%s\n' "$out" | sed -n 's/^stt_bench: pass=1 wall=\([0-9.]*\) ms.*/\1/p' | head -n1) && { test -n "$rtf" && test -n "$cold" || { printf 'stt_bench report did not match the expected format\nstdout:\n%s\nstderr:\n' "$out"; cat "$log"; rm -f "$log"; false; }; } && rm -f "$log" && printf 'cold pass=1 wall=%s ms\n' "$cold" >&2 && printf '%s\n' "$rtf" && awk "BEGIN{exit !($rtf <= 0.25)}"` → one number on stdout, exit 0 only when the p50 clears the target and the bench reported a `pass=1` time; the cold `pass=1 wall` is reported on stderr separately and the bench's own stderr is printed when it fails or when the report does not match the expected format (with the full report on stderr), so no empty or fabricated number is printed (anchors itself to the repo root; runs the app's own `auto` resolver on the default Metal-enabled build so the number measures the path `auto` actually selects)
- **Prerequisite:** The default Whisper model (`ggml-base-q5_1.bin`, 56.9 MB) must already be downloaded by the app to `~/Library/Application Support/com.ruoxi.shell/models/`; on a fresh clone the command exits non-zero and prints the bench's error to stderr, so download the model (or copy it there) before measuring.
- **Target:** ≤ 0.25 RTF p50 (RFC-0004 §4.6's ≤ 800 ms p50 budget for this 3.219 s clip, expressed as real-time factor)
- **Last measured:** 0.063 (pass=1 270 ms) — 2026-12-30

## 3. Requirements

- [x] R1 — A benchmark binary shall report, for one audio file, the backend it
  ran on, the model's resident bytes, wall time, real-time factor and p50/p95
  over at least five runs, and shall exit non-zero when the file is missing or
  the model cannot load.
  · evidence: docs/evidence/2026-12-10/gpu-speech-backend/R1.md
  - Serves: "Metal is faster" as a belief rather than a number.
  - Gate: `cd shell/src-tauri && cargo run --example stt_bench -- --help` → exit 0 and prints `--backend auto|metal|blas`
- [x] R2 — The crate shall build a Metal-enabled speech engine behind a single
  feature without changing the default build, and shall link `ggml-metal`
  statically so packaging needs no sidecar `.metallib`.
  · evidence: docs/evidence/2026-12-10/gpu-speech-backend/R2.md
  - Serves: the build never asked for the GPU.
  - Gate: `cd shell/src-tauri && cargo build --features metal --lib` → exit 0, and `cargo build --lib` still exits 0
- [x] R3 — When the engine initialises, it shall resolve `stt_backend`
  (`auto` | `metal` | `blas`, default `auto`) to a concrete backend from what is
  compiled, the recorded verdict, and Low Power Mode, and `auto` shall resolve
  to `blas` when Metal is not compiled in.
  - Serves: a backend nobody chose.
  - Gate: `cd shell/src-tauri && cargo test --lib stt_backend_auto_falls_back_when_metal_is_not_compiled` → `1 passed`
  - evidence: docs/evidence/2026-12-10/gpu-speech-backend/R3.md
- [x] R4 — When the engine initialises, it shall log one line naming the chosen
  backend and the reason, and shall never log the device enumeration without it.
  - Serves: `no GPU found` on a machine with a GPU, with no explanation.
  - Gate: `cd shell/src-tauri && cargo test --lib the_backend_line_names_the_reason` → `1 passed`
  - evidence: docs/evidence/2026-12-10/gpu-speech-backend/R4.md
- [x] R5 — The measurement shall be recorded in
  `docs/evidence/<date>/gpu-speech-backend/` with both backends, both
  workloads (a push-to-talk clip and ten consecutive meeting chunks), resident
  bytes, transcript equality, and the count of Metal fallback lines per chunk.
  · evidence: docs/evidence/2026-12-10/gpu-speech-backend/R5.md
  - Serves: a decision nobody can re-check.
  - Gate: `test -s docs/evidence/2026-12-10/gpu-speech-backend/R5.md` → exit 0
- [x] R6 — The recorded verdict shall be a constant the engine reads, so
  flipping `auto` between Metal and BLAS is one line of source and not a
  rebuild of the product.
  - Serves: a decision that cannot be reversed cheaply.
  - Gate: `cd shell/src-tauri && cargo test --lib auto_reads_the_recorded_verdict` → `1 passed`
  - evidence: docs/evidence/2026-12-10/gpu-speech-backend/R6.md
- [x] R7 — If the measured Metal path is slower, noisier (fallback lines per
  chunk) or not transcript-identical, the verdict shall ship as BLAS and the
  Metal build shall remain compiled but unused.
  - Serves: shipping a slower path because it was interesting.
  - Gate: `cd shell/src-tauri && cargo test --lib a_failed_verdict_keeps_the_cpu_path` → `1 passed`
  - evidence: docs/evidence/2026-12-10/gpu-speech-backend/R7.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R2–R4, R6
and R7 touch Rust and name their own `cargo test --lib` command; R2 also names
`cargo build --features metal`, because a feature that is not built is not
shipped.

## 4. Out of scope

- CoreML or ANE offload, and any model conversion to a non-ggml runtime.
- GPU work for text-to-speech (`kokoro-micro`) or for the vision path.
- A Settings row for the backend. The value ships as a setting with `auto` as
  its default; exposing it is a later PRD, and only if the numbers say a person
  should choose.
- Cloud speech of any kind; RFC-0009's offline mode is unchanged by a local GPU.
- Longer models, quantization changes, or a different Parakeet checkpoint. This
  PRD changes the backend, nothing else.

## 5. History

- 2026-12-10 — PRD written with RFC-0012, from the backend enumeration observed
  on an M4 Pro and the build flags in the vendored `whisper-rs-sys`.
- 2026-12-10 — R1 landed: `examples/stt_bench.rs` reports backend + reason,
  resident bytes, wall time, RTF and p50/p95 over five passes, and exits
  non-zero on a missing clip or an unloadable model (`docs/evidence/2026-12-10/gpu-speech-backend/R1.md`).
- 2026-12-10 — R2 landed: `metal = ["whisper-rs/metal"]` is the crate's only
  feature, `cargo build` is still the CPU/BLAS build, and the Metal build embeds
  its kernels in `__DATA,__ggml_metallib` and links `ggml-metal` statically, so
  nothing in the packaging path changed (`docs/evidence/2026-12-10/gpu-speech-backend/R2.md`).
- 2026-12-10 — R3 landed: `stt.backend` ships as `auto` in the profile, a pure
  resolver picks one of `Metal`/`Blas` from what the build compiled, the
  recorded verdict and Low Power Mode, and both engine loaders set `use_gpu`
  from that answer instead of hardcoding `true`
  (`docs/evidence/2026-12-10/gpu-speech-backend/R3.md`).
- 2026-12-10 — R4 landed: the resolver returns a `Decision` (`backend` plus the
  sentence that decided it), the engine loader prints its line before the model
  loads — so ggml's `no GPU found` enumeration always has the reason above it —
  and the four ways `auto` lands on the CPU each log a different reason
  (`docs/evidence/2026-12-10/gpu-speech-backend/R4.md`).
- 2026-12-10 — R5 landed: the measurement is recorded with both backends on
  both workloads — Metal 219 vs blas 395 ms p50 on the 3.2 s PTT clip, 591 vs
  1383 ms mean per 30 s meeting chunk, +36 MB resident, transcripts identical
  on ten of eleven runs (the exception is one trailing full stop on a chunk cut
  mid-sentence) and no per-op fallback lines. The fixture ships as a committed
  107 KB clip plus the script that regenerates the 297 s meeting recording
  (`docs/evidence/2026-12-10/gpu-speech-backend/R5.md`).
- 2026-12-10 — R6 landed: the verdict is `pub const RECORDED_VERDICT` rather
  than a function's return value, `engine_inputs()` reads it and nothing else,
  and a test fails if a second source of truth appears beside it. The constant
  still carries `Unmeasured`; R7 is what reads R5's numbers and sets it
  (`docs/evidence/2026-12-10/gpu-speech-backend/R6.md`).
- 2026-12-10 — R7 landed: `RECORDED_VERDICT` is `CpuFaster`. Metal measured
  faster and quieter than the CPU path in R5, but one of eleven runs was not
  transcript-identical, and R7's rule is a disjunction — so `auto` ships the
  CPU path even in a `--features metal` build, which stays compiled and stays
  usable for measurement. Flipping `auto` back is one line of source
  (`docs/evidence/2026-12-10/gpu-speech-backend/R7.md`).
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-11 — the crate's default feature set now includes `metal` (owner
  decision): every build carries the GPU path and `--no-default-features` is the
  CPU-only build. No verdict changes: `auto` still reads the recorded verdict for
  the family that will run, so the default build now runs Whisper on Metal and
  keeps Parakeet on the CPU. This supersedes R2's "without changing the default
  build" clause; R3's resolution and R7's verdict are unchanged.
- 2026-12-15 — northstar job: defined the metric as the real-time factor p50 of `stt_bench --backend auto` on the committed 3.219 s push-to-talk clip with the shipping default Whisper model and recorded verdict, ran it on this Mac (`backend=metal`) and measured `0.061` against the target `0.25`.
- 2026-12-20 — measure job: re-ran the northstar command on this Mac (`backend=metal`, `wall p50=192 ms`), measured `0.060` against the target `≤ 0.25` (PASS), wrote `docs/evidence/2026-12-20/gpu-speech-backend/northstar.md`, and audited the feature's user-visible path (profile setting → resolver → both loaders → log line); no dead control or friction was found.
- 2026-12-20 — review follow-up: corrected the 2026-12-15 history line's `wall p50=207 ms` pairing (207 ms over 3.219 s is ~0.064, inconsistent with the recorded `0.061`), documented the default-model prerequisite for the northstar command, and noted that the app does not preload the Whisper model — `transcribe_whisper` builds a fresh context per call and startup warms nothing — so a user's first utterance after launch can still hit the 14.5 s cold pass while the p50 northstar measures the warm path.
- 2026-12-23 — measure job: re-ran the northstar command on this Mac (`backend=metal`, `wall p50=195 ms`, `rtf p50=0.061`), measured `0.061` against the target `≤ 0.25` (PASS), wrote `docs/evidence/2026-12-23/gpu-speech-backend/northstar.md`, and re-audited the user-visible path (profile setting → resolver → both loaders → log line); no dead control or friction was found.
- 2026-12-23 — review follow-up: made the northstar command capture the bench's stderr to a temp file and print it on failure, report the cold `pass=1 wall` on stderr separately, and removed the ambiguous "recorded verdict" clause from the metric; re-ran the command (`0.059`, pass=1 `309 ms`, PASS) and updated the 2026-12-23 evidence.
- 2026-12-23 — review follow-up: the northstar command now checks that both extracted numbers are non-empty before printing anything, and on an unexpected report format dumps the bench's stdout and stderr to stderr and exits non-zero instead of printing an empty `pass=1` line; reworded "tee" to "capture" in the history and evidence, and verified the failure path prints the bench's error to stderr (the model directory was absent on re-check, so the recorded 2026-12-23 measurement stands).
- 2026-12-30 — measure job: re-ran the northstar command on this Mac (`backend=metal`, `wall p50=201 ms`, `rtf p50=0.063`), measured `0.063` against the target `≤ 0.25` (PASS), wrote `docs/evidence/2026-12-30/gpu-speech-backend/northstar.md`, and re-audited the user-visible path (profile setting → resolver → both loaders → log line); no dead control or friction was found.
