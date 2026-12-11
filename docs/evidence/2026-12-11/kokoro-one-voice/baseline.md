# RFC-0014 §4.1 — the baseline: what the shipping binary already carries, and what Kokoro costs on the CPU

- **RFC:** [`docs/rfc/RFC-0014-one-voice-on-a-chosen-device.md`](../../../rfc/RFC-0014-one-voice-on-a-chosen-device.md) §4.1
- **PRD:** none yet (RFC-0014 §9 proposes the requirements; this file records the
  base they are measured against)
- **Date:** 2026-12-11
- **Owner:** Maxxoto

## What this answers

> RFC-0014 §4.1 — today the app builds one binary that links CoreML, carries
> ONNX Runtime's CoreML execution provider and its CPU flash-attention kernel,
> and asks for neither. What does Kokoro cost on the path it actually uses, and
> what in the artifact would have to change for a device picker to mean
> anything?

## Machine and artifacts

| | |
| --- | --- |
| Machine | macOS 26.0.1 (25A362), **Apple M4**, 16 GB (`hw.memsize` 17179869184), `Mac16,1` |
| Binary | `shell/src-tauri/target/release/examples/tts_bench`, 128,882,080 bytes, built from this tree on this machine |
| ONNX Runtime | the `aarch64-apple-darwin+coreml` distribution `ort-sys` 2.0.0-rc.13 downloads from `https://cdn.pyke.io/0/pyke:ort-rs/ms@1.28.0/`, 9,239,743 bytes → `libonnxruntime.a`, 80,425,592 bytes |
| Model | `~/Library/Application Support/com.ruoxi.shell/models/kokoro-tiny.onnx`, 325,532,387 bytes, PyTorch 2.6.0 export, single input `tokens` |
| Voices | `~/Library/Application Support/com.ruoxi.shell/models/voices-v1.0.bin`, 28,214,398 bytes |

## The accelerator is already in the binary

```
$ otool -L shell/src-tauri/target/release/examples/tts_bench | grep -ci onnxruntime
0
$ otool -L shell/src-tauri/target/release/examples/tts_bench | grep -i coreml
	/System/Library/Frameworks/CoreML.framework/Versions/A/CoreML (compatibility version 1.0.0, current version 1.0.0)
$ nm shell/src-tauri/target/release/examples/tts_bench | grep -cE "CoreMLExecutionProvider|MlasFlashAttention"
73
$ nm shell/src-tauri/target/release/examples/tts_bench | grep -E "MlasFlashAttention" | head -3
0000000100ed1674 t __Z18MlasFlashAttentionP30MlasFlashAttentionThreadedArgsPN11onnxruntime11concurrency10ThreadPoolE
0000000100ed5af4 t __Z21MlasFlashAttentionGQAP25MlasFlashAttentionGQAArgsPN11onnxruntime11concurrency10ThreadPoolE
0000000100ed10c4 t __Z26MlasFlashAttentionThreadedPvl
$ strings -n 6 shell/src-tauri/target/release/examples/tts_bench | grep -cE "^ORT_DISABLE_FLASH_ATTENTION$"
1
```

ONNX Runtime is linked **statically** (no dylib), the CoreML framework is
already on the link line, and the CoreML execution provider plus the MLAS
flash-attention kernels ship inside the binary the app already runs.

The distribution is not missing: for `aarch64-apple-darwin` the vendored
`ort-sys` ships exactly two prebuilts and both carry CoreML.

```
$ cut -f1,2 ~/.cargo/registry/src/*/ort-sys-2.0.0-rc.13/build/download/dist.tsv | grep apple
aarch64-apple-darwin	coreml
aarch64-apple-darwin	coreml,webgpu
aarch64-apple-ios	coreml
aarch64-apple-ios-sim	coreml
```

## Flash attention in this artifact is CPU code, gated by an environment variable

```
$ ar t libonnxruntime.a | wc -l
1178
$ nm -A libonnxruntime.a | grep "MlasFlashAttentionP30" | head -2
libonnxruntime.a:multihead_attention.cc.o:  U __Z18MlasFlashAttentionP30MlasFlashAttentionThreadedArgsPN11onnxruntime11concurrency10ThreadPoolE
libonnxruntime.a:flashattn.cpp.o: T __Z18MlasFlashAttentionP30MlasFlashAttentionThreadedArgsPN11onnxruntime11concurrency10ThreadPoolE
```

The only caller is `multihead_attention.cc.o` — ONNX Runtime's **CPU**
`com.microsoft.MultiHeadAttention` kernel — and the switch is the process-wide
`ORT_DISABLE_FLASH_ATTENTION` read in that kernel's constructor (the string sits
next to the `contrib_ops/cpu/bert/multihead_attention.cc` path in the same
object).

The model the app downloads contains no such node:

```
$ strings -n 6 "$HOME/Library/Application Support/com.ruoxi.shell/models/kokoro-tiny.onnx" | grep -cE "MultiHeadAttention|GroupQueryAttention"
0
$ strings -n 6 .../kokoro-tiny.onnx | grep -c "attention/Softmax"
4
```

Its attention is the raw export — `encoder/bert/.../attention/Softmax`,
`attention/value_N` — a MatMul/Softmax subgraph per ALBERT layer.

## What Kokoro costs on the CPU today

```
$ cd shell/src-tauri && cargo run --release --example tts_bench
engine init (cold):    411 ms
══ round cold ══
short en    15 chars    498 ms    2.6s audio  RTF 0.19
medium en  106 chars   1988 ms   11.4s audio  RTF 0.17
long en    315 chars   5824 ms   31.4s audio  RTF 0.19
short zh     8 chars    181 ms    1.0s audio  RTF 0.18
medium zh   29 chars    175 ms    1.0s audio  RTF 0.17
══ round warm ══
short en    15 chars    437 ms    2.6s audio  RTF 0.17
medium en  106 chars   1961 ms   11.4s audio  RTF 0.17
long en    315 chars   6347 ms   31.4s audio  RTF 0.20
short zh     8 chars    226 ms    1.0s audio  RTF 0.23
medium zh   29 chars    208 ms    1.0s audio  RTF 0.21
chunked time-to-first-audio (first sentence, 28 chars): 566 ms
```

```
$ /usr/bin/time -l ./target/release/examples/tts_bench 2>&1 | grep -E "engine init|maximum resident|peak memory"
engine init (cold):    423 ms
          1504149504  maximum resident set size
          2039040112  peak memory footprint
```

Read: synthesis is 4–6× faster than real time on the CPU path (`RTF 0.17–0.23`),
first audio after a modelled sentence is 566 ms, engine init is ~0.42 s, and the
process peaks at 1.4 GiB resident / 2.0 GiB footprint with the fp32 model
loaded. The device picker has no baseline to beat on the CPU side; the numbers
it must not regress are in this block.
