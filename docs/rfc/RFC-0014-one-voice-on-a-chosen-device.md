# RFC-0014 — One voice on a chosen device: Kokoro only, Metal by default, flash attention behind a switch

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Desktop Companion)
- **Relates to:** [RFC-0005](RFC-0005-voice-output-tts.md) (voice output — this RFC
  **removes** its §4.1 fallback engine and the §4.7 rows that depend on it) ·
  [RFC-0009](RFC-0009-privacy-offline.md) (offline mode — unaffected, a GPU is still
  on this Mac and nothing leaves it) · [RFC-0012](RFC-0012-gpu-speech-backends.md) and
  [RFC-0013](RFC-0013-stt-flash-attention.md) (the same two questions —
  device and graph — asked of the STT engine; this RFC reuses their vocabulary
  and their "record the verdict, do not ship a belief" rule)
- **Covers (PRD):** none yet. §9 lists the six requirements the PRD must carry;
  that PRD is `docs/prd/kokoro-one-voice.md`, written from §9 before any
  implementation lands. The baseline measurement is
  [`docs/evidence/2026-12-11/kokoro-one-voice/baseline.md`](../evidence/2026-12-11/kokoro-one-voice/baseline.md);
  the voicepack census behind §4.6 is
  [`voices.md`](../evidence/2026-12-11/kokoro-one-voice/voices.md).
- **Measured on:** macOS 26.0.1 (25A362), Apple **M4**, 16 GB — a release build of
  `examples/tts_bench` from this tree, ONNX Runtime 1.28.0
  (`aarch64-apple-darwin+coreml`, static), Kokoro `kokoro-tiny.onnx` (325.5 MB)
- **Milestone:** post-M3, an improvement to a shipped feature

---

## 1. Summary

The app has two voices and nobody chose either. `shell/src-tauri/src/tts.rs:1-2`
says so in its own first line — *"system voices as the always-available fallback
engine (macOS `say`); the Piper-class primary engine arrives with M3"* — and the
decision it defers is still open: `speak_text` branches on a settings string and
the wildcard arm shells out to `/usr/bin/say` (`tts.rs:166`, `:186-193`), a
`tts_save_engine` command accepts exactly `"system"` or `"kokoro"` (`tts.rs:110-118`),
and the settings window offers both as one picker (`ModelRows.tsx:457`, `:563-577`)
with the caption *"macOS system voice — always available"* (`ModelSetup.tsx:24-27`).

The same binary already carries an accelerator nobody asks for. The release build
on this machine links CoreML and contains both ONNX Runtime's CoreML execution
provider and its MLAS flash-attention kernels, and Kokoro loads through a call
that never names a device:

```
$ otool -L shell/src-tauri/target/release/examples/tts_bench | grep -c onnxruntime
0
$ otool -L shell/src-tauri/target/release/examples/tts_bench | grep -i coreml
	/System/Library/Frameworks/CoreML.framework/Versions/A/CoreML (compatibility version 1.0.0, current version 1.0.0)
$ nm shell/src-tauri/target/release/examples/tts_bench | grep -cE "CoreMLExecutionProvider|MlasFlashAttention"
73
```

`kokoro_engine` calls `TtsEngine::with_paths` (`tts.rs:251`), which is
`Device::Auto`; `Device::Auto` asks
`kokoro_micro::device::compiled_gpu_providers()`, and in `kokoro-micro` 1.3.0
that list contains exactly one entry, `"CUDAExecutionProvider"`, behind a `cuda`
feature this app does not enable (`device.rs:132-140`). So `auto` resolves to
`Backend::cpu()` — not because CoreML lost a comparison, but because the crate
never offered it.

**The decision:** one engine (Kokoro), one device picker (`GPU (Metal)` by
default, `CPU (Accelerated)` as the escape hatch), and flash attention as a
visible switch that is honest about whether the loaded graph can use it. §4.2
names what loses. §4.3 is the measurement that decides whether the default is
right and whether the flash switch ever becomes load-bearing — because in the
artifact above, flash attention is reachable **only** through the CPU
`MultiHeadAttention` kernel, and the model the app downloads has no such node:

```
$ nm -A libonnxruntime.a | grep "MlasFlashAttentionP30" | head -2
libonnxruntime.a:multihead_attention.cc.o:  U __Z18MlasFlashAttentionP30MlasFlashAttentionThreadedArgsPN11onnxruntime11concurrency10ThreadPoolE
libonnxruntime.a:flashattn.cpp.o: T __Z18MlasFlashAttentionP30MlasFlashAttentionThreadedArgsPN11onnxruntime11concurrency10ThreadPoolE
$ strings -n 6 .../models/kokoro-tiny.onnx | grep -cE "MultiHeadAttention|GroupQueryAttention"
0
```

The voice picker has the opposite problem: every voice, and nothing to say about
any of them. `tts_kokoro_voices` returns `engine.voices()` unfiltered
(`tts.rs:305-315`), the voicepack on disk holds **54** entries, and `voice_label`
(`tts.rs:274-303`) renders all eight languages as `Name (US|UK|ZH|JA|ES|FR|IT|PT|HI)`
with no description, register or gender:

```
$ python3 -c "import zipfile;print(len(zipfile.ZipFile('voices-v1.0.bin').namelist()))"
54
$ python3 -c "import zipfile;print(sorted(n[:-4] for n in zipfile.ZipFile('voices-v1.0.bin').namelist() if n[0] in 'ab'))"
['af_alloy', 'af_aoede', 'af_bella', 'af_heart', 'af_jessica', 'af_kore', 'af_nicole', 'af_nova', 'af_river', 'af_sarah', 'af_sky', 'am_adam', 'am_echo', 'am_eric', 'am_fenrir', 'am_liam', 'am_michael', 'am_onyx', 'am_puck', 'am_santa', 'bf_alice', 'bf_emma', 'bf_isabella', 'bf_lily', 'bm_daniel', 'bm_fable', 'bm_george', 'bm_lewis']
```

28 of the 54 are English and none of them is described anywhere in the app.

A person picking a voice for an English answer and a person picking one for a
Chinese answer see the same flat list of 54, and nothing in the app says which
is the default, what any of them sounds like, or why one would choose one over
another. **The decision:** the picker offers the **10 English voices this RFC
lists** — five female, five male, each with one line the app owns — behind a
**language** row that has a single enabled value, `en`, until a second group
ships.

Today, on this CPU path, synthesis runs at `RTF 0.17–0.23` with first audio at
566 ms and a 1.4 GiB resident peak (`docs/evidence/2026-12-11/kokoro-one-voice/baseline.md`).
That is the block a GPU default must not regress.

## 2. Motivation

- **A second engine is a second product.** `say` and Kokoro differ in rate
  semantics (`SAY_BASE_WPM` 175 wpm at `tts.rs:62-63`, a 0.5–2.0 multiplier
  clamped to 80–500 at `:74` versus Kokoro's `speed` float passed straight to
  `synthesize_with_options` at `:405`), in voice identity (a `say -v ?` line
  parsed at `:15-38` versus `af_heart`-style ids), in interruption (a child
  process to kill at `:135-137` versus a dropped `rodio` sink at `:139`), and in
  language handling. Every bug report has to name which one the reporter used,
  and the settings file has to say which one a profile means.
- **The fallback is not even a fallback.** `speak_text` reads
  `settings.tts.engine` and branches; an empty or stale value falls into the
  `say` arm (`tts.rs:186`). Because `settings::normalize` validates
  `tts.rate` and nothing else about TTS (`settings.rs:303-305`), a profile can
  hold `engine: "system"` and a macOS voice name for years — the settings test
  fixture already does exactly that (`settings.rs:772-775`, `voice: "Tingting"`).
  Handed to Kokoro, that name is `Voice not found: Tingting`
  (`kokoro-micro src/lib.rs:522`) on every read-aloud, which is the failure mode
  R1's migration exists to prevent.
- **The accelerator costs nothing to reach and everything to keep ignoring.** The
  build already links `CoreML.framework` (`ort-sys build/static_link/mod.rs:37-39`)
  and already downloads the `+coreml` ONNX Runtime, because for
  `aarch64-apple-darwin` the vendored `ort-sys` ships no CoreML-less prebuilt
  (`build/download/dist.tsv`: `coreml` and `coreml,webgpu` only). A reader who
  profiles this app on an M4 sees one core busy while the GPU idles and has no
  setting, log line or test that explains the choice.
- **"Metal" is a question the product already asks elsewhere.** `stt.backend`
  answers it for transcription (`stt_backend.rs:13-25`, values `auto | metal |
  blas`) and `stt.flash_attn` answers the graph half (`:88-93`). A TTS engine
  that is CPU-only, with no knob and no reported provider, is the same accident
  RFC-0012 and RFC-0013 spent two documents removing from the microphone.
- **A flash-attention switch that does nothing is worse than no switch.** The
  MLAS flash kernel in this artifact is reachable only from
  `com.microsoft.MultiHeadAttention`; the shipped Kokoro export has raw
  MatMul/Softmax attention (`.../attention/Softmax`, 4 occurrences, 0 fused
  ops). Shipping a toggle labelled "Use flash-attention for speed-up" against
  that graph would be a placebo the settings window sells. Recorded here so the
  PRD cannot quietly ship it.
- **Nothing measured the voice on the accelerator.** `examples/tts_bench.rs` has
  timed the CPU path since RFC-0005 but prints no provider and takes no device
  flag (its whole body is `synthesize_with_options` on the default engine), so
  "Metal would be faster" is a belief with no command behind it.
- **54 names is a menu, not a choice.** The voicepack ships 54 voices across
  eight languages (`voices-v1.0.bin`, npz entry names) and the picker lists all
  of them, in the order the engine returns them, with a label that is only
  `Name (region)` (`tts.rs:274-303`). A person who wants "a calm narration
  voice" has no way to find it, and the default — `af_heart`, only because an
  empty setting falls through to that literal at `tts.rs:171-175` — is invisible
  among them.
- **Nothing says which language the voice speaks.** The setting is `tts.voice`
  alone; there is no `tts.language`, so a voice *is* the language, silently. The
  STT side already made the pair explicit (`stt.language`, `stt_language.rs`,
  PRD `transcribe-my-language` R1) and displays it next to the model
  (`ModelRows.tsx:716`), while its picker is not wired anywhere in the UI at all
  — `setSttLanguage` (`:255`) is never called. Adding a TTS language row is the
  first language *control* in the app, which is a reason to keep it a closed set
  of its own (`tts_voice.rs`) rather than a free-text field.
- **The app answers in Chinese and the voice list cannot say so.** Every voice
  is offered regardless of script, and the engine takes its language from the
  voice (`kokoro-micro src/lib.rs:387-393`), so a `zf_xiaoni` profile reads
  English badly and an `af_heart` profile reads Chinese badly, with no setting
  that admits the pairing is the problem.

## 3. Scope

### In

1. **Delete the second engine.** Remove `say` from the app: `SystemVoice`,
   `parse_say_voices`, `say_voices`, `tts_list_voices`, `SAY_BASE_WPM`,
   `tts_test_voice`, `Speaking::System`, the `_ =>` arm of `speak_text`, the
   `say` branch of `stop_speaking`, the `tts_save_engine` command, its two tests
   (`tts.rs`), and the UI option that reaches them (`ModelRows.tsx:43`,
   `:251`, `:298-300`, `:457`, `:563-577`, `ModelSetup.tsx:24-27`).
2. **`tts.backend = "metal" | "cpu"`, default `"metal"`**, resolved once at
   engine load and reported in one log line. `metal` means ONNX Runtime's
   CoreML execution provider through a vendored `kokoro-micro`; `cpu` means the
   `CPUExecutionProvider` the app runs today.
3. **A vendored `kokoro-micro`** (`shell/src-tauri/vendor/kokoro-micro`, wired by
   `[patch.crates-io]` beside the existing `whisper-rs-sys` patch at
   `Cargo.toml:48-49`) that adds a CoreML GPU provider to
   `compiled_gpu_providers()`/`builder_for()`, accepts `metal` as a device name,
   and passes a CoreML model cache directory so the second launch does not
   re-compile the graph.
4. **`tts.flash_attn = "on" | "off"`, default `"on"`**, an explicit engine
   parameter that resolves to ONNX Runtime's process-wide
   `ORT_DISABLE_FLASH_ATTENTION` policy before a session is created, plus a
   settings row that says whether the loaded graph can use it.
5. **A fused-attention Kokoro artifact** (`scripts/optimize-kokoro.py`, an
   `onnxruntime.transformers.optimizer` pass that rewrites the ALBERT attention
   into `com.microsoft.MultiHeadAttention`), added to `TTS_CATALOG` as a
   measured, opt-in second entry. Without it, item 4 is a switch with nothing to
   switch — this is why it is in scope rather than "later".
6. **The measurement** in §4.3, recorded under `docs/evidence/`, with the
   device-matrix flags added to `examples/tts_bench.rs` (`--backend`,
   `--flash-attn`, `--runs`, `--wav`), so every number in the PRD's evidence is
   one command.
7. **Migration in `settings::normalize`**: a profile written with
   `engine: "system"` loses the key; a `tts.voice` that is not a Kokoro voice id
   resets to the default instead of failing every read-aloud
   (`Voice not found`, `kokoro-micro src/lib.rs:522`); and a `tts.voice` that is
   a Kokoro id but not in this RFC's catalogue (`af_sarah`, `zf_xiaoni`) resets
   to the language default with one log line naming what it replaced.
8. **A curated voice catalogue and a language row**: ten English voices in two
   groups, each with the app's own one-line description (§4.6), a closed
   `tts.language` whose only enabled value is `en`, `tts_kokoro_voices` filtered
   to the catalogue, and a Settings row for the language beside the voice
   picker.

### Out

- **A second GPU provider.** `webgpu` exists as a prebuilt for this target
  (`coreml,webgpu`) and is the other way to reach Metal on macOS; rejected in
  §4.2 with the reason, not deferred silently.
- **Replacing ONNX Runtime with MLX.** `docs/prd/mlx-speech-engine.md` is
  Postponed on the owner's word and it targets transcription. A TTS engine swap
  would be its own RFC.
- **Changing what `read_aloud` means.** The toggle stays off by default
  (`settings.rs:358`); this RFC changes the engine behind it, not the default.
- **Removing the download.** Kokoro stays a 354 MB download
  (`models.rs:127-155`, 325.5 MB model + 28.2 MB voices). §6 records what that
  costs a person who never downloads it, now that `say` is not there.
- **A `tts.backend = "auto"`.** §4.2 explains why a third name would be a synonym.
- **The STT side of both settings.** `stt.backend` and `stt.flash_attn` are
  RFC-0012/0013's; their values are read, never changed, here.
- **Quality work on the voice itself** (prosody, cloning, extra voices). Untouched.
- **A second language's voices.** The pack already holds 8 Mandarin, 5 Japanese,
  3 Spanish, 3 Portuguese, 4 Hindi, 2 Italian and 1 French voice, and none of
  them is offered yet: a voice group ships with its own copy and its own gate,
  and adding one is an enum variant plus ten table rows, not a filter change.
- **Per-sentence script switching.** RFC-0005 §4.6 promised a per-sentence
  language pick ("mixed sentences are read by the dominant script's voice");
  with one language enabled there is nothing to switch between, and the code
  never implemented it (`split_sentences` at `tts.rs:392-409` splits punctuation,
  not script). Recorded here so the promise is not quietly dropped.
- **Removing the hidden voices from the download.** The other 44 stay in the
  28.2 MB voicepack; the catalogue hides them, the file keeps them, and a
  catalogue edit brings one back without a re-download.

## 4. Detailed Design

### 4.1 What the system does today

| Layer | Fact | Where |
| --- | --- | --- |
| Engine choice | a string in the profile, `system` or `kokoro`, default `kokoro` | `settings.rs:112-119`, `:183-197` |
| Engine dispatch | `match engine.as_str()`, `"kokoro"` arm, `_ =>` runs `say` | `tts.rs:166-198` |
| `say` invocation | `Command::new("say") -v <voice> -r <wpm> <text>`, rate = 175 wpm × setting, clamped 80–500 | `tts.rs:62-63`, `:74-82`, `:189-197` |
| Voice lists | `say -v ?` parsed to `SystemVoice{name,lang}`; Kokoro ids labelled by language prefix | `tts.rs:15-58`, `:274-303` |
| Interruption | a `say` child killed, or a `rodio` sink dropped | `tts.rs:121-142` |
| Engine load | `TtsEngine::with_paths` → `Device::Auto`; no device is ever named | `tts.rs:228-262`, `kokoro-micro src/lib.rs:156-158`, `device.rs:172-176` |
| GPU providers the crate can register | `["CUDAExecutionProvider"]`, behind `cuda` | `device.rs:132-140`, `:160-176` |
| GPU providers the artifact carries | CoreML (and no Metal/WebGPU provider entry point) | §4.1 evidence: `nm` lists `OrtSessionOptionsAppendExecutionProvider_CoreML` among the accelerator factories and no Metal one |
| Flash attention lever | `ORT_DISABLE_FLASH_ATTENTION`, read in the CPU `MultiHeadAttention` kernel constructor | `multihead_attention.cc.o` → `flashattn.cpp.o` (`MlasFlashAttention`), same object |
| Flash attention reachability | 0 `MultiHeadAttention` nodes in `kokoro-tiny.onnx`; attention is `.../attention/Softmax` | model string scan |
| Normalisation | `normalize` validates `tts.rate` only — not `engine`, not `voice` | `settings.rs:303-305` |
| Measured today | init 411–423 ms; `RTF 0.17–0.23`; first audio 566 ms; 1.4 GiB resident, 2.0 GiB footprint | `examples/tts_bench`, `baseline.md` |

Two zeros are worth naming, because they are the shape of the problem: the
device is never asked for, and the leaning of the crate's own `Device` enum
(`Auto | Cpu | Gpu | GpuIndex`, `device.rs:18-33`) is invisible to the app
because only `with_paths` is called.

### 4.2 The decision, and the rule that decides it

**The decision, in three sentences.** Kokoro is the only engine; `say` is
deleted. The device is a setting with two values — `metal` (ONNX Runtime's
CoreML execution provider, default) and `cpu` (today's path) — resolved at
engine load and printed in one line. Flash attention is a setting with two
values, `on` (default) and `off`, implemented as ONNX Runtime's fused-attention
policy and **honest about reachability**: the row states that the loaded model
has no fused attention and therefore does not use it, until R4's artifact
replaces the download.

The one thing this RFC cannot decide by preference is whether CoreML is worth
its first-audio cost, so §4.3 writes the rule before the numbers:

| # | Condition | Why this bar |
| --- | --- | --- |
| 1 | `RTF p50` on the long case at least **1.10×** faster than the CPU arm, over ≥ 5 passes | below 10 % the difference is inside this machine's run-to-run spread (`baseline.md` shows 5,824 vs 6,347 ms on the same arm) |
| 2 | time-to-first-audio no worse than **1.25×** the CPU arm's 566 ms | CoreML compiles the graph at session load; a voice that starts a second later is a regression the RTF win does not pay for |
| 3 | audio **equivalent** to the CPU arm: identical duration within 50 ms, `max|Δsample| ≤ 0.02`, no clipping | backends reorder float math; bit-equality is the wrong bar, a different voice is the wrong result |
| 4 | resident peak after load within **1.6×** today's 1.4 GiB | CoreML allocates its own buffers on a 16 GB machine that already peaked at 2.0 GiB footprint |
| 5 | no crash, and CoreML fallback lines no more frequent than one per synthesis | a per-op fallback looks like success while copying tensors across the bus |

If condition 1, 2 or 4 fails, `DEFAULT_TTS_BACKEND` flips to `Cpu` in one line
and the picker keeps `metal` as the measured-loser option, exactly as
`stt_backend::RECORDED_VERDICT` does for the microphone (`stt_backend.rs:198`).
Conditions 3 and 5 failing is a defect, not a verdict: a GPU that changes the
voice or falls back per op is not shipped at all.

**What loses, and why:**

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep `say` as the fallback for a missing model | 0 today, one extra engine forever | Two rate semantics, two interruption paths, two voice vocabularies, and a settings value (`engine`) that has to keep being migrated. The product has one voice in every locale; a fallback that only exists on macOS contradicts that and is unavailable on the platform the shell already builds for |
| Keep the engine picker, default it to Kokoro | one line | The picker's other value is the thing R1 deletes. A control whose second option should never be chosen is a bug report generator |
| Add `tts.backend = "auto"` as a third value | one more name, no new behaviour | There is one GPU provider on this platform and the engine already demotes itself to the CPU when a GPU inference fails (`fallback_to_cpu`, `kokoro-micro src/lib.rs:308-313`, called from `synthesize_with_options` at `:362-369`). `auto` would name a state the engine reaches anyway, and RFC-0013 §4.2 already argued against knobs that select unmeasured arms |
| Reach Metal through the **WebGPU** provider (`coreml,webgpu` prebuilt) | a different 9 MB ONNX Runtime, a provider with a smaller covered-op set for this graph | CoreML is the provider ONNX Runtime documents for Apple GPUs and it also uses the Neural Engine; WebGPU's macOS backend is Dawn-on-Metal, one layer younger on this runtime. Revisit only if §4.3 shows CoreML partitioning this graph badly |
| Run the attention optimiser at session init in Rust | no new artifact | ONNX Runtime's transformer optimiser is a Python tool (`onnxruntime.transformers`) with no C-API binding; `GraphOptimizationLevel::Level3` (`device.rs:233-237`) runs the built-in fusion set only. The fused graph must be built ahead of time, so it is a catalog artifact, not a runtime step |
| Ship `tts.flash_attn` as a value with no UI (RFC-0013's call for STT) | 0 | The owner asked for a visible switch with its own explanation. The honesty problem it creates is solved by making the row report its own state (§4.4) instead of hiding the switch |
| Default `tts.flash_attn` to `off` until the fused artifact ships | 0 | The default is the owner's product decision and it becomes correct the moment R4 lands. What is not acceptable is a default that *claims* a speedup today, which §4.4's state line prevents |
| Keep `cpu` as the only backend and document why | 0 | Not a decision anyone made; the accelerator is already in the binary and the question "is the GPU worth it for 82 M parameters of encoder plus vocoder" has never been asked with a number |
| Keep all 54 voices in the picker | 0 | 26 of them are for languages this app cannot answer in with any help from the settings file, and the app owns no copy for any of the 54 — a list of 54 names is a search problem, and the first screen of it is a coin toss |
| Filter to the 28 English voices and stop there | one `starts_with` | The 18 that remain beyond the owner's ten are register-neighbours with no distinguishing copy (`af_sarah` next to `af_heart`, `am_eric` next to `am_adam`); a longer list of undescribed English voices is the same problem at half the size |
| Hard-code the ten in `ModelRows.tsx` | one array | The shell is the only place that can validate `tts.voice` and reset it in `normalize`; a list in the UI would let a settings file hold a voice the picker cannot show, and the two would drift on the first change. The STT rows already live in one module for this reason (`ModelRows.tsx:1-12`) |
| Group by language only, no gender split | one grouping key less | The owner's ten exist to be chosen by how they sound; five female and five male in two labelled groups is the shortest path from "I want a male narrator" to a voice |
| Ship the language row when a second language ships | 0 today | A language that only exists inside a voice id is the current bug (§2). The row also carries the "English only" fact to the person who turns read-aloud on for a Chinese answer |

### 4.3 Measurement protocol

One machine, one model, one build, four settings-arms plus the fused artifact:

| Arm | Device | Fused graph | What it answers |
| --- | --- | --- | --- |
| A | `cpu` | no | today (reference for equivalence) |
| B | `metal` | no | is CoreML worth it on the graph that ships? |
| C | `cpu` | yes | does the fused graph help the CPU path at all? |
| D | `metal` | yes | does flash attention matter where the GPU took the graph? |

Commands (one process per arm, ≥ 5 passes, one repetition each of three):

```bash
cd shell/src-tauri
for arm in "cpu off" "metal off" "cpu on" "metal on"; do
  set -- $arm
  cargo run --release --example tts_bench -- \
    --backend "$1" --flash-attn "$2" --runs 5 --wav "/tmp/tts-$1-$2.wav"
done
```

`tts_bench` grows four flags and prints, per arm: `provider=` (from
`TtsEngine::backend()`, `kokoro-micro src/lib.rs:261-263`), `flash=` (the policy
it set), `init_ms`, `tta_ms` (first sentence), `rtf_p50`/`rtf_p95` on the long
case, `peak_rss_bytes`, `fallback_lines`, and the WAV path for the equivalence
check. Fixtures are the five sentences already in `examples/tts_bench.rs:35-45`
(short/medium/long English, short/medium Chinese) at `af_heart`, rate 1.0 — the
same text for every arm, so a difference is attributable to the arm.

The fused artifact is produced by:

```bash
uv run python scripts/optimize-kokoro.py \
  --model "$HOME/Library/Application Support/com.ruoxi.shell/models/kokoro-tiny.onnx" \
  --out /tmp/kokoro-fused.onnx --num-heads 8 --hidden-size 256
strings -n 6 /tmp/kokoro-fused.onnx | grep -cE "MultiHeadAttention"   # gate: ≥ 1
```

`num_heads`/`hidden_size` are parameters, not guesses: the script prints the
attention shapes it matched and fails when the count is zero, so a fusion that
silently did nothing cannot become a catalog entry. R4's evidence file records
the op census before and after.

What the numbers are read against is §4.2's five conditions, and nothing else.
A speedup that fails condition 3 (equivalent voice) is not a speedup.

### 4.4 Packaging

Nothing new ships in the bundle for `tts.backend`: CoreML is already linked on
every apple target (`ort-sys build/static_link/mod.rs:37-39`), ONNX Runtime is
already static (no dylib in `otool -L`), and the `+coreml` prebuilt is already
the one downloaded for `aarch64-apple-darwin` (`build/download/dist.tsv`), so
the vendored patch adds code, not bytes. The `coreml` cargo feature on the
`ort` dependency is what makes `ort::ep::CoreML` exist to call
(`ort-2.0.0-rc.13 src/ep/mod.rs:371-376`); its provider options —
`ComputeUnits::CPUAndGPU`, `ModelFormat::MLProgram`, `with_model_cache_dir`
(`src/ep/coreml.rs`) — are the three knobs the vendored `kokoro-micro` sets, and
the cache directory points at the app's data dir so a CoreML compile happens
once per model, not once per launch.

The only artifact-size change in the RFC is R4's fused model: a second
`kokoro-tiny`-sized ONNX file. If §4.3 says the fused graph wins, the catalogue
entry replaces the current download rather than adding one, so the installed
size stays ~354 MB per profile; if it does not win, the entry is never
published and the setting reports itself inactive (§4.5, and the row's state
line below).

The settings rows, quoted because the wording is the deliverable:

| Row | Control | Help |
| --- | --- | --- |
| Voice device | picker: `GPU (Metal)` (default) · `CPU (Accelerated)` | "Where the voice model runs. Metal uses the GPU through Core ML; CPU runs ONNX Runtime's accelerated kernels." |
| Flash attention | switch, on by default | "Use flash-attention for speed-up." — and, while the loaded model has no fused attention: "Not used by the current voice model." |

The second label is deliberately not "CPU (Accelerated with BLAS)": the linked
artifact contains no BLAS entry point at all (`nm libonnxruntime.a | grep -c
_cblas_` → `0`), so the CPU provider is MLAS/KleidiAI kernels and calling it
BLAS would be the same class of unverified claim this RFC removes elsewhere. The
STT row keeps its `blas` name because ggml on that path really is BLAS-linked.

### 4.5 Rollback

Four stops, one of them a rebuild-free setting:

1. `tts.backend = "cpu"` — the escape hatch, takes effect on the next engine
   load (`reload_on_device`, `kokoro-micro src/lib.rs:276-300`), no reinstall.
2. `tts.flash_attn = "off"` — sets `ORT_DISABLE_FLASH_ATTENTION=1` before the
   next session, which is what every profile does today by not having the
   variable at all.
3. Flip `DEFAULT_TTS_BACKEND` to `Cpu` in `tts_backend.rs` — one line, shipped in
   a patch release, the same shape as `stt_backend::RECORDED_VERDICT`.
4. Delete the vendored patch and the `[patch.crates-io]` line
   (`Cargo.toml:48-49`) — the app returns to `kokoro-micro` 1.3.0 as published,
   CPU-only.

5. Delete the catalogue filter (`tts_voice::catalogue`) — the picker returns to
   all 54 engine voices, and `normalize` stops resetting ids it no longer
   recognises, so a hidden voice survives a profile downgrade.

**Not reversible at runtime:** R1. Deleting `say` has no settings value that
brings it back; the rollback is a code revert, and §6 records what that costs a
fresh profile in the meantime. This is stated here rather than discovered later,
because it is the one part of this RFC a person cannot undo with a key.

### 4.6 The voice catalogue and the language row

**Today.** `tts_kokoro_voices` (`tts.rs:305-315`) maps every id the engine reports
through `voice_label` (`:274-303`) and returns it; the UI turns that into one flat
`voiceOptions` list (`ModelRows.tsx:563-577`) with no group and no description.
There is no `tts.language` key at all, so the voice is the language.

**The catalogue.** Ten voices, in two groups, each with one line the app owns —
not the model card's prose, so the wording can be edited without touching the
engine:

| id | Name | Group | Description |
| --- | --- | --- | --- |
| `af_heart` | Heart | Female English | Warm and natural — the default narration voice. |
| `af_bella` | Bella | Female English | Energetic and expressive delivery. |
| `af_nova` | Nova | Female English | Crisp and clear, for product voiceovers. |
| `af_sky` | Sky | Female English | Bright and conversational. |
| `bf_emma` | Emma | Female English | Polished British narration. |
| `am_adam` | Adam | Male English | Steady, general-purpose narration. |
| `am_michael` | Michael | Male English | Clear and restrained delivery. |
| `am_onyx` | Onyx | Male English | Deep vocal timbre. |
| `am_puck` | Puck | Male English | Casual and lighter — vlog style. |
| `bm_fable` | Fable | Male English | Storytelling and audiobook narration. |

All ten exist in the shipped voicepack — 54 entries, 28 of them English, the ten
present in the file the app downloads
([`voices.md`](../evidence/2026-12-11/kokoro-one-voice/voices.md)) — and the check
that keeps that true is a test, not a comment (§9 R7).

**Shapes.**

```rust
// src/tts_voice.rs — the voices the app offers, and the language that gates them.
pub enum TtsLanguage { En }                       // one variant until a group ships
pub enum VoiceGroup { FemaleEnglish, MaleEnglish } // the picker's two headings
pub struct TtsVoice {
    pub id: &'static str, pub name: &'static str,
    pub group: VoiceGroup, pub description: &'static str,
}
pub const VOICES: [TtsVoice; 10] = [ /* the table above */ ];
pub fn default_voice(language: TtsLanguage) -> &'static str;      // "af_heart"
pub fn catalogue(engine_voices: &[String]) -> Vec<&'static TtsVoice>; // VOICES ∩ engine
```

**Rules the implementation has to keep.**

- The catalogue is the only source of a picker entry. `tts_kokoro_voices` returns
  `catalogue(engine.voices())`, so an id the pack lost cannot become a dead
  option, and an id the catalogue never names cannot appear.
- `tts.language` is a closed set with the same shape as `stt_language`
  (`stt_language.rs:37-52`): `from_setting` maps anything unrecognised to `En`,
  `name()` is what the settings file stores, `label()` is what a sentence says.
- `normalize` resets a `tts.voice` that is not in the catalogue to
  `default_voice(language)` and logs one line —
  `ruoxi: tts voice af_sarah -> af_heart (not in the catalogue)` — so the
  person who had `af_sarah` sees why the voice changed instead of finding a
  different one.
- The picker is the existing `Picker` with `groups` (`ModelRows.tsx:811-818`),
  headed `Female English · 5` and `Male English · 5`, each option `Name` with the
  description as its secondary line. The language row sits above it: label
  `Voice language`, a picker whose only option is `English`, help *"More
  languages arrive with their voices. Each one needs a voice in the pack."*
  A single-option picker is deliberate: it shows where the next language goes
  instead of hiding the concept until the day it is needed.

**What this costs a Chinese answer, recorded rather than discovered.** The app
answers in Chinese (RFC-0005 §4.3; `split_sentences` at `tts.rs:392-409` already
splits `。！？`), and the engine takes the phoneme language from the voice
(`kokoro-micro src/lib.rs:387-393`). With an English voice selected, Chinese text
is phonemized as English. Until a `zh` group ships, the app reads it badly and
says so once per answer:
`ruoxi: tts reading CJK text with an English voice (no zh voice is enabled)`.
The alternative — silence when the script does not match — was rejected: a person
who turned read-aloud on wants to hear the answer, and the fix is visible one row
above the voice.

**What it does not cost.** No download change: the other 44 voices stay in the
28.2 MB voicepack, so §4.4's packaging numbers are unchanged, and a later
language group re-uses them without a re-download.

## 5. Interfaces and data structures

```rust
// src/tts_backend.rs — the recording, read at engine load, never computed at run time.
pub enum TtsBackend { Metal, Cpu }
pub enum FlashAttn { On, Off }
pub const DEFAULT_TTS_BACKEND: TtsBackend = TtsBackend::Metal;   // §4.2, owner's default
pub const DEFAULT_FLASH_ATTN: FlashAttn = FlashAttn::On;         // §4.2, owner's default
pub struct TtsDecision { pub backend: TtsBackend, pub flash: FlashAttn, pub reason: &'static str }
```

| Surface | Kind | Today | After |
| --- | --- | --- | --- |
| `tts.backend = "metal" \| "cpu"` | settings key | — | new, default `"metal"` |
| `tts.flash_attn = "on" \| "off"` | settings key | — | new, default `"on"` |
| `tts.engine` | settings key | `"kokoro"` \| `"system"` | **removed**; `normalize` drops it |
| `tts.voice` | settings key | may hold a macOS voice name | validated as a Kokoro id; anything else → `""` (which already means `af_heart`, `tts.rs:171-175`) |
| `tts_save_engine` | tauri command | accepts `system`/`kokoro` | **removed** (`lib.rs:117`) |
| `tts_list_voices` | tauri command | `say -v ?` | **removed** (`lib.rs:114`) |
| `tts_test_voice` | tauri command | `say` | **removed** (`lib.rs:115`); the picker's test uses `tts_synthesize` |
| `tts_save_backend`, `tts_save_flash_attn` | tauri command | — | new, each writes one key and reloads the engine |
| `TtsEngine::on_device(path, voices, Device::Gpu \| Device::Cpu)` | vendored engine fn | `with_paths` → `Auto` | the app names the device |
| `"CoreMLExecutionProvider"` in `compiled_gpu_providers()` | vendored engine | absent (CUDA only) | present on apple targets, `Device::parse("metal")` accepted |
| `ruoxi: tts backend=metal provider=CoreMLExecutionProvider flash=on reason=setting` | stderr line | — | new, one line per engine load, beside the existing `ruoxi: tts engine ready in N ms` (`tts.rs:258-263`) |
| `ruoxi: tts flash attention is not used by this model (0 fused attention nodes)` | stderr line | — | new, once per load, only when the model has no fused op |
| `--backend`, `--flash-attn`, `--runs`, `--wav` | `examples/tts_bench` flags | — | new |
| `provider=`, `flash=`, `tta_ms=`, `rtf_p50=`, `peak_rss_bytes=` | bench stdout | — | new, one block per arm |
| `tts.language = "en"` | settings key | — | new, closed set (`tts_voice::TtsLanguage`), default `"en"` |
| `tts_voice::VOICES` | Rust const, 10 entries | — | new: the only source of a picker entry (§4.6) |
| `tts_voice::catalogue(engine_voices)` | Rust fn | `engine.voices()` straight through (`tts.rs:306-315`) | the intersection, so a lost pack entry cannot become a dead option |
| `tts_voice::default_voice(language)` | Rust fn | `"af_heart"` literal at `tts.rs:171-175` | one function, so the fallback and the catalogue agree |
| `tts_kokoro_voices` return value | tauri command | 54 ids, `Name (region)` labels | 10 ids, grouped `Female English`/`Male English`, each with a description |
| `tts_save_language` | tauri command | — | new, writes `tts.language` and resets the voice to that language's default |
| `ruoxi: tts voice af_sarah -> af_heart (not in the catalogue)` | stderr line | — | new, once per profile load, only when a migration replaced a voice |
| `ruoxi: tts reading CJK text with an English voice (no zh voice is enabled)` | stderr line | — | new, once per answer, while `tts.language = "en"` |

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| **CoreML compiles the graph at session load** and the voice starts seconds later | first-audio regression on every launch, worse on the first after a model change | §4.2 condition 2 (≤ 1.25× 566 ms); `with_model_cache_dir` in app data so the compile is amortised; the row states the device in force |
| **CoreML partitions the graph and silently falls back per op** | `RTF` no better than CPU, or worse, with no error | `error_on_failure()` on registration (already the crate's style, `device.rs:149-157`); `fallback_lines` counted in the bench; §4.2 condition 5 |
| **A fresh profile has no voice at all** — `say` used to cover that | read-aloud does nothing on a machine that never downloaded 354 MB | the Read-aloud toggle is disabled until `kokoroReady` (`ModelRows.tsx:402-408`) with the existing Download CTA; onboarding's Models step already carries the download; the tray/panel says "voice model not installed" once |
| **A migrated profile carries a macOS voice name** (`Tingting`) | `Voice not found: Tingting` on every read-aloud (`kokoro-micro src/lib.rs:522`) | `normalize` rejects any `tts.voice` that is not a Kokoro id; unit test over the exact fixture at `settings.rs:772-775` |
| **`ORT_DISABLE_FLASH_ATTENTION` is process-global, not per session** | two engines with different settings cannot coexist | one engine (`KOKORO` OnceCell, `tts.rs:119`); the policy is set once under the engine's lock before the session is created; the log line reports what was set, not what the settings asked for |
| **Setting an environment variable from a library is global mutable state** | a test that sets it leaks into another test | the set/clear is confined to one function in the vendored engine, documented as pre-session, and the toggle's test asserts the resulting log line rather than reading the variable |
| **CoreML allocates its own buffers on a 16 GB machine** that already peaks at 2.0 GiB | memory pressure with the panel and a meeting recording at once | §4.2 condition 4 (≤ 1.6× resident); `ComputeUnits::CPUAndGPU` rather than `All` if ANE paths add copies |
| **The fused artifact changes the voice** | prosody or duration shift nobody asked for | §4.2 condition 3; the fused entry is opt-in until it passes, and the setting's state line says which graph is loaded |
| **A GPU inference fails mid-sentence** (memory, driver) | one sentence lost | `fallback_to_cpu` already rebuilds and re-speaks the sentence (`kokoro-micro src/lib.rs:362-369`); the log line names the fallback so the next report has a cause |
| **Two documents now describe the same knob family with different words** (`stt.blas` vs `tts.cpu`) | a reader cannot tell whether they are the same thing | §7 question 4 asks the PRD to settle the vocabulary; the difference is recorded here rather than smoothed over |
| **A profile's voice changes under it** — `af_sarah`, `zf_xiaoni` and 42 others stop being reachable | the person notices a different voice after an update, with no idea why | `normalize` logs the replacement (§5's `ruoxi: tts voice …` line), the language row names the set in force, and the catalogue edit that adds an id back is one line; §4.5 stop 5 removes the reset entirely if the trade proves wrong |
| **The voicepack update drops an id the catalogue names** | a picker option that fails with `Voice not found` at synthesis | `catalogue()` intersects with what the engine reports, so the option disappears instead of failing; the test over the shipped 54-entry list (§9 R7) fails first, in CI, naming the missing id |
| **A one-option language picker reads as broken** | a person opens the row, sees `English`, and assumes the control did not load | the help line says more languages arrive with their voices; §7 question 7 asks whether the row belongs in Settings at all until `zh` ships |
| **Chinese answers read aloud in an English voice** | mangled prosody the person hears on the first Chinese answer | recorded consequence of the owner's "English only" decision (§4.6); the log line names it and the fix is the next voice group, not a code change |
| **The descriptions age into marketing copy nobody maintains** | ten lines that no longer match the voices | the copy is in the catalogue table, not in the UI, so one review changes both the row and the docs; §7 question 6 asks who owns the wording |

## 7. Open questions

1. **Does CoreML take a useful share of this graph?** — answered by §4.3; if the
   vocoder's convolutions are the only partitioned part, the win may be inside
   §4.2 condition 1's 10 % and the default flips.
2. **Does ONNX Runtime's built-in `AttentionFusion` already rewrite this graph
   into `com.microsoft.Attention` at `Level3`?** — and if so, does any fused
   attention op other than `MultiHeadAttention` reach `MlasFlashAttention`? Answered
   by R4's op census (session-init graph dump with `--dump-graph`), before the
   optimiser script is written.
3. **Is a second 325 MB download worth it for a graph swap?** — the owner
   decides after §4.3; the RFC's position is that the entry replaces the
   current model rather than joining it.
4. **Should the two settings vocabularies be unified** (`stt.blas`/`tts.cpu`,
   `stt.flash_attn = auto|on|off` / `tts.flash_attn = on|off`)? — the PRD review
   answers it; unifying means renaming a shipped key, which is its own migration.
5. **What does the voice sound like on the GPU?** — a listening check by the
   owner on the four arm WAVs, alongside §4.2 condition 3, before the default is
   confirmed in the PRD.
6. **Who owns the ten descriptions?** — the owner approves the wording once; the
   PRD's gate asserts the catalogue table and the Settings copy come from the
   same constant, so they cannot disagree.
7. **Does the language row ship before there is a second language?** — the
   owner's call. The RFC's position is yes (§4.6): it is where "English only"
   is said out loud, and it is the control the next group is added to.
8. **Which language is second — `zh` or `ja`?** — `zh`, if the app is to read
   its own Chinese answers properly (§4.6's recorded consequence); answered by
   the owner when a second group ships.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `kokoro-micro` | crate, **vendored** | 1.3.0 (`Cargo.toml:24`), patched under `shell/src-tauri/vendor/kokoro-micro` | exposes `Device`/`backend()`/`reload_on_device` already; only the macOS provider list is missing (`device.rs:132-140`) |
| `ort` | crate | 2.0.0-rc.13 (resolved), `coreml` feature added on apple targets | `ort::ep::CoreML` + `ComputeUnits`/`ModelFormat` provider options |
| `ort-sys` | crate | 2.0.0-rc.13, prebuilt `ms@1.28.0` `aarch64-apple-darwin+coreml` | links `libonnxruntime.a` (80,425,592 B) and `CoreML.framework` |
| ONNX Runtime | static library | 1.28.0 | `CoreMLExecutionProvider`, `MlasFlashAttention`, `ORT_DISABLE_FLASH_ATTENTION` |
| `onnxruntime.transformers` (Python) | tooling | run through `uv`, pinned in `scripts/optimize-kokoro.py` | produces the fused artifact; no C-API equivalent exists |
| `rodio` | crate | 0.22.2 (`Cargo.toml:25`) | unchanged playback path |
| `tauri` | crate | 2.3.x | commands, settings, windows |
| [RFC-0005](RFC-0005-voice-output-tts.md) | RFC | — | the voice-output contract this amends |
| [RFC-0012](RFC-0012-gpu-speech-backends.md), [RFC-0013](RFC-0013-stt-flash-attention.md) | RFC | — | the vocabulary, the log-line shape, and the "verdict from a measurement" rule |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §3 In 1, §4.5 | `say` is gone; Kokoro is the only engine | `R1` | `git grep -n 'Command::new("say")' -- 'shell/src-tauri/**'` → no matches · `cd shell/src-tauri && cargo test --lib tts` → passes, and the two `parse_say_voices` tests are absent |
| §3 In 7, §6 | a profile with `engine:"system"`/`voice:"Tingting"` migrates instead of failing | `R2` | `cargo test --lib settings::tests::normalize` → the new assertions pass; `cargo test --lib settings::tests::deserializes_full_profile` → unchanged green |
| §3 In 2, §4.2 | `tts.backend` defaults to `metal` and reports the provider it actually got | `R3` | `cargo run --release --example tts_bench -- --backend metal --runs 1` → `provider=CoreMLExecutionProvider` on this Mac; `--backend cpu` → `provider=CPU` |
| §3 In 4, §4.2 | `tts.flash_attn` defaults to `on` and sets the ORT policy it reports | `R4` | `... --flash-attn off` → `flash=off`, and `flash=on` → `flash=on`; the same run with the shipped model also prints the "not used by this model" line |
| §3 In 5, §4.3 | the fused artifact exists, is measured, and replaces the default only if it wins | `R5` | `uv run python scripts/optimize-kokoro.py --model … --out /tmp/kokoro-fused.onnx` → `fused attention nodes: ≥ 1`; the four-arm table lands in `docs/evidence/2026-12-11/kokoro-one-voice/R5.md`; §4.2 conditions 1–5 read against it |
| §4.5 | every decision has a key that undoes it | `R6` | `grep -n 'tts.backend\|tts.flash_attn' shell/src-tauri/src/settings.rs` → both present; `cargo test --lib settings::tests::normalize_resets_invalid_enums` → new arms pass (an unknown backend/flash value resets to the default) |
| §3 In 8, §4.6 | the picker offers ten English voices, five female and five male, from one constant, behind a closed `tts.language` | `R7` | `cargo test --lib tts_voice` → `catalogue_is_ten_voices_five_female_five_male`, `every_catalogue_voice_exists_in_the_shipped_pack`, `hidden_engine_voice_cannot_reach_the_picker`, `unknown_language_reads_as_english`; `python3 -c "import zipfile;print(len(zipfile.ZipFile('$HOME/Library/Application Support/com.ruoxi.shell/models/voices-v1.0.bin').namelist()))"` → `54` |

## 10. Milestone alignment

Post-M3, alongside the rest of the `docs/prd/` improvements rather than in a
milestone of its own. It should land **after** RFC-0013's STT work, because both
touch `settings.rs`, both add a `*_backend` module, and RFC-0013 sets the
vocabulary this RFC mirrors; landing them together keeps one review of the
settings shape instead of two. It blocks nothing: `meeting-secretary`,
`daily-brief` and the capture features do not read TTS settings, and read-aloud
stays off by default, so a regression here is one toggle away from being
invisible until the owner uses it.

## 11. Changelog

- 2026-12-11 — RFC written, with the baseline measurement
  (`docs/evidence/2026-12-11/kokoro-one-voice/baseline.md`) taken from the
  shipping release build on an M4.
- 2026-12-11 — the owner narrowed the voice picker to ten English voices with
  their own descriptions and asked for a language row (English only for now):
  §1, §2, §3 In 7–8 and the two new `Out` items, §4.2's four catalogue rows,
  §4.5 stop 5, the new §4.6, §5's six surfaces, §6's five rows, §7 questions
  6–8, and `R7` in §9.
