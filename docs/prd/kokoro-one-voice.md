---
feature: kokoro-one-voice
branch: feat/kokoro-one-voice
base: stage
rfc: docs/rfc/RFC-0014-one-voice-on-a-chosen-device.md
surface: shell
visual: true
order: 115
depends: [gpu-speech-backend]
---

# One voice on a chosen device

- **Owner:** Maxxoto
- **Status:** Ready — 7 requirements, none started; evidence in
  [`docs/evidence/2026-12-11/kokoro-one-voice/`](../evidence/2026-12-11/kokoro-one-voice/)
- **Refs:** [RFC-0014](../rfc/RFC-0014-one-voice-on-a-chosen-device.md) (the design
  this PRD implements) · `shell/src-tauri/src/tts.rs:1-2` (the module's own first
  line: *system voices as the always-available fallback engine*) · `:166`, `:186-193`
  (the engine match and its `say` wildcard arm) · `:110-118` (`tts_save_engine`
  accepts `system`/`kokoro`) · `:305-315` (`tts_kokoro_voices` returns every
  engine voice) · `:274-303` (`voice_label`, `Name (region)` only) ·
  `shell/src-tauri/src/settings.rs:183-197` (`TtsSettings`), `:303-305`
  (`normalize` validates only `rate`) · `shell/ui/src/components/models/ModelRows.tsx:457`,
  `:563-577` (the engine/voice picker), `:811-818` (the grouped picker already
  supports headings) · `shell/src-tauri/examples/tts_bench.rs` (the CPU baseline)

## 1. Problem

Three things are wrong with the voice, and each one is provable from the tree.

**There are two engines, and neither was chosen.** `speak_text` matches a settings
string and the fallback arm shells out to macOS `say`:

```
$ grep -n 'Command::new("say")' shell/src-tauri/src/tts.rs
75:        std::process::Command::new("say")
190:                    if let Ok(child) = std::process::Command::new("say")
$ sed -n '1,2p' shell/src-tauri/src/tts.rs
//! TTS setup (RFC-0005): system voices as the always-available fallback
//! engine (macOS `say`); the Piper-class primary engine arrives with M3.
```

The cost is per bug report: rate means 175 wpm × a multiplier clamped to 80–500 on
one path (`tts.rs:62-63`, `:74`) and a `speed` float on the other (`:405`), the
voice is a `say -v ?` line on one path and a Kokoro id on the other, and
`normalize` validates neither (`settings.rs:303-305`), so a profile can hold
`engine: "system"` and a macOS voice name — the settings test fixture does
(`settings.rs:772-775`, `voice: "Tingting"`) — and hand `Tingting` to Kokoro,
which answers `Voice not found: Tingting` (`kokoro-micro src/lib.rs:522`) on
every read-aloud.

**The picker offers every voice and describes none.** The pack holds 54 entries
(`docs/evidence/2026-12-11/kokoro-one-voice/voices.md`), 28 of them English, and
the picker shows all 54 in engine order labelled `Name (US|UK|ZH|JA|ES|FR|IT|PT|HI)`.
There is no `tts.language` key, so the voice *is* the language, silently. A person
who wants "a calm narration voice" is guessing among 54 names, and the default —
`af_heart`, only because an empty setting falls through to that literal at
`tts.rs:171-175` — is invisible.

**The accelerator ships unused.** The release build links CoreML and carries ONNX
Runtime's CoreML execution provider and its MLAS flash-attention kernels, and
nothing asks for either:

```
$ otool -L shell/src-tauri/target/release/examples/tts_bench | grep -i coreml
	/System/Library/Frameworks/CoreML.framework/Versions/A/CoreML (compatibility version 1.0.0, current version 1.0.0)
$ nm shell/src-tauri/target/release/examples/tts_bench | grep -cE "CoreMLExecutionProvider|MlasFlashAttention"
73
```

`kokoro_engine` calls `with_paths` (`tts.rs:251`), which is `Device::Auto`, and
`compiled_gpu_providers()` lists only CUDA (`kokoro-micro device.rs:132-140`), so
`auto` resolves to the CPU. Synthesis runs at `RTF 0.17–0.23` with first audio at
566 ms and a 1.4 GiB resident peak (`baseline.md`); nobody has ever asked whether
the GPU is better for an 82 M-parameter voice.

## 2. Solution

Delete the second engine, make the device and the graph explicit settings, and
replace the 54-name menu with ten described English voices behind a language row:
`tts.backend` (`metal` | `cpu`, default `metal`), `tts.flash_attn` (`on` | `off`,
default `on`), `tts.language` (`en`, closed set), and `tts.voice` validated
against one catalogue constant. The mechanism, the five-condition measurement
rule and the rollback for each decision are RFC-0014 §4.2–§4.6; this PRD only
carries requirements with gates.

| Rejected | Reason |
| --- | --- |
| Keep `say` as the fallback for a missing model | Two rate semantics, two interruption paths, two voice vocabularies, forever. RFC-0014 §4.2. |
| Keep the engine picker, default it to Kokoro | The other option is the thing R1 deletes; a control whose second value should never be chosen generates bug reports. |
| Keep all 54 voices labelled, add search | Search over names with no descriptions is still a naming lottery, and 26 of the 54 are for languages the app cannot answer in. RFC-0014 §4.2. |
| Add `tts.backend = "auto"` | There is one GPU provider on this platform and the engine already demotes itself on a GPU inference failure (`fallback_to_cpu`, `kokoro-micro src/lib.rs:308-313`); `auto` would name a state the engine reaches anyway. |
| Ship a flash-attention switch without a fused graph | It would be a placebo: the MLAS flash kernel is reachable only from `com.microsoft.MultiHeadAttention`, and the shipped model has 0 such nodes. R5 exists for this. |

## Northstar

- **Metric:** Count of the feature's seven shipped guarantees that hold: one engine with no `say` path or legacy voice commands, a legacy `engine`/macOS-voice profile migrates, the chosen device resolves and names the provider it got, flash-attention policy resolves before a session, invalid enums reset on load, ten described English voices sit behind the language/device/flash rows, and the shipped voice-row screenshot exists
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'kokoro-one-voice northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if ! grep -rq 'Command::new("say")' shell/src-tauri/src shell/src-tauri/examples && ! grep -rqE 'tts_list_voices|tts_test_voice' shell/src-tauri/src shell/src-tauri/examples && t settings::tests::a_legacy_tts_engine_key_is_dropped_on_load; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: one engine\n' >&2; fi; if t settings::tests::normalize::a_system_engine_and_a_macos_voice_are_migrated; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: legacy migration\n' >&2; fi; if t tts_backend::tests::the_setting_resolves_to_the_device_it_names && t tts_backend::tests::the_load_line_names_the_backend_and_the_provider_it_got && t tts_backend::tests::the_vendored_engine_names_coreml_and_accepts_metal; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: chosen device\n' >&2; fi; if t tts_backend::tests::the_flash_setting_resolves_to_the_policy_it_names && t tts_backend::tests::the_policy_is_the_variable_onnxruntime_reads_before_a_session; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: flash attention policy\n' >&2; fi; if t settings::tests::normalize_resets_invalid_enums_and_keeps_valid; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: invalid enum reset\n' >&2; fi; if t tts_voice::tests::catalogue_is_ten_voices_five_female_five_male && t tts_voice::tests::every_catalogue_voice_exists_in_the_shipped_pack && t tts_voice::tests::hidden_engine_voice_cannot_reach_the_picker && t tts_voice::tests::unknown_language_reads_as_english && grep -qF 'Voice language' shell/ui/src/components/models/ModelRows.tsx && grep -qF 'Voice device' shell/ui/src/components/models/ModelRows.tsx && grep -qF 'Flash attention' shell/ui/src/components/models/ModelRows.tsx; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: ten described voices\n' >&2; fi; if test -s docs/evidence/2026-12-11/kokoro-one-voice/ui-voice-row.png; then n=$((n+1)); else printf 'kokoro-one-voice northstar leg failed: ui-voice-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 7` → one number on stdout, exit 0 only at the target (anchors itself to the repo root; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; a leg that fails is named on stderr, and a `--list` step that fails is named once)
- **Target:** 7
- **Last measured:** 7 — 2026-12-23

## 3. Requirements

- [x] R1 — The app shall have one voice engine. `say` shall not be reachable from
  any code path, the `tts.engine` key shall not be read, `tts_list_voices` and
  `tts_test_voice` shall not be registered, and the Settings picker shall offer no
  system-voice option.
  - Serves: "There are two engines, and neither was chosen."
  - Gate: `! grep -rn 'Command::new("say")' shell/src-tauri/src shell/src-tauri/examples` → no output, exit 0; `cd shell/src-tauri && cargo test --lib tts` → all pass
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R1.md
- [x] R2 — When a profile carries `tts.engine = "system"`, or a `tts.voice` that is
  not a Kokoro id (a macOS voice name such as `Tingting`), loading it shall migrate
  the value instead of failing: the engine key is dropped, the voice becomes the
  language default, and one log line names what was replaced.
  - Serves: `Voice not found: Tingting` on every read-aloud.
  - Gate: `cd shell/src-tauri && cargo test --lib settings::tests::normalize` → passes, including `a_system_engine_and_a_macos_voice_are_migrated`
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R2.md
- [x] R3 — `tts.backend` (`metal` | `cpu`, default `metal`) shall resolve once at
  engine load, `metal` shall run ONNX Runtime's CoreML execution provider through a
  vendored `kokoro-micro`, and the engine shall log one line naming the backend and
  the provider it actually got. A GPU that fails mid-inference shall fall back to
  the CPU and say so, not lose the sentence.
  - Serves: "The accelerator ships unused."
  - Gate: `cd shell/src-tauri && cargo run --release --example tts_bench -- --backend metal --runs 1` → `provider=CoreMLExecutionProvider`; `--backend cpu` → `provider=CPU`
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R3.md
- [x] R4 — `tts.flash_attn` (`on` | `off`, default `on`) shall resolve to ONNX
  Runtime's fused-attention policy before a session is created and be reported in
  the same log line; while the loaded model has no fused attention node, the
  Settings row shall say the switch is not used by the current model instead of
  implying a speedup.
  - Serves: a switch that would otherwise sell a speedup it cannot deliver.
  - Gate: `cd shell/src-tauri && cargo run --release --example tts_bench -- --flash-attn off --runs 1` → `flash=off`; `--flash-attn on` → `flash=on`, and the shipped model also prints the "not used by this model" line
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R4.md
- [ ] R5 — A fused-attention Kokoro artifact shall be produced by a script in the
  repository, shall report a non-zero count of fused attention nodes, and shall be
  measured against the current model on both devices before it can become the
  downloaded default. If it fails any of RFC-0014 §4.2's five conditions, it shall
  not be published. (blocked: ONNX Runtime's transformer optimiser crashes on the
  shipped graph and fuses nothing on it, and the Python ONNX/torch toolchain is an
  owner dependency decision — see `NEEDS-INPUT.md`, 2026-12-11)
  - Serves: a decision nobody can re-check.
  - Gate: `uv run python scripts/optimize-kokoro.py --model "$HOME/Library/Application Support/com.ruoxi.shell/models/kokoro-tiny.onnx" --out /tmp/kokoro-fused.onnx` → `fused attention nodes: <n>` with `n >= 1`; `test -s docs/evidence/2026-12-11/kokoro-one-voice/R5.md` → exit 0
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R5.md
- [x] R6 — Every decision in this PRD shall be reversible with a settings key and
  no rebuild: `tts.backend = "cpu"`, `tts.flash_attn = "off"`, and an unknown value
  in either key shall reset to its default on load rather than reach the engine.
  - Serves: a GPU default that cannot be backed out of on a machine where it misbehaves.
  - Gate: `cd shell/src-tauri && cargo test --lib settings::tests::normalize_resets_invalid_enums` → passes with the new backend/flash arms; `grep -n 'tts.backend\|tts.flash_attn' shell/src-tauri/src/settings.rs` → both keys present
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R6.md
- [x] R7 — The voice picker shall offer exactly ten English voices — five female
  (`af_heart`, `af_bella`, `af_nova`, `af_sky`, `bf_emma`) and five male (`am_adam`,
  `am_michael`, `am_onyx`, `am_puck`, `bm_fable`) — from one constant in the shell,
  each with its own one-line description, grouped by gender; `tts.language` shall be
  a closed set whose only enabled value is `en`; a voice id the catalogue does not
  name shall never reach the picker; and the voice row shall be shown in Settings
  as described in RFC-0014 §4.6.
  - Serves: "The picker offers every voice and describes none."
  - Gate: `cd shell/src-tauri && cargo test --lib tts_voice` → `catalogue_is_ten_voices_five_female_five_male`, `every_catalogue_voice_exists_in_the_shipped_pack`, `hidden_engine_voice_cannot_reach_the_picker`, `unknown_language_reads_as_english` all pass; `test -s docs/evidence/2026-12-11/kokoro-one-voice/ui-voice-row.png` → exit 0
  - evidence: docs/evidence/2026-12-11/kokoro-one-voice/R7.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R7 touch
the Rust shell, so each also names its own `cargo test --lib` or `cargo run
--example` command above; R7 touches the UI, so its evidence image is captured
with `node shell/ui/scripts/capture-design-screens.mjs`.

## 4. Visual

![The voice row, the language row and the release notes](docs/evidence/2026-12-11/kokoro-one-voice/ui-voice-row.png)

Settings → Models after this PRD: the voice row headed *Female English · 5* /
*Male English · 5* with one description per voice, the *Voice language* row showing
`English` with its "more languages arrive with their voices" help, and the flash
attention row showing its own state for the loaded model. Captured from the
shipping app once R7 lands.

## 5. Out of scope

- A second language's voices. The pack already holds 8 Mandarin, 5 Japanese, 3
  Spanish, 3 Portuguese, 4 Hindi, 2 Italian and 1 French voice; a group ships with
  its own copy and its own gate.
- Per-sentence script switching. RFC-0005 §4.6 promised it and the code never
  implemented it; with one language enabled there is nothing to switch between.
- Removing the 44 hidden voices from the download. They stay in the 28.2 MB
  voicepack; the catalogue hides them and a later group re-uses them without a
  re-download.
- Re-star or re-tune the voice itself (prosody, cloning, speed beyond the existing
  `tts.rate` slider).
- The STT side of the same two questions. `stt.backend` and `stt.flash_attn` are
  RFC-0012/RFC-0013's; this PRD reads them, never changes them.
- WebGPU as the macOS accelerator. Rejected in RFC-0014 §4.2 until a measurement
  says CoreML partitions this graph badly.

## 6. History

- 2026-12-11 — PRD written from RFC-0014 §9, after the owner asked for one voice,
  a device picker defaulting to Metal, a flash-attention switch defaulting to on,
  and a voice picker narrowed to ten described English voices with a language row.
- 2026-12-11 — R1 landed: `say`, the system-voice list, `tts_list_voices`,
  `tts_test_voice` and `tts_save_engine` are deleted, `TtsSettings::engine` is
  gone so a stored engine key is dropped on load, and the Settings picker holds
  Kokoro voice ids only. Evidence in R1.md; the migration of an existing
  `engine`/macOS-voice profile is R2's.
- 2026-12-11 — R2 landed: `settings::normalize` rejects a `tts.voice` that is not a
  Kokoro id (a macOS name such as `Tingting`) and replaces it with the default
  English voice, with one log line naming the replacement; `tts_voice::is_kokoro_id`
  is the one place that decides the shape, and a real-but-not-yet-offered id
  (`zf_xiaoni`) survives for R7's catalogue to narrow. Evidence in R2.md.
- 2026-12-11 — R3 landed: `kokoro-micro` is vendored so its `metal` feature can
  register ONNX Runtime's CoreML provider, `tts.backend` resolves once at engine
  load into `Device::Gpu`/`Device::Cpu`, the engine logs
  `backend= provider= reason=`, a failed `metal` load falls back to the CPU and
  says why, and the benchmark names the arm it measured. Evidence in R3.md.
- 2026-12-11 — R4 landed: `tts.flash_attn` resolves with `tts.backend` into one
  `Decision`, `apply_flash_policy` sets `ORT_DISABLE_FLASH_ATTENTION` before the
  session is built, the load line carries `flash=`, and the graph is counted on
  load so a model with no fused attention node is described as one instead of
  implying a speedup (`tts_flash`, `--flash-attn` on the benchmark). Evidence in
  R4.md; the Settings row it feeds is R7's.
- 2026-12-11 — R4's commit was never pushed after the R1–R3 slice merged into
  `stage` as #108, so it was re-applied on a branch re-cut from `stage`
  (`591e5e9`) with the gate and both benchmark arms re-run. The branch now
  carries R4 alone; R5, R6 and R7 remain.
- 2026-12-11 — R6 landed: `settings::normalize` repairs `tts.flash_attn` the way it
  already repaired `tts.backend`, so an unreadable policy becomes the default on load
  and `off` survives as a choice; the enum test now asserts the pair the engine resolves
  (`metal`+`on` for garbage, `cpu`+`off` for a choice), not only the stored strings.
  Evidence in R6.md. R5 is marked `(blocked: …)`: ONNX Runtime's transformer optimiser
  raises `TypeError` in `fuse_simplified_layer_norm` on the shipped graph and fuses no
  attention node on it, and the Python ONNX/torch toolchain it needs is an owner
  dependency decision — the question is in `NEEDS-INPUT.md`, 2026-12-11.
- 2026-12-11 — R7 landed: `tts_voice::VOICES` is the only source of a picker entry — ten
  English voices in two groups (`Female English · 5`, `Male English · 5`), each with one
  line the app owns — `tts_kokoro_voices` returns the catalogue intersected with the
  pack, `tts.language` is a closed set (`en` only) that resets the voice to its language
  default, and Settings shows the voice row beside the *Voice language*, *Voice device*
  and *Flash attention* rows, the last one reporting the loaded graph's own fused-node
  count. Evidence in R7.md, with the dawn and night capture
  `ui-voice-row.png` the `## Visual` section names. R5 stays `(blocked: …)`.
- 2026-12-15 — Northstar written: counts the seven shipped guarantees (one engine, legacy
  profile migration, chosen device and provider, flash-attention policy, invalid-enum reset,
  ten described English voices behind the language/device/flash rows, and the voice-row
  screenshot). Measured 7 against target 7; evidence in
  `docs/evidence/2026-12-15/kokoro-one-voice/northstar.md`. R5 stays `(blocked: …)`.
- 2026-12-20 — measure job: re-ran the northstar command on this Mac and measured `7` against the target `7` (PASS); the at-target audit found a fresh profile (`tts.voice = ""`) showed a disabled "Choose a voice" placeholder and hid the Test button even though the engine speaks the default `af_heart`, so Settings now shows and tests that effective voice (`a fresh voice profile shows the default voice and can be tested`).
- 2026-12-23 — measure job: re-ran the northstar command on this Mac and measured `7` against the target `7` (PASS); the at-target audit found a refused `tts_save_voice` left the voice picker showing a voice the shell never stored and reported nothing, so Settings now rolls the picker back and shows the shell's reason (`a rejected voice write puts the picker back and shows the reason`). Evidence in `docs/evidence/2026-12-23/kokoro-one-voice/northstar.md`.
