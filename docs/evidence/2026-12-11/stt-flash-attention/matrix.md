# RFC-0013 §4.3 — the matrix: four builds, flash attention on and off, one 30 s chunk

- **RFC:** [`docs/rfc/RFC-0013-stt-flash-attention.md`](../../../rfc/RFC-0013-stt-flash-attention.md) §4.3
- **PRD:** none yet (RFC-0013 §9 proposes the requirements; this file is the
  measurement they will carry)
- **Branch:** `feat/stt-flash-attention-bench`
- **Date:** 2026-12-11
- **Owner:** Maxxoto

## What this answers

> RFC-0013 §4.3 — for one 30 s meeting chunk, on builds that differ only in
> what CMake was told, measure every arm against today's shipping graph:
> GPU vs BLAS without flash attention, GPU vs BLAS with it, and CPU-only vs
> BLAS with it.

Three questions, from RFC-0013 §1, in the order a person asks them:

1. **GPU vs BLAS, flash attention off** — is Metal worth it on Whisper at all?
2. **GPU vs BLAS, flash attention on** — does the GPU win because of flash
   attention, or in spite of it?
3. **CPU vs BLAS, flash attention on** — is the BLAS device pulling its weight,
   or would plain `ggml-cpu` do?

## Red at the base

```
$ git stash list            # nothing stashed; the tree is the branch
$ grep -n "flash_attn" shell/src-tauri/src/*.rs
(no output — nothing in the app ever assigned it)
$ cd shell/src-tauri && cargo run --release --example stt_bench -- --help | grep flash
(no output — the bench had no such flag)
```

Before this branch there was no command that produced a number for flash
attention on any backend, and no build that could answer question 3 at all
(`vendor/whisper-rs-sys/build.rs` linked `ggml-blas` on macOS unconditionally,
so a `GGML_BLAS=OFF` build died in the final link).

## Method

| | |
| --- | --- |
| Machine | macOS 26.0.1 (25A362), **Apple M4**, 16 GB (`hw.memsize` 17179869184), Low Power Mode off (`pmset -g`: `lowpowermode 0`) |
| Model | `~/Library/Application Support/com.ruoxi.shell/models/ggml-small-q5_1.bin`, 190,085,487 bytes, sha256 `ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb` — the Whisper model the app loads by default, not Parakeet |
| Fixture | `meeting_chunk_01.wav`, 30.000 s, 16 kHz mono 16-bit PCM, sha256 `44353d16c0bba38cca4a9447220bd717de5b5c48a1dcee151ff80ade7ff1e477`, written by `bash shell/src-tauri/fixtures/stt/make-fixtures.sh /tmp/stt-fixtures` |
| Passes | `--runs 5` per arm (RFC-0012 R1's floor), 3 repetitions of every arm, one process per arm |
| Harness | `examples/stt_bench.rs` + `voice::transcribe_with_flash_attn` on this branch |
| Load | recorded before every arm (`sysctl -n vm.loadavg`); the machine was shared and drifted 5.6–20, so an arm is only compared against the arms of its own repetition |

**The four builds.** `build.rs` forwards every `GGML_*` variable to CMake
(`vendor/whisper-rs-sys/build.rs:284`), so the three CPU/GPU configurations are
environment variables, not source edits:

| Build | Command | Devices ggml registered |
| --- | --- | --- |
| `blas` | `cargo build --release --example stt_bench` | `devices = 2`, `backends = 2` — BLAS (type 3) + CPU (type 0) |
| `metal` | `cargo build --release --features metal --example stt_bench` | `devices = 3`, `backends = 3` — MTL0 (type 1) + BLAS + CPU |
| `cpu` | `GGML_BLAS=OFF cargo build --release --example stt_bench` | `devices = 1`, `backends = 1` — CPU only |
| `pure` | `GGML_BLAS=OFF GGML_ACCELERATE=OFF cargo build …` | `devices = 1`, `backends = 1` — CPU only, no Accelerate |

Two facts a second person will hit, both handled here:

- **Each build needs its own `CARGO_TARGET_DIR`.** Cargo tracks
  `rerun-if-env-changed` for a named handful of variables and **not** for the
  generic `GGML_*` pass-through, so a `GGML_BLAS=OFF` build in a target
  directory that already configured CMake with BLAS on silently reuses the BLAS
  cache and measures a binary that has a BLAS device in it.
- **The binaries must run where cargo wrote them.** A copy of one of these
  ad-hoc-signed binaries outside the build tree is SIGKILLed on this macOS:
  `kernel: (AppleMobileFileIntegrity) AMFI: '/private/tmp/stt_bench_blas' has no
  CMS blob?` … `CODE SIGNING: … denying page sending SIGKILL`. The earlier
  evidence for RFC-0012 copied binaries to `/tmp`; that is no longer runnable
  here.

**The change that made `cpu` buildable.** `vendor/whisper-rs-sys/build.rs`
linked `static=ggml-blas` on every macOS build (`if cfg!(target_os = "macos")
|| cfg!(feature = "openblas")`). A `GGML_BLAS=OFF` build removes that library,
so the link failed with `could not find native static library 'ggml-blas'`. The
link line now follows the same environment variable that removes the library,
with the reason in a comment above it.

**One command per cell:**

```bash
target/<build>/release/examples/stt_bench \
  --audio /tmp/stt-fixtures/meeting_chunk_01.wav \
  --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-small-q5_1.bin" \
  --backend blas|metal --flash-attn on|off --runs 5
```

Everything below is that command's own output — `wall p50/p95`, `resident
after-load`, the per-pass lines, `transcript`, and the engine-init lines
(`use gpu`, `flash attn`, `devices`, `backends`, `whisper_backend_init_gpu`).

## Results

### The three questions, at the machine's quietest repetition

Repetition 3, load 5.6–7.3, every arm back to back in one session. `×` is
against the shipping arm of the same repetition (`blas`, flash off).

| Arm | `--backend` | flash | wall p50 | wall p95 | RTF p50 | RSS after load | × vs shipping |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| A `blas` | `blas` | off | **2472 ms** | 2789 ms | 0.082 | 61.2 MB | 1.00 |
| B `blas` | `blas` | on | 2472 ms | 2958 ms | 0.082 | 54.8 MB | 1.00 |
| C `metal` | `metal` | off | **1418 ms** | 1622 ms | 0.047 | 76.0 MB | **1.74** |
| D `metal` | `metal` | on | **1164 ms** | 1189 ms | 0.039 | 125.3 MB | **2.12** |
| E `cpu` | `blas` | off | 7733 ms | 8438 ms | 0.258 | 75.7 MB | 0.32 |
| F `cpu` | `blas` | on | 6928 ms | 6985 ms | 0.231 | 42.9 MB | 0.36 |
| G `pure` | `blas` | off | 7769 ms | 8009 ms | 0.259 | 89.4 MB | 0.32 |
| H `pure` | `blas` | on | 7576 ms | 7634 ms | 0.253 | 42.8 MB | 0.33 |

**Question 1 — GPU vs BLAS, flash off (C vs A): 1.74× faster**, 1418 ms against
2472 ms, and the transcript is byte-identical.
**Question 2 — GPU vs BLAS, flash on (D vs B): 2.12× faster**, 1164 ms against
2472 ms — and the only transcript difference in the whole matrix is one
character (§ *Transcripts*).
**Question 3 — CPU vs BLAS, flash on (F vs B): BLAS is 2.8× faster than a
BLAS-less build**, 6928 ms against 2472 ms. Removing Accelerate as well (H,
7576 ms) changes nothing worth a decimal point: the win is the BLAS **device**
dispatching whole matmuls, not the Accelerate calls inside `ggml-cpu`.

Flash attention's own delta, read within a row pair of the same rep-3 session:

| Build | flash off | flash on | flash buys |
| --- | ---: | ---: | ---: |
| `metal` | 1418 ms | 1164 ms | **1.22×** |
| `blas` | 2472 ms | 2472 ms | 1.00× |
| `cpu` | 7733 ms | 6928 ms | 1.12× |
| `pure` | 7769 ms | 7576 ms | 1.03× |

### Every repetition, because this machine drifts

External load ranged 5.6–20 during the run; repetition 1 was taken at load
12–20 and is 2–3× slower across the board. An arm is only compared with the
arms of its own repetition.

| Arm | rep 1 (load 12–20) | rep 2 (load 6–12) | rep 3 (load 5.6–7.3) |
| --- | ---: | ---: | ---: |
| A `blas`, off | 5792 ms | 2758 ms | 2472 ms |
| B `blas`, on | 5196 ms | 2256 ms | 2472 ms |
| C `metal`, off | 1459 ms | 1205 ms | 1418 ms |
| D `metal`, on | 1310 ms | 1011 ms | 1164 ms |
| E `cpu`, off | 12743 ms | 7140 ms | 7733 ms |
| F `cpu`, on | 7933 ms | 6908 ms | 6928 ms |
| G `pure`, off | 7408 ms | 7870 ms | 7769 ms |
| H `pure`, on | 6657 ms | 6811 ms | 7576 ms |

Ratios, per repetition — the shape of the answer does not depend on the load,
only the absolute milliseconds do:

| Comparison | rep 1 | rep 2 | rep 3 | median |
| --- | ---: | ---: | ---: | ---: |
| C vs A (GPU, no flash) | 3.97× | 2.29× | 1.74× | **2.29×** |
| D vs B (GPU, flash) | 3.97× | 2.23× | 2.12× | **2.23×** |
| D vs C (flash on the GPU) | 1.11× | 1.19× | 1.22× | **1.19×** |
| F vs B (BLAS-less CPU, flash) | 1.53× | 3.06× | 2.80× | **2.80×** |

### Transcripts

Four builds × two flash settings × three repetitions = 24 transcripts, and
there are exactly **two** of them:

| Transcript sha256 (first 12) | Produced by | Text at character 167 |
| --- | --- | --- |
| `ae118830e90b` | every arm with `--flash-attn off` — `blas`, `metal`, `cpu`, `pure` | `First, the Capture system …` |
| `8dcf8c3d4b32` | every arm with `--flash-attn on` — same four builds | `First, the capture system …` |

The difference is one character:

```
len off/on: 536 536
differing chars: [(167, 'C', 'c')]
words differing: [('Capture', 'capture')]
same word sequence: True
```

Two findings follow, and they are the most load-bearing lines in this file:

- **The backend is transcript-neutral.** Metal, BLAS, CPU-only and
  Accelerate-less CPU produce the same 536 characters, three times each.
  RFC-0012's recorded reason for parking Metal ("not transcript-identical") does
  not reproduce on Whisper with flash attention off — the one-character
  difference it saw on `chunk01` is a **flash-attention** difference, not a
  GPU one.
- **Flash attention is not transcript-neutral**, and its difference is
  case-only: the same 536 characters, the same words in the same order, one
  letter capitalised differently.

### Devices, fallbacks, and what the engine said it loaded

| Build | `use gpu` | `flash attn` | `devices` / `backends` | engine-init lines (once per pass) | fallback lines per log |
| --- | --- | --- | --- | --- | ---: |
| `blas` | 0 | 0 or 1 | 2 / 2 | `no GPU found`, `whisper_backend_init: using BLAS backend` | 5 |
| `metal` | 1 | 0 or 1 | 3 / 3 | `device 0: MTL0 (type: 1)`, `found GPU device 0`, `using MTL0 backend`, then `whisper_backend_init: using BLAS backend` (`whisper.cpp:1328` — the scheduler's CPU half), `GPU name: MTL0 (Apple M4)`, `has tensor = false` | **0** |
| `cpu` | 0 | 0 or 1 | 1 / 1 | `no GPU found` | 5 |
| `pure` | 0 | 0 or 1 | 1 / 1 | `no GPU found` | 5 |

A `use gpu = 0` build never prints a `device N:` line at all — that loop lives
inside `if (params.use_gpu)` (`whisper.cpp:1304`) — so "no GPU found" on the
shipping build is not an enumeration that came back empty, it is an enumeration
that was never asked to run. That is the second half of the RFC's §1 complaint.

The Metal build reports `has tensor = false` — the pre-M5 tensor-API class
RFC-0012 §6 flagged — and still ran every pass without a crash and without a
single `unsupported` / `falling back` line.

### Per-pass, so the tail is attributable

`examples/stt_bench.rs` prints every pass on this branch. A cold first pass is
modest, not the 17–20 s outlier an earlier, load-noisy repetition produced:

```
metal, flash off, rep 3: pass=1 1622  pass=2 1329  pass=3 1378  pass=4 1449  pass=5 1418
metal, flash on,  rep 3: pass=1 1178  pass=2 1164  pass=3 1149  pass=4 1189  pass=5 1163
blas,  flash off, rep 3: pass=1 2408  pass=2 2789  pass=3 2672  pass=4 2472  pass=5 2422
```

The first pass carries ~15 % on the GPU (Metal pipeline creation, once per
process) and nothing detectable on BLAS, whose first pass is its fastest. That
cost is inside the p50, as it is for a user.

### Artifacts

| Build | `stt_bench` size | sha256 |
| --- | ---: | --- |
| `blas` | 2,404,400 B | `87b8b4990acb4958972f5518d08ec5564c93be5287e6acc0e4776b8173367cc1` |
| `metal` | 4,477,408 B | `646ae21849c543f9f3f347730678bad20eb3e2ca904ec2089977d0db188a4cdc` |
| `cpu` | 2,399,152 B | `90d576799a5ecbcd7aaa14af47b21fd424eb7def3cd5629c1d14cff2f57c308b` |
| `pure` | 2,415,184 B | `7445da75dc146c5efa181b076dd72c14ab81f543fedbcb8dabf3a0427feeb6c0` |

The Metal build is 2.07 MB larger because `GGML_METAL_EMBED_LIBRARY=ON` embeds
the kernels — the same packaging claim RFC-0012 R5 made, re-measured here.

## What these numbers decide

Against RFC-0013 §4.2's rule, which was written before this run:

| Condition | Arm C (`metal`, flash off) | Arm D (`metal`, flash on) |
| --- | --- | --- |
| 1 — ≥ 1.20× faster than the shipping arm at p50 | **pass** (2.29× median) | **pass** (2.23× median) |
| 2 — transcript byte-identical on every pass | **pass** (`ae118830e90b` on all 12 off-runs) | **fail** — one character's case (`Capture` → `capture`) |
| 3 — RSS after load inside RFC-0004 §4.7's 150 MB envelope | **pass** (76–125 MB) | **pass** (124–125 MB) |
| 4 — no crash, fallback lines no worse than today | **pass** (0 vs 5 per log) | **pass** (0 vs 5) |

So, read strictly: **the GPU passes every condition and flash attention fails
one** — by a capital letter. The RFC's §4.3.4 records that as the verdict
(Metal becomes the default; flash attention does not ship as the default until
the transcript bar is redefined in the PRD, because loosening a bar after seeing
the number is exactly what §4.2 was written to prevent).

## What this does not say

- **One machine.** An M4 with `has tensor = false`, not an M1/M2/M3, and not a
  later M-class with the tensor API. The verdict is recorded per RFC-0012's
  precedent: one machine, named, re-runnable.
- **One fixture, one model.** A 30 s synthetic-voice meeting chunk with the
  `small-q5_1` Whisper model. Not the 3.2 s PTT clip, not `base`, not
  Parakeet (whose library has no flash-attention parameter at all), and not a
  real human meeting recording.
- **No soak.** Five passes per arm, not an hour of chunks: thermal drift over a
  meeting is not measured here, and RFC-0013 §6 keeps it as a risk.
- **No transcript-count evidence on human speech.** The 24 transcripts are one
  synthetic clip; "flash attention changes one character" is a fact about this
  clip at `small-q5_1`, not a rate.
- **The load numbers are context, not control.** The machine was shared. The
  ratios held across all three repetitions; the milliseconds did not.
