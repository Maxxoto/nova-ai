---
feature: mlx-speech-engine
branch: feat/mlx-speech-engine
base: stage
rfc: docs/rfc/RFC-0012-gpu-speech-backends.md
surface: shell
visual: false
order: 200
depends: [gpu-speech-backend]
---

# Run speech on MLX

- **Owner:** Maxxoto
- **Status:** Postponed — the owner parked it on 2026-12-10, to start on their word.
  Nothing in this PRD queues work until that line changes.
- **Refs:** `shell/src-tauri/src/stt_backend.rs:13` (the `SttBackend` enum, two
  variants today: `Metal` and `Blas`) · `:70` (`resolve`) and `:135-137` (the
  `auto` mapping) · `shell/src-tauri/Cargo.toml:52-58` (the single `metal`
  feature, off by default) · `shell/src-tauri/vendor/whisper-rs-sys/whisper.cpp`
  (the vendored ggml engine both current backends run through) ·
  `shell/src-tauri/examples/stt_bench.rs` (real-time factor, percentiles, resident
  bytes) · [RFC-0012](../rfc/RFC-0012-gpu-speech-backends.md) §4.2, §4.5 (the
  backend decision and the measurement that authorises it) · RFC-0004 §4.6, §4.7 ·
  `mlx-rs` 0.34.0 (crates.io, [oxiglade/mlx-rs](https://github.com/oxiglade/mlx-rs)),
  the Rust wrapper for Apple's MLX

## 1. Problem

Every transcription this app performs runs through ggml, and ggml offers exactly
two backends here: CPU by way of BLAS, and Metal behind a build feature that the
default build does not enable.

```
$ sed -n '13,25p' shell/src-tauri/src/stt_backend.rs
pub enum SttBackend {
    /// ggml-metal: the GPU path, only present in a `--features metal` build.
    Metal,
    /// The CPU path through BLAS: what the app has always shipped.
    Blas,
}

impl SttBackend {
    /// The name a report or a log line uses for this backend — the same
    /// spelling the setting accepts, so `backend=blas` in a benchmark and
    /// `stt_backend = "blas"` in a profile name one thing.
    pub fn name(self) -> &'static str {
        match self
```

MLX is Apple's array framework for Apple Silicon, built around unified memory and
Metal kernels, and `mlx-rs` 0.34.0 is the Rust wrapper for it. No source file in this
repository names it, in any letter case:

```
$ git grep -nwi mlx -- '*.rs' '*.ts' '*.tsx' '*.toml' '*.json' '*.py' '*.mjs' | wc -l
0
```

The search is word-bounded and source-only on purpose: the vendored ggml sources
carry the substring inside identifiers (`sumlx` in `ggml-quants.c`), which is a
float accumulator, not a mention of the framework.

So the question "would MLX transcribe faster than ggml on this Mac, at the same
transcript" cannot be answered from this tree at all. The only measured backend
decision is RFC-0012's, and it covers ggml's Metal path — a different engine with
different kernels. Anyone who asks for MLX today gets an opinion, not a number.

The owner has parked this on purpose. It is written down so the question stops
being reopened from scratch each time it comes up, and so a future run does not
mistake silence for a decision.

## 2. Solution

When the owner starts it: add `Mlx` as a third `SttBackend` behind an `mlx` cargo
feature, run Whisper through `mlx-rs`, and authorise the backend the way RFC-0012
authorises Metal — with a recorded verdict from `examples/stt_bench.rs` on real
audio. A verdict must show both a faster real-time factor **and** a
transcript-identical result. `auto` may choose `Mlx` only when that verdict
exists. The default build keeps BLAS, and the default backend keeps BLAS until the
number says otherwise.

| Rejected | Reason |
| --- | --- |
| Bridge to `mlx-swift` through `objc2` | A second language runtime and a second toolchain in the build, to reach the same Metal device the Rust wrapper already reaches. |
| Run the Python `mlx` package inside the sidecar | RFC-0002 keeps inference in the Rust core, RFC-0004 §4.1 repeats it, and packing a Python ML runtime beside the Python brain adds a second runtime to ship and notarize. |
| Replace ggml with MLX | Parakeet lives in the vendored whisper.cpp (`src/parakeet.cpp`). Replacing the engine drops a model family to gain a backend. |
| CoreML or the ANE | A different weight format and a different runtime. RFC-0012 §2 rejects it for the same job, and this PRD does not reopen it under a new name. |
| ONNX Runtime instead of MLX | A third engine with its own weight conversion, chosen by nobody. The owner asked for MLX. |
| Choose MLX because it is the newer framework | "Newer" is not a measurement. RFC-0012's verdict mechanism exists precisely to stop this. |

## 3. Requirements

Every requirement below is blocked on the owner's word. The `(blocked: ...)` marker
is what keeps the queue from picking this PRD up.

`features.py` matches the literal substring `(blocked`, so the marker is load-bearing
and the exit code is not the whole signal: a parked PRD and a malformed one both exit
1, and they are told apart by the printed line. A misspelt marker is worse than either
— it does not park silently, it unparks, and the PRD reads as queueable:

```
$ python3 ~/.orca/automations/nova-ai-loop/features.py prd-check docs/prd/mlx-speech-engine.md
prd-check: every requirement is blocked; the PRD queues no work   # exit 1, parked
$ python3 ~/.orca/automations/nova-ai-loop/features.py prd-check /tmp/typo.md
prd-check: typo.md is queueable                                   # exit 0, marker misspelt
```

So the owner's start check is that line, and an untouched PRD keeps printing it.

- [ ] R1 — A spike shall report whether `mlx-rs` builds and runs on the reference
  Mac, the toolchain and `mlx-c` steps it needs, and the license of each dependency
  it pulls in. (blocked: the owner has not started the MLX work)
  - Serves: a decision made before knowing whether the crate builds here.
  - Gate: `grep -q 'mlx-rs' docs/evidence/*/mlx-speech-engine/R1.md && grep -q 'mlx-c' docs/evidence/*/mlx-speech-engine/R1.md && grep -qi 'license' docs/evidence/*/mlx-speech-engine/R1.md` → exit 0 (the report names the crate, the `mlx-c` step and the licenses; a date-free glob, so the run's own date applies)
- [ ] R2 — `SttBackend` shall carry an `Mlx` variant behind one `mlx` cargo feature,
  and `cargo build` without that feature shall still build the shipping engine.
  (blocked: the owner has not started the MLX work)
  - Serves: a second engine that cannot break the default build.
  - Gate: `cd shell/src-tauri && cargo test --lib stt_backend_without_mlx_still_resolves_blas -- --exact` → `1 passed`
- [ ] R3 — The benchmark shall run Whisper through BLAS, Metal and MLX on the same
  audio file and report real-time factor, p50/p95 and resident bytes for each, over
  at least five runs, the transcript each produced, and whether that transcript is
  byte-identical to the BLAS one. (blocked: the owner has not started the MLX work)
  - Serves: "MLX is faster" as a belief rather than a number, and its second
    half — "at the same transcript" — as a diff rather than a promise.
  - Gate: `cd shell/src-tauri && for b in blas metal mlx; do cargo run --features metal,mlx --example stt_bench -- --backend "$b" --audio fixtures/stt/ptt.wav --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-parakeet-tdt-0.6b-v2-q5_0.bin" --runs 5 > "/tmp/stt-$b.txt"; done && diff <(grep '^stt_bench: transcript=' /tmp/stt-blas.txt) <(grep '^stt_bench: transcript=' /tmp/stt-mlx.txt)` → exit 0 (identical transcripts) or the diff that is R4's reason to refuse, with three reports naming `backend=…` and its real-time factor
- [ ] R4 — `auto` shall choose `Mlx` only when the recorded verdict says MLX was
  faster and transcript-identical, and shall otherwise stay on BLAS.
  (blocked: the owner has not started the MLX work)
  - Serves: a backend chosen because it was measured, not because it was new.
  - Gate: `cd shell/src-tauri && cargo test --features mlx --lib mlx_needs_a_verdict_before_auto_can_choose_it -- --exact` → `1 passed` (with the feature: without it the `Mlx` variant does not exist and the test asserts nothing)
- [ ] R5 — The MLX feature shall not add a runtime dependency to the default DMG,
  and `cargo build --features mlx` shall link statically or fail loudly.
  (blocked: the owner has not started the MLX work)
  - Serves: a packaging surprise found at release time.
  - Gate: `cd shell/src-tauri && cargo build --features mlx && ! otool -L target/debug/nova-shell | grep -qi mlx` → exit 0 (the build's own status, not a piped one, and no dynamic MLX library in the link line)

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R2, R4 and R5
are Rust, so `cd shell/src-tauri && cargo test --lib` and the release build are part
of the proof already.

## 4. Out of scope

- Running the language model or text-to-speech on MLX. This PRD is speech input only.
- Changing the default backend, the default model, or any catalogue row.
- Reopening the CoreML, ANE or ONNX Runtime questions.
- A Settings row that lets a person pick MLX by hand. RFC-0012 §2 rejected the
  equivalent knob for Metal, and the same reason holds.
- Anything that changes what a transcript says when the backend is faster.

## 5. History

- 2026-12-10 — PRD written and parked at the owner's request.
- 2026-12-10 — first review answered on PR #83: R1's gate lost its date placeholder
  and now demands the report's three facts, R3 reports the transcript diff R4's
  verdict reads, R4's gate builds with the `mlx` feature, R5 measures the link
  instead of the last build line, the `sed` and `grep` transcripts are verbatim, and
  the `(blocked` marker's typo behaviour is recorded where the marker is explained.
