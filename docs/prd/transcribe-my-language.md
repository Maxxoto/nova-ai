---
feature: transcribe-my-language
branch: feat/transcribe-my-language
base: stage
rfc: docs/rfc/RFC-0004-voice-input-stt.md
surface: shell
visual: true
order: 105
depends: []
---

# Transcribe my language

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 6/6 requirements ticked, merged in [#79](https://github.com/Maxxoto/nova-ai/pull/79), [#80](https://github.com/Maxxoto/nova-ai/pull/80); evidence in [`docs/evidence/2026-12-10/transcribe-my-language/`](../evidence/2026-12-10/transcribe-my-language/)
- **Refs:** `shell/src-tauri/src/voice.rs:249` (`full.set_language(Some("auto"))`
  — the language is hardcoded for every model and every language) ·
  `:226-230` (`family_for_path` routes a Parakeet artefact to
  `transcribe_parakeet`, which has no language parameter at all) ·
  `:270-283` (`resolve_model_path`: the model comes from `stt.model`, defaulting
  to `whisper-base-q5`) · `shell/src-tauri/src/models.rs:45-75` (the catalog:
  `whisper-base-q5`, `whisper-small-q5`, `parakeet-tdt-0.6b`) ·
  `shell/src-tauri/src/meeting_capture.rs:232` (a meeting transcribes through
  the same `voice::transcribe`) · `README.md` known gaps: "Parakeet is English
  only"

## 1. Problem

A meeting in Indonesian comes back as English text. Nothing in the app chooses a
language, and one of the three models cannot do the job at all:

```rust
// voice.rs:249 — every model, every utterance
full.set_language(Some("auto"));
```

`auto` is the right default for a multilingual Whiper model and no help for a
model that is English only. `parakeet-tdt-0.6b` is in the same catalog as the
Whisper models (`models.rs:67-71`), it is selectable from Settings, and its
transcribe path takes no language parameter (`voice.rs:226-230`). So a user who
picks the smallest, fastest model gets an English transcript of Indonesian
speech, and neither the model row nor the answer says why.

Two consequences, one of them silent:

- **A wrong transcript with no warning.** The note that lands in the vault is
  fluent, confident and in the wrong language.
- **No way to pin a language.** `auto` re-detects on every window, and a meeting
  cut into 10-second chunks can flip language between chunks — one chunk
  Indonesian, the next English — which reads as a garbled note rather than as a
  detection failure.

## 2. Solution

Make the language a setting the user can pin, and make a model that cannot serve
that language say so before it is used:

- `stt_language`: `auto` (default), `en`, or `id`, round-trips through
  `Settings` and reaches the Whisper parameters instead of the hardcoded `auto`.
- Selecting Parakeet with a language other than `auto`/`en` is refused at model
  resolution with a message that names the model and the language, instead of
  producing English text for Indonesian audio.
- The meeting note records the language the transcript was taken in, so a note
  that mixes languages can be recognised as such rather than trusted.
- Settings, **Voice input** shows the language next to the model and marks
  Parakeet as English only.

| Rejected | Reason |
| --- | --- |
| Force a Whisper model and remove Parakeet from the catalog | Parakeet is the fastest option for English and it works; deleting a working model to protect one language is the wrong trade. |
| Detect the language once per meeting and keep it | Better than per chunk, but it still cannot be overridden, and the user is the one who knows which language the meeting is in. |
| Ship a bigger multilingual Whisper model as the answer | Model size is a separate decision with its own RAM envelope (RFC-0004 §4.7). The defect here is the missing setting, not the model's size. |
| Let the model guess and mark the note "language uncertain" | A note that says it might be in the wrong language is not usable. Refusing the combination is. |

## Northstar

- **Metric:** Count of the feature's six guarantees that hold: the model row reports the languages it serves, `stt_language` round-trips and rejects an unknown value, Parakeet refuses a language it cannot serve, the setting reaches the Whisper params, a meeting note records the language it was read in, and the language row screenshot exists
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'transcribe-my-language northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in models::tests::the_model_row_reports_its_languages settings::tests::stt_language_round_trips_and_rejects_unknown voice::tests::parakeet_refuses_a_language_it_cannot_serve voice::tests::the_setting_reaches_the_whisper_params; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: %s\n' "$t" >&2; fi; done; if out=$(uv run pytest -q tests/unit/test_meeting_note.py::test_the_note_records_its_language --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: tests/unit/test_meeting_note.py::test_the_note_records_its_language\n' >&2; fi; if test -s docs/evidence/2026-12-10/transcribe-my-language/ui-language-row.png; then n=$((n+1)); else printf 'transcribe-my-language northstar leg failed: ui-language-row.png\n' >&2; fi; echo "$n"; test "$n" -eq 6` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; the pytest leg requires its exact node id to run and report a line starting `1 passed`; a leg that fails is named on stderr, and a `--list` step that fails is named once, so a short count says which guarantee broke or that no rust leg could run at all)
- **Target:** 6
- **Last measured:** 6 — 2026-12-20

## 3. Requirements

- [x] R1 — `stt_language` (`auto` | `en` | `id`, default `auto`) shall round-trip
  through `Settings`, and an unknown value shall fall back to `auto` rather than
  reach the engine. · evidence: docs/evidence/2026-12-10/transcribe-my-language/R1.md
  - Serves: no way to pin a language.
  - Gate: `cd shell/src-tauri && cargo test --lib stt_language_round_trips_and_rejects_unknown` → `1 passed`
- [x] R2 — When a Whisper model transcribes, the language shall come from
  `stt_language` and not from the hardcoded `auto`, and `auto` shall still ask
  Whisper to detect. · evidence: docs/evidence/2026-12-10/transcribe-my-language/R2.md
  - Serves: `voice.rs:249` for every utterance.
  - Gate: `cd shell/src-tauri && cargo test --lib the_setting_reaches_the_whisper_params` → `1 passed`
- [x] R3 — When Parakeet is the selected model and `stt_language` is a language
  it does not support, model resolution shall fail with a message that names the
  model, the language and the Whisper alternative, and nothing shall transcribe.
  · evidence: docs/evidence/2026-12-10/transcribe-my-language/R3.md
  - Serves: English text for Indonesian speech with no warning.
  - Gate: `cd shell/src-tauri && cargo test --lib parakeet_refuses_a_language_it_cannot_serve` → `1 passed`
- [x] R4 — When a meeting note is written, it shall record the language the
  transcript was taken in, and shall mark a note whose chunks used more than one
  language. · evidence: docs/evidence/2026-12-10/transcribe-my-language/R4.md
  - Serves: a confident note in the wrong language.
  - Gate: `uv run pytest -q tests/unit/test_meeting_note.py -k the_note_records_its_language` → `1 passed`
- [x] R5 — The Settings voice row shall show the current language and shall mark
  Parakeet as English only before the model is selected, not after it fails.
  · evidence: docs/evidence/2026-12-10/transcribe-my-language/R5.md
  - Serves: a model row that hides its only limitation.
  - Gate: `cd shell/src-tauri && cargo test --lib the_model_row_reports_its_languages` → `1 passed`
- [x] R6 — The PRD shall show the language row and the Parakeet refusal.
  · evidence: docs/evidence/2026-12-10/transcribe-my-language/R6.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/transcribe-my-language/ui-language-row.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R3 and
R5 touch Rust and name their own `cargo test --lib` command; R4 touches the
Python note renderer and names its pytest.

## 4. Visual

![The language row in Settings, and the Parakeet refusal](docs/evidence/2026-12-10/transcribe-my-language/ui-language-row.png)

The Settings voice row with the language list, the English-only mark on Parakeet,
and the refusal message when the two disagree. Captured from the shipping app
once R5 lands.

## 5. Out of scope

- More languages than `auto`, `en` and `id`. The setting is a closed list so a
  typo cannot reach the engine; widening it is a one-line change per language
  with its own evidence.
- Translation. Ruoxi transcribes in the spoken language; it does not translate a
  meeting into another one (`set_translate(false)` at `voice.rs:250`).
- Model size, quantization or a new catalog entry.
- Detecting language per chunk and labelling each chunk in the transcript. R4
  records the fact that a note mixed languages; it does not try to localise it.
- Speech on the GPU (RFC-0012): a backend is not a language.

## 6. History

- 2026-12-10 — PRD written after an Indonesian meeting produced English text:
  `set_language(Some("auto"))` is hardcoded and Parakeet cannot serve Indonesian.
- 2026-12-10 — R6 captured: the Settings row in three states (Whisper + Indonesian,
  Parakeet + Indonesian, and the night theme) from a `language` group in the repo's
  own screenshot generator, because the claim is what the row shows, not that a
  field exists.
- 2026-12-10 — R1: `stt_language` is a setting the profile stores and a closed
  `SttLanguage` the engine is handed; an unknown value reads as `auto`.
- 2026-12-10 — R2: the profile's language reaches the Whisper params instead of
  the hardcoded `auto`; the loader prints the language it set before the model
  loads, and `auto` is still handed as whisper's own detection spelling.
- 2026-12-10 — R4: the note's front matter records the language it was read in
  (`en`, `mixed (en, id)` when the windows disagreed, `unknown` when nobody said
  one) and a mixed note is marked above its sections; `TranscriptChunk.language`
  is the field it reads.
- 2026-12-10 — R3: a model that cannot serve the pinned language is refused
  before anything loads, naming the model, the language and the Whisper
  alternative; `ModelFamily::stt_languages()` is the one list of what a family
  can transcribe.
- 2026-12-10 — R5: a catalog row carries the languages it serves, so Settings
  shows the language next to the model, marks Parakeet as English only in the
  picker before it is chosen, and repeats the shell's refusal sentence when the
  current pair cannot work.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the six language guarantees (four Rust tests, the meeting-note test and the Settings screenshot), ran the command on this Mac and measured `6` against the target `6`.
- 2026-12-20 — measured 6 of 6 again; the user-visible path was audited at target and Settings now has a `Speech to text language` picker (`auto` | `en` | `id`) persisted through `stt_save_language` and restored on reopen, instead of only showing the stored language as a read-only tag (`the Speech to text language picker pins the language and restores it`, `stt_save_language_stores_only_the_closed_names`).
