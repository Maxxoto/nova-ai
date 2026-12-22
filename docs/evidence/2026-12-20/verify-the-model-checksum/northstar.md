# Northstar — verify-the-model-checksum

- **Requirement:** measure job — the northstar was due a measurement (4 days
  since 2026-12-16).
- **Metric:** Count of the feature's five shipped guarantees that hold: every
  downloadable row publishes its digest at a pinned revision, a mismatched
  download is discarded without leaving a model or part file, a matching
  download still becomes the model, a corrupted speech model is refused before
  the engine opens with expected beside actual in the log, and a corrupted
  Kokoro model or voicepack is refused the same way.
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/verify-the-model-checksum.sh
```

## Output

Re-run on 2026-12-20 on this tree:

```text
5
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target, so the feature's user-visible path was
audited as a user would. Two pieces of friction on the Models surface were found
and closed test-first.

### 1. Cancelling a download was reported as a failure

The shell ends a cancelled download thread with `model:error` carrying
`cancelled` (`models.rs:518`), and the Models surface rendered every
`model:error` as `Download failed — <message>`. Pressing **Cancel** on the
download progress row therefore replaced the row with a red
`Download failed — cancelled` alert for an action the person had just chosen.
`ModelRows.tsx` now clears a download error whose message is `cancelled`
without turning it into an alert, while every other message stays reported.
Pinned by `shell/ui/tests/model-download-error.spec.ts: "cancelling a download is
not reported as a failure"`:

```bash
$ cd shell/ui && pnpm exec playwright test tests/model-download-error.spec.ts --reporter=list
Running 3 tests using 3 workers

  ✓  2 [chromium] › tests/model-download-error.spec.ts:191:1 › a measured RAM cost does not imply a slow CPU claim (362ms)
  ✓  3 [chromium] › tests/model-download-error.spec.ts:113:1 › a failed speech model download says why instead of vanishing (430ms)
  ✓  1 [chromium] › tests/model-download-error.spec.ts:140:1 › cancelling a download is not reported as a failure (457ms)

  3 passed (4.4s)
```

### 2. Every resolve re-hashed the whole model

The checksum re-read the whole model on every resolve, on the hot paths a
person waits on: `transcribe_utterance` (`voice.rs:223`) hashes the model on
every recording and `voice_ask_start` (`ask.rs:675`) hashes it once more before
the recording starts, so a panel recording with the 574 MB
`whisper-large-v3-turbo-q5` model reads and hashes 1.1 GB; read-aloud calls
`kokoro_engine` (`tts.rs:346`) which calls `kokoro_paths`, re-hashing the 325 MB
Kokoro model and 28 MB voicepack on every call; and the Settings census
(`tts_flash`, `tts.rs:483`) resolves the pair again. Measured on this Mac with
the files in `~/Library/Application Support/com.ruoxi.shell/models`:

```bash
$ time shasum -a 256 ".../ggml-large-v3-turbo-q5_0.bin" | cut -c1-16
394221709cd5ad1f

real	0m1.650s
user	0m1.056s
sys	0m0.228s

$ time shasum -a 256 ".../kokoro-tiny.onnx" ".../voices-v1.0.bin" | cut -c1-16
7d5df8ecf7d4b187
bca610b8308e8d99

real	0m0.784s
user	0m0.645s
sys	0m0.099s
```

`models::verified_file_sha256` now remembers a file's verified digest for the
process against the file's path, byte length and modification time. The first
resolve of a file still hashes it, a file that was truncated, replaced or
touched is hashed again before an engine opens it, and the same bytes are not
re-read on every resolve. `voice::resolve_model_path_in` and `tts::kokoro_paths`
call the remembered digest instead of the raw `file_sha256`. The new Rust test
`models::tests::an_unchanged_model_digest_is_remembered_until_the_file_changes`
was red before the change:

```text
error[E0425]: cannot find function `verified_file_sha256_with` in this scope
   --> src/models.rs:826:21
    |
826 |         let first = verified_file_sha256_with(&path, &counting).expect("hash the first bytes");
    |                     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ not found in this scope
```

and passes after it:

```bash
cd shell/src-tauri && cargo test --lib models::tests::an_unchanged_model_digest_is_remembered_until_the_file_changes -- --exact
```

```text
running 1 test
test models::tests::an_unchanged_model_digest_is_remembered_until_the_file_changes ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 360 filtered out; finished in 0.00s
```

The northstar command re-run after the change still prints `5`, exit `0`, and
all five named legs pass.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
134 passed, 10 warnings in 22.55s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 359 passed
GATE: PASS
```

## Verdict

PASS — measured `5` against target `5` on 2026-12-20.
