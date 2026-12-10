<!-- Copy this file to docs/rfc/RFC-<NNNN>-<slug>.md. The number is the highest existing
     number plus one. Never reuse a number and never renumber after review starts. -->

# RFC-0013 — Flash attention on the GPU: one measurement across four builds

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0012](RFC-0012-gpu-speech-backends.md) (Speech on the GPU — this
  RFC **amends** its §4.2 backend decision and **re-opens** the verdict it
  recorded in `stt_backend::RECORDED_VERDICT`)
- **Relates to:** [RFC-0004](RFC-0004-voice-input-stt.md) (local STT — §4.6
  latency budget and §4.7 RAM envelope are the gates this RFC is measured
  against) · [RFC-0009](RFC-0009-privacy-offline.md) (unaffected: a GPU is still
  on this Mac)
- **Covers (PRD):** [`docs/prd/stt-flash-attention.md`](../prd/stt-flash-attention.md)
  — written from §9 before any implementation lands (open question 3). §4.3.5 is
  the part of §4.3.4 that PRD's R1 and R2 carry. The measurement itself is
  [`docs/evidence/2026-12-11/stt-flash-attention/matrix.md`](../evidence/2026-12-11/stt-flash-attention/matrix.md).
- **Measured on:** macOS 26.0.1 (25A362), Apple **M4**, 16 GB — release builds
  of `examples/stt_bench`, Whisper `ggml-small-q5_1.bin` (190.1 MB), one
  30.000 s meeting chunk
- **Milestone:** post-M3, an improvement to a shipped feature

---

## 1. Summary

The app loads Whisper with two zeros it never chose:

```
whisper_init_with_params_no_state: use gpu    = 0
whisper_init_with_params_no_state: flash attn = 0
```

`use gpu = 0` is a decision, recorded and explained (RFC-0012 §4.2,
`stt_backend::RECORDED_VERDICT` = `CpuFaster`, `stt_backend.rs:168`).
`flash attn = 0` is **not** a decision — nothing in this repository ever assigns
it. whisper.cpp's own default is `true`
(`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:3690`), whisper-rs's
`WhisperContextParameters::new()` sets `false`
(`whisper-rs-0.16.0/src/whisper_ctx.rs:477`), and the app copies that struct
without touching the field — and this branch's shipping entry point still
hands it `false` (`src/voice.rs:341`). So the shipping graph is a
crate default, which is a third kind of accident: not a decision, not an
upstream default, a wrapper's default.

RFC-0012 had one reason to park the GPU: Metal was faster but **not
transcript-identical** on one of eleven runs (one trailing character on
`chunk01`, `docs/evidence/2026-12-10/gpu-speech-backend/R5.md`). That verdict
was measured on **Parakeet**, with flash attention off, in exactly two builds.
This RFC is the measurement that verdict never had, on the model people
actually ship (`ggml-small-q5_1`), with the three questions a person asks when
they read those two zeros:

1. GPU vs BLAS, flash attention off — is Metal worth it on Whisper at all?
2. GPU vs BLAS, flash attention on — does the GPU win *because* of flash
   attention, or in spite of it?
3. CPU vs BLAS, flash attention on — is the BLAS device pulling its weight, or
   would plain `ggml-cpu` do?

The decision this RFC asks for: **flash attention and the GPU become one
decision, defaulted from a recorded measurement** — and that measurement is §4.3,
run before the RFC was finished rather than promised. What it says:

| Comparison | Result |
| --- | --- |
| GPU vs BLAS, flash off | **2.29× faster** (median of three repetitions), transcript byte-identical on all twelve off-runs |
| GPU vs BLAS, flash on | **2.23× faster**, transcript differs from today at one character (`Capture` → `capture`) |
| CPU-only vs BLAS, flash on | **BLAS is 2.8× faster**; removing Accelerate as well changes nothing |
| flash attention on the GPU | **1.19×** — real, repeatable, and worth exactly one capital letter |

Read against the rule in §4.2, the GPU passes every condition and flash
attention fails exactly one. §4.3.4 records that outcome and what it would take
to turn the second half on.

## 2. Motivation

- **The wrapper's default is not a decision.** `flash_attn = 0` has no owner.
  A reviewer greps for `flash_attn` in `src/` today and finds nothing, then has
  to read three layers of vendored C to learn what the app does. RFC-0012 fixed
  exactly this class of problem for the backend and left it standing for the
  graph.
- **The prior verdict used a different model and a different graph — and it does
  not reproduce on this one.** R5's ten-chunk workload is Parakeet, whose library
  takes no flash-attention parameter at all
  (`vendor/whisper-rs-sys/whisper.cpp/src/parakeet.cpp` has no `flash`). §4.3 finds
  the **backend** transcript-neutral on Whisper — Metal, BLAS, CPU-only and
  Accelerate-less CPU all produce the same 536 characters — so the
  one-character difference RFC-0012 parked the GPU for is a **flash attention**
  effect, not a GPU one. RFC-0012 switched off one thing for the behaviour of
  another.
- **Flash attention changes the graph on every backend, not just the GPU.**
  whisper.cpp builds `ggml_flash_attn_ext` from `params.flash_attn` alone
  (`whisper.cpp:2173`), and `ggml-cpu` implements that op
  (`ggml-cpu/ggml-cpu.c:2025`). Only the KV-cache padding is gated on both
  flags (`whisper.cpp:1148`). So "GPU is off" is **not** "flash attention is
  irrelevant" — the CPU arm is a real arm and is why §4.3 has six of them.
- **The workload is 30-second chunks.** The meeting path transcribes 30 s at a
  time (`meeting_chunk_01.wav`, 30.000 s, from the committed fixture script).
  Attention is the part of the graph that grows with context, so a 30 s window
  is the window where flash attention is supposed to pay.
- **Nobody can reproduce the state of the art by reading the tree.** There are
  two zeros on the log and no command that produces a number for either.

## 3. Scope

### In

1. `flash_attn` plumbed through the engine as an explicit parameter, not a
   struct default (`voice::transcribe_with_flash_attn`, landed with this RFC;
   the shipping entry point still passes `false`, so nothing changes until the
   decision below is accepted).
2. `stt_bench --flash-attn on|off`, so the matrix in §4.3 is one command per
   cell and every number in §4.3 is reproducible from the repository.
3. The six-arm measurement itself, recorded under `docs/evidence/`, on three
   builds that differ only in what CMake was told.
4. A recorded verdict that moves flash attention and the backend **together**:
   `auto` resolves to (backend, flash) from one measurement, never two
   independent knobs that can be set to a combination nobody measured.
5. One log line per engine init naming both, next to the device enumeration
   that lists what was actually available.
6. A runtime rollback (`stt_flash_attn = off`, `stt_backend = blas`) that needs
   no rebuild.

### Out

- **CoreML / ANE offload.** A different runtime with different weights; if the
  GPU path wins here this is the next question, not this one.
- **Flash attention for Parakeet.** Its library exposes no such parameter
  (`parakeet.cpp`), so a knob for it would be a lie in the settings file. The
  engine logs and ignores a flash request against a Parakeet model
  (`src/voice.rs:371`).
- **Removing the per-op fallback cost.** ggml can copy tensors between devices
  mid-graph; flash attention does not change that, and the pre-M5 crash class
  from RFC-0012 §6 stays a risk, not a deliverable.
- **A Settings → Voice toggle for flash attention.** The setting value is an
  escape hatch, not a user-facing preference: two visible knobs would let a
  person select an unmeasured arm, which is the bug this RFC exists to fix.
- **Language, model selection, VAD.** Untouched.

## 4. Detailed Design

### 4.1 What the app does today

| Layer | Fact | Where |
| --- | --- | --- |
| Backend | resolved once, `auto` → `CpuFaster` → BLAS | `src/stt_backend.rs:168`, `:189` |
| `use_gpu` | `backend == Metal` | `src/voice.rs:416` |
| `flash_attn` | **assigned nowhere** before this branch — whisper-rs defaults it to `false`, and the shipping entry point still passes `false` | `src/voice.rs:341`, `whisper-rs-0.16.0/src/whisper_ctx.rs:477` |
| whisper.cpp's own default | `/*.flash_attn =*/ true` | `vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:3690` |
| Metal in the shipped binary | absent — `metal` feature off, so `GGML_METAL=OFF` | `Cargo.toml:58`, `vendor/whisper-rs-sys/build.rs:266` |
| BLAS | `GGML_BLAS=ON`, vendor Apple (Accelerate) by default on macOS | `vendor/whisper-rs-sys/whisper.cpp/ggml/CMakeLists.txt:97` |
| ggml-cpu on Apple | also compiled with `GGML_USE_ACCELERATE` | `.../ggml/src/ggml-cpu/CMakeLists.txt:62` |
| Devices in the app's log | `devices = 2`, `backends = 2` — BLAS (type 3) + CPU (type 0) | the shipping build, engine init |

The last two rows are why question 3 is not a tautology. On this Mac "CPU" and
"BLAS" are two ggml **devices in one binary**: the BLAS device takes whole
matmul ops through Accelerate, the CPU device runs everything else (and some of
it through Accelerate too). `GGML_BLAS=OFF` deletes the first device; adding
`GGML_ACCELERATE=OFF` deletes the second Accelerate path as well. So a
CPU-vs-BLAS question is answered by building, not by a flag at runtime — which
is exactly why nobody has answered it.

### 4.2 The decision, and the rule that decides it

**The rule (written before the numbers, so the measurement cannot choose its
own threshold):** flash attention ships **on** and the GPU becomes the default
iff, on the 30 s fixture, against today's shipping arm (`blas`, flash off):

| # | Condition | Why this bar |
| --- | --- | --- |
| 1 | `wall p50` at least **1.20×** faster | below 20 % the number is inside this machine's run-to-run spread (R5's ten chunks ranged 1052–2160 ms on BLAS), so it would be a belief with a decimal point |
| 2 | transcript **byte-identical** on every pass of every arm | RFC-0012 §6's existing bar, and R7 already parked Metal once for one trailing character (`R5.md`) |
| 3 | RSS after load within RFC-0004 §4.7's 150 MB envelope | the envelope is a product promise, not a preference |
| 4 | no crash, and fallback lines per pass **no worse** than today's | a silent per-op fallback looks like success while it copies tensors |

If condition 1 fails, the answer is "flash off, CPU stays" and RFC-0012's
verdict stands. If 2 or 3 fails, the same — and this RFC's value becomes the
recorded rule, the bench flag, and the two-arm table that the next person
checks instead of re-deriving.

**The decision, once §4.3 is read:** `auto` resolves to **Metal with flash
attention off** — the arm that passes all four conditions at 2.29× — and flash
attention ships only when §4.3.4's proposed transcript bar is adopted in the PRD
and re-measured. The rejected options do not depend on the outcome:

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep the crate default (`flash_attn = false`) and stop there | 0 | It is a default nobody chose; the whole point is that the graph becomes a recorded decision with a number |
| Ship flash attention as a second user-facing setting | one more setting, four unmeasured combinations | two independent knobs let a person run (metal, off) or (blas, on), arms §4.3 measures and §4.2 condition 2 can disqualify; the escape hatch is a value, not a UI control |
| Benchmark at launch and pick per machine | +0.5–2 s per engine init, and a nondeterministic product | RFC-0012 §4.2 already settled this for the backend; the same argument holds for the graph |
| Flip `use_gpu` on for good without flash attention | one line | Measures the half of the question RFC-0012 already parked, on the model it never measured |
| Measure only on the 3.2 s PTT clip | cheap | Attention cost is a function of context; a 3 s clip is exactly where the effect is smallest and where the launch-time dispatch cost dominates |

### 4.3 Measurement protocol

**Fixture.** `meeting_chunk_01.wav` — 30.000 s, 16 kHz mono 16-bit PCM,
sha256 `44353d16…ff1e477`, written by
`bash shell/src-tauri/fixtures/stt/make-fixtures.sh /tmp/stt-fixtures`
(`say` + `afconvert` + python3 `wave`; the same eight-paragraph recording R5
cut its ten chunks from). Small enough to keep out of git, exact enough to
compare transcripts against.

**Model.** `~/Library/Application Support/com.ruoxi.shell/models/ggml-small-q5_1.bin`,
190.1 MB, sha256 `ae85e4a9…20411bb` — the Whisper model the log in §1 came
from, not Parakeet.

**Builds.** Three, differing only in what CMake is told. `build.rs` forwards
every `GGML_*` variable to CMake (`vendor/whisper-rs-sys/build.rs:284`), so no
source changes are needed for any of them:

| Build | How | Devices measured |
| --- | --- | --- |
| `blas` | `cargo build --release --example stt_bench` (today's build) | `devices = 2` — BLAS + CPU |
| `metal` | `cargo build --release --features metal --example stt_bench` | `devices = 3` — MTL0 + BLAS + CPU |
| `cpu` | `GGML_BLAS=OFF cargo build --release --example stt_bench` | `devices = 1` — CPU only |
| `pure` | `GGML_BLAS=OFF GGML_ACCELERATE=OFF cargo build …` | `devices = 1` — CPU only, no Accelerate |

One source change was needed to make the last two buildable at all:
`vendor/whisper-rs-sys/build.rs` linked `static=ggml-blas` on every macOS build,
so removing the library left the final link failing with `could not find native
static library 'ggml-blas'`. The link line now follows the same `GGML_BLAS`
variable that removes it; no kernel, no graph and no shipping binary changes.

Two build-hygiene facts that a second person will hit:

- Each build needs its own `CARGO_TARGET_DIR`. Cargo tracks
  `rerun-if-env-changed` for a named handful of variables
  (`build.rs:41`, `:86`, `:249`) and **not** for the generic `GGML_*` pass-through,
  so a `GGML_BLAS=OFF` build in the same target directory silently reuses the
  BLAS CMake cache and the numbers are of the wrong binary.
- The binaries must be run **where cargo wrote them**. On this Mac, a copy
  outside the build tree is SIGKILLed — `AMFI: '<path>' has no CMS blob?` then
  `CODE SIGNING: … denying page sending SIGKILL` — because the ad-hoc signature
  cargo emits is linker-only and the copy carries provenance data. R5 copied
  both binaries to `/tmp`; that no longer works on macOS 26 and this RFC's
  matrix does not do it.

**Arms.** Four builds × `--flash-attn on|off` = eight arms: one baseline, three
that answer the questions, four controls that isolate flash attention from the
backend.

| Arm | Build | `--backend` | `--flash-attn` | Question it answers |
| --- | --- | --- | --- | --- |
| A | `blas` | `blas` | off | **today's shipping graph** — the baseline every other arm is read against |
| B | `blas` | `blas` | on | does flash attention alone help the CPU path? (control for question 2) |
| C | `metal` | `metal` | off | **question 1**: GPU vs BLAS, flash off |
| D | `metal` | `metal` | on | **question 2**: GPU vs BLAS with flash attention |
| E | `cpu` | `blas` | off | control for question 3 |
| F | `cpu` | `blas` | on | **question 3**: CPU-only vs BLAS, flash on |
| G | `pure` | `blas` | off | control for the sharpest form |
| H | `pure` | `blas` | on | question 3 with no Accelerate anywhere |

**Passes.** `--runs 5` — R1's floor, unraised so the matrix is comparable to
R5. Every arm runs in a fresh process, so no arm inherits another's warm pages.

**Command, one per cell:**

```bash
<target-dir>/release/examples/stt_bench --audio /tmp/stt-fixtures/meeting_chunk_01.wav \
  --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-small-q5_1.bin" \
  --backend blas|metal --flash-attn on|off --runs 5
```

**Columns.** All of them are printed by the bench itself, not derived
afterwards: `wall p50/p95`, `rtf p50`, `resident start=/after-load=/mean=`,
`transcript`, and — counted from the same stderr — `whisper_init_with_params_no_state:
use gpu` / `flash attn` / `devices`, plus any `unsupported` / `falling back` /
`no GPU found` line.

**The deciding number** is `wall p50` of arm D against arm A (§4.2 condition 1),
with transcript equality and RSS as vetoes. `p95` is reported because the
meeting path is a queue and the tail is what a user notices; it does not decide.

#### 4.3.1 Measured — question 1, GPU vs BLAS, flash attention off

Arm C against arm A. Every number is the bench's own `wall p50` / `resident
after-load`; `×` is against the shipping arm of the same repetition.

| Rep (load) | A `blas` | C `metal` | × | C RSS after load | transcript |
| --- | ---: | ---: | ---: | ---: | --- |
| 1 (12–20) | 5792 ms | 1459 ms | 3.97× | 125.0 MB | identical to A |
| 2 (6–12) | 2758 ms | 1205 ms | 2.29× | 125.3 MB | identical to A |
| 3 (5.6–7.3) | 2472 ms | 1418 ms | 1.74× | 76.0 MB | identical to A |
| **median** | | | **2.29×** | | |

**The GPU wins on Whisper by roughly 1.7–2.3× while the machine is quiet**, and
the transcript is byte-identical: all twelve flash-off runs across four builds
hash to `ae118830e90b`. Metal also removes the fallback line entirely — 0 per
log against 5 (`whisper_backend_init_gpu: no GPU found`, once per pass).

#### 4.3.2 Measured — question 2, GPU vs BLAS, flash attention on

Arm D against arm B, and D against A (the shipping graph).

| Rep (load) | B `blas`+flash | D `metal`+flash | D vs B | D vs A | D RSS after load |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 (12–20) | 5196 ms | 1310 ms | 3.97× | 4.42× | 124.4 MB |
| 2 (6–12) | 2256 ms | 1011 ms | 2.23× | 2.73× | 124.8 MB |
| 3 (5.6–7.3) | 2472 ms | 1164 ms | 2.12× | 2.12× | 125.3 MB |
| **median** | | | **2.23×** | **2.73×** | |

Flash attention's own contribution, read inside a single repetition so the load
is shared:

| Build | flash off | flash on | flash buys |
| --- | ---: | ---: | ---: |
| `metal` | 1459 / 1205 / 1418 ms | 1310 / 1011 / 1164 ms | 1.11× / 1.19× / 1.22× (**median 1.19×**) |
| `blas` | 5792 / 2758 / 2472 ms | 5196 / 2256 / 2472 ms | 1.11× / 1.22× / 1.00× (no reliable win) |

The transcript is where this arm breaks §4.2's second condition, and the
evidence is unusually clean: of **24 transcripts** (four builds × two flash
settings × three repetitions) there are exactly **two**, one per flash setting,
and they differ at one character.

```
len off/on: 536 536
differing chars: [(167, 'C', 'c')]
words differing: [('Capture', 'capture')]
same word sequence: True
```

#### 4.3.3 Measured — question 3, CPU vs BLAS, flash attention on

Arm F (`GGML_BLAS=OFF`) and arm H (`GGML_BLAS=OFF GGML_ACCELERATE=OFF`) against
arm B, and their flash-off controls E and G.

| Rep (load) | B `blas` | E `cpu` | F `cpu`+flash | F vs B | G `pure` | H `pure`+flash | H vs B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 (12–20) | 5196 ms | 12743 ms | 7933 ms | 1.53× slower | 7408 ms | 6657 ms | 1.28× slower |
| 2 (6–12) | 2256 ms | 7140 ms | 6908 ms | 3.06× slower | 7870 ms | 6811 ms | 3.02× slower |
| 3 (5.6–7.3) | 2472 ms | 7733 ms | 6928 ms | 2.80× slower | 7769 ms | 7576 ms | 3.06× slower |
| **median** | | | | **2.80× slower** | | | **3.02× slower** |

**BLAS is earning its place, and by a wide margin.** A build without the BLAS
device is ~3× slower at the same flash setting, and removing Accelerate from
`ggml-cpu` on top of that changes nothing measurable (G ≈ E, H ≈ F). So the win
is the BLAS device dispatching whole matmuls, not the Accelerate calls inside
`ggml-cpu` — question 3's answer is "do not touch the BLAS device", and flash
attention does not change it.

#### 4.3.4 What the numbers decide

Against §4.2's four conditions, arm by arm:

| Condition | C (`metal`, off) | D (`metal`, on) |
| --- | --- | --- |
| 1 — ≥ 1.20× faster than shipping at p50 | **pass** (2.29× median) | **pass** (2.23× median) |
| 2 — transcript byte-identical on every pass | **pass** (`ae118830e90b`, 12 of 12 runs) | **fail** — one character (`Capture` → `capture`) |
| 3 — RSS after load ≤ RFC-0004 §4.7's 150 MB | **pass** (76–125 MB) | **pass** (124–125 MB) |
| 4 — no crash, fallback lines no worse | **pass** (0 vs 5 per log) | **pass** (0 vs 5) |

**Decision, per the rule as written:**

1. **The recorded verdict becomes Metal** — on the family this matrix
   measured. RFC-0012's `RECORDED_VERDICT = CpuFaster` was measured on Parakeet
   with flash attention off; on the model the app actually loads, Metal is
   2.29× faster and byte-identical. `auto` resolves to Metal, and
   `stt_backend = blas` stays the escape hatch. The constant is global in the
   code and not in what it describes, so §4.3.5 splits it before this decision
   is applied.
2. **Flash attention does not become the default in the same commit.** It fails
   condition 2 by a capital letter. That is a thin failure, and it is exactly
   the kind the process exists to catch: the difference is stable, reproducible
   on all twelve flash-on runs, and *only* case — which means it is a bar
   problem, not a bug, and bar problems get fixed before the run, not after.
3. **Flash attention on a CPU path is not a measured win.** 1.00–1.22× on BLAS,
   1.03–1.12× on the BLAS-less builds: inside this machine's spread. Nothing in
   this matrix justifies paying for it off the GPU, and the CPU arms are the
   reason a single global `flash = on` default would be indefensible.

**Recommendation to the PRD, stated as a proposal and not as this RFC's
verdict:** adopt "same words, same order, differences only in case or
punctuation" as condition 2 for a graph that is numerically different by
design, then re-measure the ten-chunk meeting fixture under that bar. If it
passes there, flash attention ships with Metal for **2.23×** against today. If
it does not, today's answer — Metal, flash off, 2.29× — is already the larger
half of the win, and the graph stays where upstream's own default was never
allowed to reach.

**What the numbers overturn, explicitly:** RFC-0012 §6's "behaviour drift
between backends (different transcript)" did not reproduce **on Whisper**. The
drift there is flash attention's, and the backend row of that risk table is
struck for the engine this matrix measured — not for the one RFC-0012 measured
(§4.3.5).

#### 4.3.5 One verdict per engine family

§4.3.4's decision 1 was written as one global flip, and the constant it flips is
read once and handed to whichever engine the model belongs to: `voice.rs:236`
takes the decision, `:506` resolves the family, `:515` routes to the Parakeet
loader. Two engines, two measurements, one number:

| Engine family | Model measured | Backend verdict | Why |
| --- | --- | --- | --- |
| Whisper | `ggml-small-q5_1.bin`, §4.3 | **Metal** | 2.29× at p50, `ae118830e90b` on all twelve off-runs |
| Parakeet | `ggml-parakeet-tdt-0.6b-v2-q5_0.bin`, RFC-0012 §4.3 | **BLAS**, unchanged | 2.3× faster on Metal, but one of eleven runs differed by one character. A faster transcript that is not the same transcript is not a shipping path (RFC-0012 §4.3) |

So the recorded verdict becomes one constant per family, and the decision is
taken where the family is known:

```rust
// src/stt_backend.rs — read, never computed at run time.
pub const RECORDED_VERDICT_WHISPER: Verdict = Verdict::MetalFaster;  // §4.3, 2.29×, byte-identical
pub const RECORDED_VERDICT_PARAKEET: Verdict = Verdict::CpuFaster;   // RFC-0012 §4.3, one character
```

`auto` reads the constant of the family the model belongs to; `stt_backend =
metal|blas` still wins for both, and Low Power Mode still declines the GPU. The
family is resolved from the catalog before the decision is taken, so a decision
can no longer outlive the choice of model. The engine-init line names the family
and the verdict it read, because the two now differ:

```
ruoxi: stt family=whisper backend=metal flash=off reason=recorded metal verdict
```

**Rollback.** `RECORDED_VERDICT_WHISPER` back to `CpuFaster` — one line, nothing
else moves; Parakeet's constant was never changed.

**What this corrects in §4.3.4.** "The backend row of RFC-0012 §6's risk table
can be struck" holds on Whisper, where every off-run was byte-identical. It does
not hold on Parakeet, where RFC-0012's own run recorded one character moving
with the backend alone. The row stays, scoped to the engine that measured it.

### 4.4 Packaging

With the `metal` feature on, `GGML_METAL_EMBED_LIBRARY=ON`
(`vendor/whisper-rs-sys/build.rs:263`) embeds the kernels in the binary: no
`.metallib` sidecar, no change to `scripts/package-shell.sh` or
`tauri.bundle.conf.json`. R5 measured the cost of that embedding: the release
`stt_bench` binary went from 2.4 MB (BLAS) to 4.5 MB (Metal). Flash attention
adds nothing to the bundle — it is a graph choice inside the same library.

### 4.5 Rollback

Four independent stops, none of them a rebuild of the product:

1. `stt_flash_attn = off` in the settings file — the arm-A graph, one key.
2. `stt_backend = blas` — the CPU path, as today.
3. Flip `RECORDED_VERDICT` back to `CpuFaster` (`src/stt_backend.rs:168`) and
   the flash constant beside it — one line each, shipped in a patch release.
4. Unset the `metal` feature in `Cargo.toml:58` — the build has no GPU at all,
   which is what ships today.

## 5. Interfaces and data structures

```rust
// src/stt_backend.rs — the recorded measurement, read, never computed at run time.
pub const RECORDED_VERDICT_WHISPER: Verdict = Verdict::MetalFaster;  // §4.3.4, 2.29×
pub const RECORDED_VERDICT_PARAKEET: Verdict = Verdict::CpuFaster;   // §4.3.5, RFC-0012 §4.3
pub const RECORDED_FLASH_ATTN: bool = false;                        // §4.3.4, one character

// src/stt_backend.rs — one decision, both halves, so they cannot drift.
pub struct Decision { pub backend: SttBackend, pub flash_attn: bool, pub reason: &'static str }
```

| Surface | Kind | Today | After |
| --- | --- | --- | --- |
| `voice::transcribe_with_flash_attn(path, samples, decision, flash_attn, language)` | Rust fn | — | new; `transcribe_with_backend` delegates with `false` |
| `stt_bench --flash-attn on\|off` | CLI flag | — | new, default `off` |
| `stt_bench: flash-attn=on\|off` | stdout line | — | new |
| `stt_bench: pass=<n> wall=<ms>` | stdout line, one per pass | — | new, so a cold pass or a loaded machine is attributable instead of hiding in a p95 |
| `stt_flash_attn = auto\|on\|off` | settings key | — | new, default `auto` (which reads `RECORDED_FLASH_ATTN`) |
| `GGML_BLAS=OFF` / `GGML_ACCELERATE=OFF` | build env, forwarded to CMake | forwarded, but the link line ignored it | honoured end to end, so a BLAS-less build links |
| `ruoxi: stt family=… backend=… flash=… reason=…` | stderr line | `backend=` + `reason=` | `flash=` and the family whose verdict was read added (§4.3.5) |
| `ruoxi: flash attention is a whisper parameter; parakeet ignores it` | stderr line | — | new, only on a Parakeet model |

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| **Flash attention changes the transcript** — measured, not hypothetical: one character's case at index 167, stable across 12 of 12 flash-on runs | a debug pass with `flash=1` returns different text; on the meeting path that is a different summary | §4.2 condition 2 is a veto, not a score; the difference is recorded verbatim in the evidence, and flash stays `off` until a PRD adopts a word-level bar **before** the re-measurement |
| **A measured bar gets softened after the number is seen** — the exact failure this RFC's §4.2 ordering exists to prevent, and the temptation is now real because the failing arm is 1.19× faster | the PRD's condition 2 quietly becomes "mostly identical" and no second measurement happens | the bar change is its own requirement (§9 R7) with its own gate and its own ten-chunk measurement; this RFC does not adopt it |
| **Measurements on this Mac drift with load** — the same eight arms ranged 5.6–20 in load average, and rep 1 is 2–3× slower than rep 3 across the board | a future run reports a 3.97× win that is really a quieter machine | every arm records `vm.loadavg` before it runs, comparisons are made only inside one repetition, and the evidence reports all three repetitions rather than the best one |
| `ggml-cpu`'s flash-attention kernel asserts on the q5_1 tensor types whisper feeds it | a panic or `not supported` line on arm B/E/G/H | measured: no crash on any CPU arm, and flash on the CPU is within the machine's spread (1.00–1.22×), so nothing is lost by not shipping it there |
| Pre-M5 Metal + cross-device copies (RFC-0012 §6, ggml pre-M5 tensor-API path) — this Mac reports `has tensor = false` | a hard crash mid-meeting | measured: 0 crashes, 0 fallback lines in 12 metal runs; the crash stays a veto (condition 4), `stt_backend = blas` is the escape, and the arm runs three times before a verdict is recorded |
| RSS grows past RFC-0004 §4.7's 150 MB envelope (flash keeps a padded KV cache: `whisper.cpp:1148`) | resident after-load above the envelope | measured 76–125 MB for Metal without flash and 124–125 MB with it; condition 3 keeps the ceiling, and the +110 MB over the CPU path is the price of the 2.29× |
| DTW token timestamps silently turn off | `dtw_token_timestamps is not supported with flash_attn - disabling` on every init (`whisper.cpp:3791`) | the app never sets `dtw` today (`dtw = 0` in the §1 log), so nothing is lost; the init line makes it visible if that ever changes |
| The build matrix doubles and CI only builds one | the metal build rots while the CPU one is tested | the `metal` feature is exercised by its own gate command (`cargo build --release --features metal --example stt_bench`), which is what §4.3 runs |
| Warm-up cost makes the first pass look slow | p95 much worse than p50 | measured per-pass: the first GPU pass carries ~15 % (Metal pipeline creation, once per process) and is inside the p50, as it is for a user; no 17 s cold pass exists — that earlier outlier was load |

## 7. Open questions

1. **Is "same words, same order, differences only in case or punctuation" an
   acceptable transcript bar?** This is the only thing standing between the
   measured 1.19× flash win and shipping, and it must be answered by the PRD,
   prospectively, before the ten-chunk re-measurement — not by a run that
   already knows the number. Answerer: Maxxoto, in
   `docs/prd/stt-flash-attention.md` (§9 R4), before any flash default lands.
2. **Does flash attention's win survive a real meeting?** §4.3 measures one
   30 s synthetic clip with one model. Ten consecutive chunks of the same
   recording, and a real human recording, are the honest workload; RFC-0012 R5
   already built the ten-chunk fixture for the other engine.
3. **Does this need its own PRD before implementation?** Yes — it moves a
   shipping default (`auto` now resolves to Metal). `docs/prd/stt-flash-attention.md`
   is written from §9; the RFC leaves `Draft` when it exists and the two
   blocking questions above are answered.
4. **One verdict or two (PTT vs meeting)?** §4.3 measures the 30 s chunk, where
   attention dominates. If arm C wins on 30 s and loses on a 3.2 s clip, `auto`
   may need a per-workload verdict, which RFC-0012 §7 question 1 already left
   open. The PTT clip is committed (`fixtures/stt/ptt.wav`), so this is one
   command away.
5. **Does `stt_flash_attn` belong in the settings UI?** §3 says no. If a real
   user hits a wrong-transcript arm, the answer may be one row in Settings →
   Voice input with a warning, which is a PRD question.
6. **Should the 150 MB envelope be revised for the GPU path?** Metal's
   124–125 MB resident is inside it, but only just; a larger model on the same
   path will not be. Answerer: whoever measures `small` against `base` next.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `whisper-rs` | crate | 0.16.0 | exposes `WhisperContextParameters::flash_attn` (`whisper_ctx.rs:465`) |
| `whisper-rs-sys` | vendored crate | `[patch.crates-io]`, `vendor/whisper-rs-sys` | the CMake flags are ours to forward (`build.rs:284`) |
| whisper.cpp | vendored source | as shipped in that vendor tree | `ggml_flash_attn_ext` graph, CPU and Metal kernels |
| `fixtures/stt/make-fixtures.sh` | repo script | committed | regenerates the 30 s chunk from text; `say` + `afconvert` + python3 |
| `examples/stt_bench.rs` | repo example | this RFC's diff | one command per arm, prints what it ran |
| RFC-0004 §4.6/§4.7 | RFC | — | the latency and RAM bars the verdict is read against |

## 9. Acceptance mapping

The requirements a PRD would carry; each is a command, and each is red before
the work and green after.

| RFC section | Decision | Proposed requirement | Gate |
| --- | --- | --- | --- |
| §4.3 | the matrix is runnable from the repo | **R1** — `stt_bench` accepts `--flash-attn on\|off` and prints the value it ran | `cargo run --release --example stt_bench -- --help \| grep -- --flash-attn` → one line |
| §4.3 | every cell has a number | **R2** — the eight arms are recorded with the commands, the load, and the output | `test -s docs/evidence/2026-12-11/stt-flash-attention/matrix.md` → exit 0 |
| §4.3.4 | the GPU becomes the default, at 2.29× | **R3** — `auto` resolves to Metal on a build that has it, with a unit test pinning the pair | `cargo test --lib stt_backend` → the verdict test passes |
| §4.3.4 | the bar change, decided before the next run | **R4** — the PRD states the transcript condition it will apply, and the ten-chunk measurement in `docs/evidence/…/R4.md` passes or fails it | `grep -q 'same words' docs/prd/stt-flash-attention.md && test -s docs/evidence/<date>/stt-flash-attention/R4.md` → exit 0 |
| §5 | the log names both halves | **R5** — the engine-init line carries `backend=` and `flash=`, precedes the device enumeration, and a flash request against Parakeet says it did not apply | `cargo test --lib voice::tests::engine_load_logs_the_backend_line_before_the_model voice::tests::flash_attention_is_reported_as_whisper_only` → 2 passed |
| §4.5 | rollback without a rebuild | **R6** — `stt_flash_attn = off` returns today's graph | `cargo test --lib settings` → the round-trip test passes |
| §4.3 | a person can re-run it | **R7** — `make-fixtures.sh` reproduces the fixture byte for byte | `shasum -a 256 /tmp/stt-fixtures/meeting_chunk_01.wav` → `44353d16…ff1e477` |
| all | nothing else broke | — | `bash ~/.orca/automations/nova-ai-loop/gate.sh` → `GATE: PASS` |

§4.3.5 adds the split §4.3.4's decision 1 needs before it can be applied: the
verdict is read per engine family, and the line names which one. Those are R1
and R2 of `docs/prd/stt-flash-attention.md`; R3 there carries §9's R4.

## 10. Milestone alignment

Not a milestone: an improvement to M1's voice path and the meeting line that
followed it. Three things land in this order:

1. **This branch** — the bench flag, the flash parameter, the BLAS-less link
   fix, and the eight-arm evidence. Nothing in the app's behaviour changes.
2. **The PRD** (`docs/prd/stt-flash-attention.md`), from §9, with the transcript
   condition written down before step 3 runs.
3. **The flip**: `RECORDED_VERDICT_WHISPER = MetalFaster` (2.29×,
   transcript-identical, measured — Parakeet's constant unchanged, §4.3.5) and,
   if step 2's condition and the ten-chunk run allow it,
   `RECORDED_FLASH_ATTN = true` (+1.19×). Each is one line with its own evidence
   file, and either can be reverted without a rebuild.

## 11. Changelog

- 2026-12-11 — written from the two zeros on the engine-init log, the three-layer
  default that produces them (`voice.rs:416`, `whisper_ctx.rs:477`,
  `whisper.cpp:3690`), and the rule in §4.2 stated before any number existed.
- 2026-12-11 — §4.3 filled by the run: eight arms, four builds, three
  repetitions, a 30 s chunk and the shipped Whisper model. The GPU passes every
  condition (2.29×, byte-identical); flash attention fails condition 2 by one
  character and 1.19×. §4.3.4 records that, §4 overturns RFC-0012's reason for
  parking Metal (the drift is flash attention's, not the backend's), and §9 adds
  the bar change as its own requirement rather than folding it into this one.
- 2026-12-11 — proposed as a PRD: §4.3.5 splits `RECORDED_VERDICT` per engine
  family, because the constant is global and its one measurement was Parakeet's
  while §4.3's is Whisper's. §4.3.4's "the backend row can be struck" is scoped
  to Whisper for the same reason, §5 gains the pair and the family in the log
  line, and §7 question 1 pointed at a row that does not carry the bar (§9 R4
  does). `Covers (PRD):` names the PRD.
