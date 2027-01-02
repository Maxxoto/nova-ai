---
feature: offer-whisper-large-v3-turbo
branch: feat/offer-whisper-large-v3-turbo
base: stage
rfc: docs/rfc/RFC-0004-voice-input-stt.md
surface: shell
visual: true
order: 100
depends: []
---

# Offer Whisper large-v3-turbo

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/models.rs:91` (`CATALOG`, the three rows this adds
  a fourth to) · `:93`, `:104`, `:115` (`whisper-base-q5`, `whisper-small-q5`,
  `parakeet-tdt-0.6b`) · `shell/src-tauri/src/voice.rs:382` (`resolve_model_path`)
  and `:385` (the `whisper-base-q5` fallback) · `vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:399`
  (`g_aheads_large_v3_turbo`) and `:413` (`WHISPER_AHEADS_LARGE_V3_TURBO`, so the
  vendored engine already knows this architecture) · RFC-0004 §4.6 (≤ 800 ms p50,
  ≤ 2 s p95 for ≤ 10 s) and §4.7 (< 150 MB with the model resident) ·
  `shell/src-tauri/examples/stt_bench.rs` (the measurement this PRD reuses) ·
  `shell/ui/scripts/capture-design-screens.mjs:258` (the `LANGUAGE_MODELS` fixture
  the Settings screenshot is taken from)

## 1. Problem

The catalogue offers two multilingual models and neither is a large one. The best
Whisper row in the app is Small:

```
$ sed -n '91,130p' shell/src-tauri/src/models.rs | grep -E 'id:|size_bytes:'
id: "whisper-base-q5"      size_bytes: 59_707_625
id: "whisper-small-q5"     size_bytes: 190_085_487
id: "parakeet-tdt-0.6b"    size_bytes: 427_494_308
```

Parakeet is English only, so a meeting in Indonesian or a mixed English-Indonesian
call is transcribed by Small, always. The accuracy ceiling is not set by the
hardware or by the user's patience — it is set by which rows exist in a Rust
array. A person who wants a better transcript has nothing to click, and no way to
say why.

The engine in this tree can already run the model that would raise that ceiling.
The vendored whisper.cpp is 1.9.4 and carries the large-v3-turbo heads:

```
$ grep -n 'large_v3_turbo' shell/src-tauri/vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp
399:static const whisper_ahead g_aheads_large_v3_turbo[]  = { {2, 4}, {2, 11}, {3, 3}, {3, 6}, {3, 11}, {3, 14} };
413:    { WHISPER_AHEADS_LARGE_V3_TURBO, { 6, g_aheads_large_v3_turbo } },
```

The weights are published for this exact ggml format: `ggml-large-v3-turbo-q5_0.bin`
is 574,041,195 bytes, sha256
`394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2`, in
[ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp). Nothing in
this repository names it.

The reason it is not a one-line addition is the second half of the problem.
RFC-0004 §4.7 holds the app to a **< 150 MB envelope with the model resident**,
and it reaches that number with `base` loaded. This model's file alone is 3.8×
the envelope before a single compute buffer is allocated. Adding a row without
measuring it would quietly retire a written limit and call it a feature.

## 2. Solution

Add the row, keep the default, and record the number. `whisper-large-v3-turbo-q5`
becomes a fourth catalogue entry that a person can choose, downloads on demand
like the other three, and never becomes the default on its own. The PRD ships
with a measurement of resident bytes and real-time factor for `base`, `small` and
this row on the reference Mac, so the envelope question is answered with a figure
instead of a shrug, and the row states its cost before the download starts.

| Rejected | Reason |
| --- | --- |
| Make it the default because it is the best model | 574 MB resident on every Mac that installs the app, to replace a 60 MB default that answers most questions. RFC-0004 §4.7 says the envelope is measured with the model loaded; a default is the one row a person cannot avoid. |
| Ship `q8_0` (874.2 MB) or `f16` (1624.6 MB) instead of `q5_0` | Both are also published, and both make the envelope problem worse for a change nobody measured. `q5_0` is the smallest published large-v3-turbo quantization and therefore the cheapest way to answer "is a large model worth it here". |
| Bundle the weights in the app | The installer goes from tens of megabytes to over half a gigabyte for a model most users will not select. RFC-0004 §4.3 already decided first-run download with consent; this row follows it. |
| Use `ggml-large-v3-turbo-encoder.mlmodelc.zip` (1173.4 MB from the same repo) | That is Apple's CoreML encoder for whisper.cpp's CoreML path, not a ggml model. It needs a different runtime and a different build flag, and it does not make the catalogue row smaller. |
| Raise the envelope in this PRD | A limit is raised by whoever changed the number, with the measurement in hand. Doing it here would hide the finding inside a feature. |
| Only document the model in the README | A README line is not a selection, a download, a verification or a transcript. |

### Measured cost on the reference Mac (R5)

`examples/stt_bench.rs`, `--runs 5`, on `fixtures/stt/ptt.wav` (3.219 s),
release build, CPU/BLAS — the engine this tree ships (`metal` is off by
`Cargo.toml`). Full report and the contended first attempt:
`docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md`.

| Row | File | RSS after load | RSS at end | wall p50 | RTF p50 |
| --- | --- | --- | --- | --- | --- |
| `whisper-base-q5` | 56.9 MB | 41.9 MB | 54.2 MB | 536 ms | 0.166 |
| `whisper-small-q5` | 181.3 MB | 57.7 MB | 62.5 MB | 1435 ms | 0.446 |
| `whisper-large-v3-turbo-q5` | 547.4 MB | 76.8 MB | 101.5 MB | 7031 ms | 2.184 |

Read against the RFCs the problem names: §4.7's 150 MB envelope holds (101.5 MB
at end, because whisper.cpp maps the weights), but §4.6's ≤ 800 ms p50 does not
— the new row takes ~7.0 s for a 3.2 s clip on the shipping CPU build, and
`small` already misses that p50 at 1435 ms. The row buys accuracy with latency
on today's engine; the Metal path is `gpu-speech-backend`'s decision, not this
PRD's, and this PRD does not change the engine.

## Northstar

- **Metric:** Count of the feature's six guarantees that hold: the catalogue carries `whisper-large-v3-turbo-q5` with its file, size and languages, the Models screen states its download and resident cost without marking it selected by default, an empty `stt.model` still resolves `whisper-base-q5`, a selected row resolves `ggml-large-v3-turbo-q5_0.bin` or refuses when absent, the reference-Mac cost measurement exists, and the Settings → Models screenshot shows all four rows
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'offer-whisper-large-v3-turbo northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::catalog_carries_the_large_turbo_row models::tests::large_turbo_row_states_its_cost voice::model_tests::empty_selection_still_resolves_the_base_model voice::model_tests::resolve_model_path_finds_the_large_turbo_file; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md\n' >&2; fi; if test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png; then n=$((n+1)); else printf 'offer-whisper-large-v3-turbo northstar leg failed: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; the last two legs require the R5 evidence and the R6 screenshot to be non-empty; a leg that fails is named on stderr, and a `--list` step that fails is named once, so a short count says which guarantee broke or that no rust leg could run at all)
- **Target:** 6
- **Last measured:** 6 — 2026-12-30

## 3. Requirements

- [x] R1 — The catalogue shall carry a fourth speech-to-text row whose id is
  `whisper-large-v3-turbo-q5`, whose file is `ggml-large-v3-turbo-q5_0.bin`, whose
  size is `574_041_195`, and which reports the languages `auto`, `en` and `id`.
  - Serves: the ceiling in §1 that no row can raise.
  - Gate: `cd shell/src-tauri && cargo test --lib models::tests::catalog_carries_the_large_turbo_row -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R1.md
- [x] R2 — When the Models screen lists speech models, the new row shall state its
  download size and its measured resident cost, and shall not be marked selected
  while the setting is empty.
  - Serves: a person choosing a 574 MB model without being told what it costs.
  - Gate: `cd shell/src-tauri && cargo test --lib models::tests::large_turbo_row_states_its_cost -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R2.md
- [x] R3 — While the `stt.model` setting is empty, `resolve_model_path` shall still
  resolve `whisper-base-q5`, so adding the row cannot move the default.
  - Serves: a default that changed because a row was added, not because anyone decided it.
  - Gate: `cd shell/src-tauri && cargo test --lib voice::model_tests::empty_selection_still_resolves_the_base_model -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R3.md
- [x] R4 — When the new row is selected, `resolve_model_path` shall resolve
  `ggml-large-v3-turbo-q5_0.bin` under the models directory and shall refuse with
  the existing "no voice model downloaded" message when the file is absent.
  - Serves: a selection that saves but transcribes with the previous model.
  - Gate: `cd shell/src-tauri && cargo test --lib voice::model_tests::resolve_model_path_finds_the_large_turbo_file -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R4.md
- [x] R5 — The PRD shall record, for `base`, `small` and the new row on the
  reference Mac, the real-time factor and the resident bytes with the model
  loaded, produced by `examples/stt_bench.rs` over at least five runs.
  - Serves: "is a large model worth 574 MB here" answered with a number.
  - Gate: `test -s docs/evidence/<YYYY-MM-DD>/offer-whisper-large-v3-turbo/R5.md` → exit 0
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md
- [x] R6 — The PRD shall show Settings → Models with all four speech rows, the new
  one included, captured from the `language` group of the screen harness.
  - Serves: a review of a visual change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png` → exit 0
  · evidence: docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R6.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R4 are Rust,
so `cd shell/src-tauri && cargo test --lib` is part of that gate already. R6 needs
the fixture in `shell/ui/scripts/capture-design-screens.mjs:258` extended with the
new row, or the screenshot shows three.

## 4. Visual

![Settings → Models with Whisper large-v3-turbo listed below Small](docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/ui-language-row.png)

The Models card with a fourth speech row: its name, its 574.0 MB download size and
its languages. Captured from the shipping screen once R6 lands, with the fixture in
`shell/ui/scripts/capture-design-screens.mjs:258` carrying the row.

```bash
node shell/ui/scripts/capture-design-screens.mjs \
  --only language --out docs/evidence/2026-12-11/offer-whisper-large-v3-turbo
```

A mockup of the row belongs in `docs/design-screens` while this is still a
proposal.

## 5. Out of scope

- Making large-v3-turbo the default, for anyone, on any machine.
- `q8_0`, `f16` and the CoreML encoder for the same architecture.
- Changing the RFC-0004 §4.7 envelope. R5 produces the number; whoever changes the
  limit cites it.
- Pinning an expected digest per model. `models.rs:258-268` computes a sha256,
  writes it beside the file and logs it — it does not compare against a published
  value, and this PRD does not add that.
- Any change to Parakeet, to the transcription pipeline, or to the backend choice.
- The upstream digest table itself: the sha256 in §1 is recorded here for the
  reviewer, not wired into the download.

## 6. History

- 2026-12-10 — PRD written.
- 2026-12-11 — R1 landed: the fourth catalogue row is in `models.rs`, and its test lives at the crate root because the gate's `-- --exact` matches the full `module::name` path that a `models::tests` test carries.
- 2026-12-11 — R5 landed: `base`, `small` and the new row measured with `examples/stt_bench.rs` over five passes each on the reference Mac (M4, 16 GB, macOS 26.0.1), CPU/BLAS release build. Resident stays inside §4.7 (101.5 MB at end for the large row); the large row does not meet §4.6's latency on the CPU path — RTF p50 2.184, 7031 ms for a 3.219 s clip — and `small` misses the same p50 at 1435 ms. A first attempt under a competing speech bench measured 4.2× slower and is recorded as superseded in the evidence.
- 2026-12-11 — R2 landed: the row carries `resident_mb` (measured 101.5 MB, R5's figure), the screen receives it and the speech-model list states it beside the download size; `row_selected` makes an empty `stt.model` tick no row, so adding the row cannot move the default by looking chosen.
- 2026-12-11 — R4 landed: `resolve_model_path_finds_the_large_turbo_file` proves the selected large row resolves its own file and refuses with Settings' "no voice model downloaded" when it is not on disk. The rule needed no production change — R3's `resolve_model_path_in` already answers from the catalogue row and checks the file — so the requirement's deliverable is the proof for this row, with the guarantee demonstrated by mutating the selection back to a fixed id and watching the same command fail.
- 2026-12-11 — R3 landed: the fallback an empty `stt.model` means is `voice::DEFAULT_MODEL_ID` (`whisper-base-q5`), and the rule moved behind `voice::resolve_model_path_in(models_dir, selected)` so it is a unit test instead of a claim about an app handle. The test writes a placeholder for every catalogued speech file, so only the rule can choose the row, and it lives at `voice::model_tests::empty_selection_still_resolves_the_base_model`.
- 2026-12-11 — R6 landed: `LANGUAGE_MODELS` carries the fourth row and the `language` group composes the picker expanded beside the Whisper row, so the image shows all four speech rows and the large one's stated cost (`0.57 GB download · 102 MB RAM`). The shipping control is a native `<select>`, 230 px wide and with its option list painted outside the page, so the group expands that same element into the browser's listbox rendering; the labels are the shipping `sttGroups`, and no shipping code changed. With the fourth fixture entry removed the same command shows three rows — the fixture is the deliverable, not decoration.
- 2026-12-15 — Northstar added: counts the four requirement tests plus the R5 measurement and R6 screenshot; measured 6 against target 6.
- 2026-12-15 — Review on #164 answered: the R3 test lives at `voice::model_tests` and the §4.7 wording correction from `fa7accb` are recorded here; the R2 listing now tests `catalog_rows`, the picker label says `slow on CPU` beside the measured cost, and the row's sha256 is enforced by `verify-the-model-checksum`'s `accept_download` (the §5 out-of-scope note predates that merge).
- 2026-12-20 — Northstar measured 6 of 6. Audit of Settings → Models found a failed model download silently vanished because `model:error`'s message was ignored; the row now shows the shell's failure sentence in an alert, pinned by `shell/ui/tests/model-download-error.spec.ts`.
- 2026-12-20 — Review on #196 answered: `slow on CPU` is keyed off the row's own measured `cpu_p50_ms` (`7031` for the large row) rather than `resident_mb`, the failed-download alert is one shared `ModelErrorAlert` used by Settings and onboarding, the R3 line names its real test module, R6's evidence moved to `docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/`, and R1's test pins the large row's sha256 that `accept_download` enforces.
- 2026-12-23 — Northstar measured 6 of 6. Audit of Settings → Models found a failed 574 MB download snapped the picker back to the selected Whisper Base row and hid **Download**, while a rejected `stt_download` invoke vanished silently; the chosen row now stays ready for a one-click retry and the shell's refusal is shown in the alert, pinned by two tests in `shell/ui/tests/model-download-error.spec.ts`.
- 2026-12-23 — Review on #230 answered: `model:done` now clears the failed-download alert only for its own model id so an overlapping successful download cannot erase another model's error, and the R6 screenshot was recaptured to show the `slow on CPU` label beside the large row.
- 2026-12-30 — Northstar measured 6 of 6. Audit of Settings → Models found a refused `stt_select` left the picker on a row the shell never stored with no message; selection now clears its own failure, returns to the shell's selected row and shows the reason in the alert, pinned by `shell/ui/tests/model-download-error.spec.ts`.
