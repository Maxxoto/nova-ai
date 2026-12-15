# RFC-0012 — Speech on the GPU: a Metal backend for Whisper and Parakeet

- **Status:** Implemented (2026-12-10) — the backend decision shipped as [#74](https://github.com/Maxxoto/nova-ai/pull/74) with `gpu-speech-backend` fully ticked; §4.2's verdict is re-opened by [RFC-0013](RFC-0013-stt-flash-attention.md), and `mlx-speech-engine` is blocked
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Desktop Companion)
- **Relates to:** [RFC-0004](RFC-0004-voice-input-stt.md) (local STT — this RFC
  **amends** its §4.6 latency budget and §4.7 RAM envelope with a device
  decision), [RFC-0009](RFC-0009-privacy-offline.md) (offline mode — unaffected,
  a GPU is still on this Mac), [RFC-0002](RFC-0002-platform-shell.md) (the Rust
  core is where inference lives)
- **Covers (PRD):** [`docs/prd/gpu-speech-backend.md`](../prd/gpu-speech-backend.md)
- **Measured on:** macOS 26.0.1, Apple M4 Pro, the shipping debug build
- **Milestone:** post-M3, an improvement to shipped features rather than a new one

---

## 1. Summary

The app transcribes speech on the CPU with a BLAS backend and always has. The
build never asked for anything else: `whisper-rs` is declared without the
`metal` feature, so `whisper-rs-sys`'s `build.rs` defines `GGML_METAL=OFF`
(`vendor/whisper-rs-sys/build.rs:260-266`). At engine init, ggml then enumerates
two devices — `BLAS (type: 3)` and `CPU (type: 0)` — finds no device of type
`GPU`/`IGPU`, and `parakeet.cpp` says so before falling back:

```
parakeet_backend_init_gpu: device 0: BLAS (type: 3)
parakeet_backend_init_gpu: device 1: CPU (type: 0)
parakeet_backend_init_gpu: no GPU found
parakeet_backend_init: using BLAS backend
```

That message is the reason this RFC exists: it is not an error, but it is a
decision nobody made on purpose, and it now costs something. The two shipped
workloads are no longer "a ten-second push-to-talk clip" — since
`meeting-secretary` and `start-a-meeting` a meeting is transcribed
**continuously**, in 30-second chunks, for an hour. This RFC records the
decision to measure the GPU and to make the backend a chosen, reported,
rollback-able property instead of a build accident.

## 2. Motivation

- **The workload changed.** PTT is one short clip per question
  (RFC-0004 §4.6: ≤ 800 ms p50 for ≤ 10 s). A meeting is 60 minutes of chunks
  back to back. A cost that is invisible per clip is a battery and thermal
  story per meeting.
- **The envelope is written down and unmeasured on the GPU.** RFC-0004 §4.7
  holds the product to a < 150 MB envelope with the model loaded; the graphs
  that produce that number run on CPU today. A Metal backend allocates its own
  device buffers and an embedded metallib, so the envelope has to be
  re-measured, not assumed.
- **The build is silently conservative.** Nothing in `Cargo.toml` records why
  Metal is off. A reader sees "no GPU found" on an M4 Pro and reasonably asks
  whether the app is broken. It is not broken; it was never asked.
- **The alternative is now documented upstream.** `parakeet.cpp` exposes
  `-DPARAKEET_GGML_METAL=ON` and reports GPU speedups up to ~4.3× on large
  TDT/hybrid models (with the honest caveat "reproduce on your own hardware"),
  and ggml's Metal backend has a per-op CPU fallback for the operations it does
  not implement. Both facts are load-bearing for the design below — as is the
  counter-fact in §6.

## 3. Scope

### In

1. A **backend-aware benchmark** that reports, for one clip on one backend:
   loaded model bytes, wall time, and real-time factor (RTF). Extends the
   existing `shell/src-tauri/examples/parakeet_probe.rs`, which already times a
   synthetic tone, into something that measures a real fixture and names the
   backend it ran on.
2. A **compile-time switch** (`metal` feature) that produces a Metal-enabled
   build without disturbing the BLAS build, and a **runtime selection**
   (`stt_backend = auto | metal | blas`) that defaults to `auto`.
3. **A reported decision**: the log line states which backend was chosen and
   why, in one line, on every engine init.
4. **A recorded measurement** in `docs/evidence/`, so "Metal is faster" is a
   number in the repository and not a belief.
5. **A rollback**: if Metal is slower, noisy, or unstable on this hardware,
   `auto` resolves to BLAS and the feature stays compiled but unused.

### Out

- CoreML / ANE offload. A different runtime with different weights; if Metal
  proves out, this is the next question, not this one.
- Cloud STT of any kind (RFC-0009 forbids it in offline mode and the product
  story forbids it generally).
- TTS on the GPU (`kokoro-micro`, RFC-0005) — separate engine, separate RFC.
- Vision models. The panel's model calls are the brain's, over the network,
  and are not ggml.
- A Settings row for the backend in this PRD. The knob ships as a setting value
  with an `auto` default; exposing it in the UI is a later PRD *if* the
  measurement says a person should ever choose.

## 4. Detailed Design

### 4.1 What the matrix looks like today

| Layer | Fact | Where |
| --- | --- | --- |
| Declared dependency | `whisper-rs = "0.16.0"`, no features | `shell/src-tauri/Cargo.toml:26` |
| Build flags | `GGML_METAL=OFF` unless the crate's `metal` feature is on; BLAS/OpenBLAS is defined when its `openblas` feature is on | `vendor/whisper-rs-sys/build.rs:251-257`, `:260-266` |
| Metal naming | with the feature, `GGML_METAL=ON`, `GGML_METAL_NDEBUG=ON`, `GGML_METAL_EMBED_LIBRARY=ON`, and `ggml-metal` is linked statically | `:260-263`, `:336` |
| Device pick | search for `GGML_BACKEND_DEVICE_TYPE_GPU` or `IGPU`; log and fall back when absent | `vendor/whisper-rs-sys/whisper.cpp/src/parakeet.cpp:833`, `:847`, `:863` |
| Observed | `BLAS (type: 3)`, `CPU (type: 0)`, `no GPU found` | the shipping debug build on M4 Pro |

### 4.2 The decision the app should make

`stt_backend` becomes a setting with three values, resolved once at engine
init:

- `auto` (default) — Metal when the build has it **and** the recorded
  measurement in this repository shows it faster for this workload **and** the
  machine is not in Low Power Mode; otherwise BLAS.
- `metal` — force it, for measurement.
- `blas` — force the CPU path, the escape hatch.

`auto` reads a **recorded** verdict, not a runtime benchmark: benchmarking at
launch would cost the launch. The verdict is a constant in the source, updated
by the PRD's own evidence, so the decision is reviewable and reversible in one
line.

### 4.3 Measurement protocol

One fixture clip (a real utterance with known text), one model, N runs, both
backends, same machine, same build profile:

| Metric | How | Why |
| --- | --- | --- |
| RTF | wall time ÷ clip duration, p50 and p95 over ≥ 5 runs | the number that decides `auto` |
| First-token latency | key-up → first transcript byte | PTT feels this, not RTF |
| Resident bytes | before load / after load / after 10 chunks | RFC-0004 §4.7's envelope |
| Transcript equality | exact text vs the BLAS transcript | a faster wrong transcript is worthless |
| Fallback noise | count of `unsupported`/`falling back` lines per chunk | silent per-op fallback is worse than no GPU |

The 4.3× figure upstream is for **large** TDT models. Parakeet in this app is
the small one; the honest prior is that the delta here will be smaller, and
possibly negative for short clips where Metal's first-dispatch cost dominates.

### 4.4 Packaging

`GGML_METAL_EMBED_LIBRARY=ON` is already what the vendored build script sets
when the feature is on, so no `.metallib` sidecar and no change to
`scripts/package-shell.sh` or `tauri.bundle.conf.json`. This is the reason the
switch is a one-line dependency change and not a packaging project.

### 4.5 Rollback

Three independent stops: `stt_backend = blas` (one setting), the compile-time
feature off (one line in `Cargo.toml`), or the recorded verdict flipped to
"BLAS faster" (one constant). None of them is a rebuild of the product.

## 5. Interfaces & Data Structures

```rust
/// Which ggml backend the speech engine runs on. `Auto` reads the verdict
/// recorded in `voice::GPU_VERDICT` — a constant this repository updates from
/// its own evidence — rather than benchmarking at launch.
pub enum SttBackend { Auto, Metal, Blas }

pub fn resolve_backend(choice: SttBackend, metal_compiled: bool, low_power: bool, verdict: bool) -> SttBackend;
```

The chosen backend is logged once per init:

```
ruoxi: stt backend = blas (auto: metal not compiled in this build)
ruoxi: stt backend = metal (auto: recorded verdict, 2.1x on the fixture)
```

## 6. Risks & Failure Modes

| Risk | Likelihood | Mitigation |
| --- | --- | --- |
| Per-op CPU fallback is not free: ggml can insert copy nodes between backends, and those crash on **pre-M5** Metal devices (llama.cpp issue #22085). The reference machine is an **M4 Pro** — exactly the affected class | **High** | Force only `parakeet` graphs that stay entirely on Metal; count fallback lines per chunk; a single crash in the evidence run parks the feature at `blas` |
| Metal is slower for short clips (first-dispatch cost), faster only for long ones | Medium | The verdict is per workload: `ptt` and `meeting` may resolve differently, and `auto` may pick BLAS for PTT while meetings use Metal |
| Resident memory grows past RFC-0004's 150 MB envelope | Medium | §4.3 measures before/after; the envelope is a gate on the PRD, not a hope |
| Thermal throttling during an hour-long meeting transfers cost to the user | Medium | measure the 10th chunk, not the 1st; stop the GPU path under Low Power Mode |
| Behaviour drift between backends (different transcript) | Low | exact-text equality is a PRD gate |
| The build matrix doubles (two ways to compile the crate) | Medium | the feature is additive; CI/gate builds the default one, and the Metal build is exercised by its own gate command |

## 7. Open Questions

1. Should the verdict be per workload (`ptt` vs `meeting`) or one number? The
   protocol in §4.3 produces both cheaply; `auto` gets simpler if one number
   wins.
2. Does `parakeet.cpp`'s graph stay on one backend in Metal mode, or does it
   hit the per-op fallback? This decides the whole risk and is answered by the
   fallback-noise column, not by an opinion.
3. Is Low Power Mode observable cheaply from the shell? If not, the guard ships
   as a setting rather than an inference.

## 8. Dependencies

- `whisper-rs`'s `metal` feature reaching `whisper-rs-sys` (vendored, patched
  via `[patch.crates-io]` — so the flag is ours to wire).
- A fixture clip with known text that can be committed (a few seconds of
  speech; RFC-0004's ephemerality rules apply to *user* audio, not to a test
  fixture).
- The meeting transcript path (`meeting-secretary`, `start-a-meeting`) to
  measure the continuous workload honestly.

## 9. Acceptance Mapping

| RFC-0004 | Today | After this RFC |
| --- | --- | --- |
| §4.6 latency budget (≤ 800 ms p50, ≤ 2 s p95 for ≤ 10 s) | unmeasured on GPU; the backend was never chosen | the budget is measured on both backends and `auto` resolves to the one that meets it |
| §4.7 RAM envelope (< 150 MB with the model) | measured for the CPU graph | re-measured with Metal's device buffers; a breach parks the feature |
| §4.1 placement | Rust core, unchanged | unchanged — the backend is inside the same crate |

## 10. Milestone Alignment

This is not a milestone. It is an improvement to M1's voice path (PTT) and to
the meeting line that followed it, taken **only** if the numbers justify it.
If they do not, this RFC's value is the verdict and the tuning knob: the app
keeps BLAS, and the next reader of `no GPU found` finds a decision instead of
an accident.

## 11. Changelog

- 2026-12-10 — status set to `Implemented` by the merge of #74; the §4.2 backend
  verdict is re-opened in RFC-0013.
- 2026-12-10 — written from the observed backend enumeration on an M4 Pro and
  the build flags in `vendor/whisper-rs-sys/build.rs`.
- 2026-12-11 — the `metal` feature became a default feature (owner decision):
  every build carries the GPU path, so `stt_backend = "metal"` needs no second
  build. §4.2's switch and §4.5's rollback are unchanged — `default = []` in
  `Cargo.toml` returns the CPU-only build — and no verdict changed: `auto` reads
  one per engine family, so the build change makes Whisper run Metal where its
  recorded verdict already said so, and leaves Parakeet on the CPU.
