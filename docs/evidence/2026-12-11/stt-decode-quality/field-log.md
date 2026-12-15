# The decode nobody scored: a field log, and the gate it now passes through

**Defect.** `voice::transcribe` returned the text of a decode whisper.cpp had
already judged as failed, so a guess became a question: a search query, a paid
completion and something read aloud in the wrong language.

**Found in.** A real ask on this Mac (`/tmp/ruoxi-metal.log`, 2026-12-11), with
Metal and flash attention on:

```
ruoxi: ask captured 27306 samples (1.7s)
ruoxi: stt backend=metal flash=on reason=requested metal
whisper_full_with_state: auto-detected language: nn (p = 0.380571)
whisper_full_with_state: failed due to avg_logprobs -1.10661 < -1.00000 and no_speech_prob 0.00000 < 0.60000
whisper_full_with_state: failed due to avg_logprobs     -inf < -1.00000 and no_speech_prob  0.00000 <  0.60000
whisper_full_with_state: decoder  0: score = -5.05678, result_len =   6, avg_logprobs = -5.05678, entropy =  1.79176
single timestamp ending - skip entire chunk
ruoxi: ask transcript: 없는 뿜
py   | ask ans_7ee814f5860b | transcript='없는 뿜' captures=1
py   | llm | model=deepseek-flash vision=deepseek-flash base=https://api.deepseek.com
py   | latency | ask=ans_7ee814f5860b retrieval=161ms tools=0ms llm=4753ms steps=0 total=5641ms
ruoxi: tts synth: 98 chars in 4598 ms (7.5s audio)
```

Six temperature attempts (`0.00 → 1.00`), every one `failed due to
avg_logprobs … < -1.00000`, the last kept anyway at `-5.05678`. That verdict
existed in exactly two places: whisper's C log, which nothing in the app reads,
and the token log-probabilities it scored, which nothing in the app read
either.

## The rule being mirrored

`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp`:

| Line | What it says |
| --- | --- |
| `6083-6084` | `logprob_thold = -1.0f`, `no_speech_thold = 0.6f` |
| `6711-6722` | `whisper_sequence_score`: `sum_logprobs` over `tokens[0..result_len]`, `avg_logprobs = sum/result_len` |
| `7664-7665` | `decoder %2d: score = %8.5f, result_len = %3d, avg_logprobs = %8.5f` |

A decode has failed when its mean log-probability is **under** `logprob_thold`
**and** the segment is not silence — the conjunction matters, because a quiet
take and a bad decode need different words in front of a person.

## What changed

- `src/voice.rs`: `transcribe`/`transcribe_with_*` return an `Utterance` — text,
  detected language, `avg_logprob` (worst segment, mirroring
  `whisper_sequence_score`), `no_speech`, `gave_up`, `wall_ms` — and log one
  line per transcription. `transcribe` keeps its `String` signature for the
  meeting path; `transcribe_utterance` is the seam the ask path uses.
- `src/ask.rs`: refuses a take the engine gave up on instead of sending it,
  says so in a sentence, and logs `rms=` with the take. `RUOXI_STT_CORPUS_DIR`
  dumps the take as a WAV so the next occurrence is reproducible — this one
  could not be re-run with another model or without flash attention, because
  the audio was never written.
- `src/lib.rs`: the global PTT route applies the same gate. The hotkey is not a
  lower bar than the ask.

## Gate

```bash
cd shell/src-tauri && cargo test --lib
```

```
test voice::tests::mean_logprob_mirrors_whisper_sequence_score ... ok
test voice::tests::gave_up_applies_whispers_own_rule ... ok
test voice::tests::the_utterance_line_names_the_verdict ... ok
test voice::tests::usable_refuses_a_decode_the_engine_gave_up_on ... ok
test voice::tests::the_detected_language_is_named_by_whisper ... ok
test voice::tests::rms_separates_a_quiet_take_from_speech ... ok
test ask::tests::the_gave_up_message_is_for_a_person_not_a_log ... ok

test result: ok. 248 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.35s
```

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```
96 passed, 10 warnings in 19.74s

ALL CHECKS PASSED
rust: 248 passed
GATE: PASS
```

`rust: 241 -> 248`: seven library tests.

## The same line, from the real engine and the shipping model

```bash
cd shell/src-tauri
CARGO_TARGET_DIR=/tmp/metal-verify cargo build --release --features metal --example stt_bench
/tmp/metal-verify/release/examples/stt_bench --audio <clip> \
  --model "$HOME/Library/Application Support/com.ruoxi.shell/models/ggml-small-q5_1.bin" \
  --backend metal --flash-attn on --runs 5
```

Speech (`meeting_chunk_01.wav`, 30 s):

```
ruoxi: stt lang=en avg_logprob=-0.65 no_speech=0.04 chars=536 gave_up=false wall=1303ms
```

Room tone (1.7 s of 16-bit noise at rms 0.0027):

```
ruoxi: stt lang=en avg_logprob=? no_speech=0.00 chars=0 gave_up=false wall=620ms
```

A quiet 1.7 s slice of real speech (`×0.02`, rms ≈ 0.004) — quiet is not the
same as unreadable, and at `no_speech 0.67` the rule correctly does not call it
a failed decode:

```
ruoxi: stt lang=en avg_logprob=-0.07 no_speech=0.67 chars=32 gave_up=false wall=654ms
transcript="speech pipeline that runs inside"
```

The three cases land in three places on purpose: a scored decode, nothing
decoded at all (`chars=0` → "no speech detected"), and a decode that is
`no_speech ≥ 0.6` — silence, not a failure. The fourth case, `gave_up=true`, is
the field log above; its audio was never saved, which is why the corpus dump is
part of this change.

## Red

Three mutations, each failing only the tests that claim the behaviour:

```
$ # gave_up() forced to false, usable() ignoring the verdict
test voice::tests::gave_up_applies_whispers_own_rule ... FAILED
test voice::tests::usable_refuses_a_decode_the_engine_gave_up_on ... FAILED

$ # GAVE_UP replaced with "stt failed: avg_logprob under threshold."
test ask::tests::the_gave_up_message_is_for_a_person_not_a_log ... FAILED
```

Restored: `248 passed`.

## What this does not do

- **It does not tune the model.** No temperature, no `logprob_thold`, no
  language pin: the decode is whisper's, the verdict is read back, and the
  question is refused. A better decode is a separate experiment.
- **No language-probability threshold.** whisper-rs exposes the language *id*
  (`full_lang_id_from_state`) but not the p that whisper prints; `nn` at 38 %
  is logged now, and gating on it would need a number the crate does not hand
  over.
- **Parakeet reports nothing.** Its library returns text with no
  log-probability and no detected language, so its `Utterance` says `?` and the
  gate cannot fire. It is not silently called good, and it is not silently
  refused.
- **The region still does not reach the model's accounting.** `region 524x216`
  was marked and `capture image (3024, 1964)` was sent; the two are not joined
  in either log. Separate change.
- **The app still keeps no take by default.** Opt-in via
  `RUOXI_STT_CORPUS_DIR`; writing a WAV of every question by default is a
  privacy decision, not a bug fix.
