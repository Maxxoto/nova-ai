---
feature: verify-the-model-checksum
branch: feat/verify-the-model-checksum
base: stage
rfc: docs/rfc/RFC-0004-voice-input-stt.md
surface: shell
visual: false
order: 205
depends: []
---

# Verify a model's bytes before the engine opens

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/models.rs:2` (the module header that claims
  "sha256 verification") · `:46` (`SttModel`, the registry row with no digest) ·
  `:274` (an existing file ends the download as `model:done`) · `:298` (the
  digest of whatever arrived, written beside the file) · `:327` (`size_bytes`
  used only for the progress denominator) · `:442` (the sidecar deleted with the
  model) · `shell/src-tauri/src/voice.rs:661` (the only check before whisper
  opens: `is_file()`) · `shell/src-tauri/src/tts.rs:245` (the same check before
  Kokoro opens, for both its model and its voicepack) · RFC-0004 §4.3 (line 77,
  "checksum-verified on load") · §5 (line 160, `{id, file, sha256, size_bytes,
  source_url}`) · §4.9 (line 147, "Model missing/corrupt → Prompt
  import/re-download; PTT disabled with tray indicator")

## 1. Problem

The module header says the model manager verifies a checksum. Nothing in the
tree compares one:

```
$ git grep -n 'sha256' -- shell/src-tauri/src/models.rs
shell/src-tauri/src/models.rs:2://! with explicit consent + progress events, sha256 verification, storage in
shell/src-tauri/src/models.rs:228:pub fn file_sha256(path: &std::path::Path) -> Result<String, String> {
shell/src-tauri/src/models.rs:292:    let result = fetch_to(&app, &id, model, &part_path).and_then(|sha256| {
shell/src-tauri/src/models.rs:294:        Ok(sha256)
shell/src-tauri/src/models.rs:297:        Ok(sha256) => {
shell/src-tauri/src/models.rs:298:            let _ = std::fs::write(final_path.with_extension("sha256"), &sha256);
shell/src-tauri/src/models.rs:299:            eprintln!("ruoxi: {id} downloaded to {} (sha256 {sha256})", final_path.display());
shell/src-tauri/src/models.rs:302:                serde_json::json!({ "id": id, "path": final_path.display().to_string(), "sha256": sha256 }),
shell/src-tauri/src/models.rs:442:        let _ = std::fs::remove_file(path.with_extension("sha256"));
shell/src-tauri/src/models.rs:595:    fn sha256_of_known_bytes() {
shell/src-tauri/src/models.rs:600:            file_sha256(&path).expect("hash"),
```

Every one of those is a compute, a write, a log, a delete or a test of the
function. The two mentions of the sidecar file are `write` (`:298`) and
`remove_file` (`:442`) — it is never
read, so it records the hash of what arrived rather than a comparison with what
was published. The registry row the catalogue carries has no field to compare
against:

```
$ sed -n '46,61p' shell/src-tauri/src/models.rs
pub struct SttModel {
    pub id: &'static str,
    pub kind: ModelKind,
    pub family: ModelFamily,
    pub name: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub size_bytes: u64,
    pub zh: &'static str,
    pub note: &'static str,
    /// The resident MiB this row was measured to hold with the model loaded,
    /// as `examples/stt_bench.rs` reports it (RSS at the end of a pass). It is
    /// `None` where nobody measured it: a row states the cost it has evidence
    /// for, never an estimate (PRD `offer-whisper-large-v3-turbo` R2/R5).
    pub resident_mb: Option<f64>,
}
```

RFC-0004 already decided both halves of this. §4.3: "Model file lives in the app
data dir; **checksum-verified on load**." §5 names the registry entry that makes
that possible: `{id, file, sha256, size_bytes, source_url}`. §4.9 (the error-path
table, not §6) names the failure: "Model missing/corrupt → Prompt
import/re-download; PTT disabled with tray indicator." The row above carries four
of those five fields — `id`, `file`, `size_bytes`, and `url` for `source_url` —
so `sha256` is the one it lacks.

§4.9's handling is **not built**: nothing watches the models from the tray, and
there is no import prompt beyond dropping a file into `models/` (`models.rs:4`).
The only half that exists is the refusal the recording path already prints, which
is the half R3 keeps; §4.9's indicator and prompt stay out of scope below rather
than being claimed as already done.

What a recording actually checks is that a path exists:

```
$ sed -n '657,664p' shell/src-tauri/src/voice.rs
    let entry = crate::models::any_entry(id)
        .filter(|m| m.kind == crate::models::ModelKind::Stt)
        .ok_or_else(|| format!("unknown stt model: {id}"))?;
    let path = models_dir.join(entry.file);
    if !path.is_file() {
        return Err("no voice model downloaded — Settings → Voice input".to_string());
    }
    Ok(path)
```

and a file that already exists short-circuits the download without opening it:

```
$ sed -n '273,280p' shell/src-tauri/src/models.rs
    let final_path = dir.join(model.file);
    if final_path.is_file() {
        let _ = app.emit(
            "model:done",
            serde_json::json!({ "id": id, "path": final_path.display().to_string() }),
        );
        return;
    }
```

The cost is paid by the person, in the one place they cannot diagnose it. A file
that was truncated by a full disk, written short by a killed process before the
rename, replaced by a same-length file from a mirror, or imported by hand (§4.3's
offline path, which never writes a sidecar) is a `PathBuf` that passes `is_file()`
and is handed to whisper.cpp, which trusts the ggml magic in its first bytes.
The utterance then fails at load, or — worse, because it is quiet — comes back as
invented text. The panel's error is the engine's own sentence, and Settings shows
the row as downloaded, so the only recovery left is to find the models directory,
guess which of the catalogue's files is damaged, delete it and download it again.
The module header tells anyone reading the source that this was already handled.

## 2. Solution

Give every downloadable row the digest its upstream publishes, and compare that
digest with the bytes the app is about to use: once on a fresh download, before
the `.part` file is renamed into place, and once before an engine opens a file
that is already on disk — a recording's whisper file (`voice.rs:661`) or a
synthesis's Kokoro model and voicepack (`tts.rs:245`, both checked only for
existence today). A disagreement is a refusal on the path that already exists —
no file is served, and no other row is quietly substituted, because falling back
to a smaller model would transcribe a meeting with a model nobody chose. How
often the bytes are re-hashed, and where a verified digest is remembered (per
load, or against size and modification time), is RFC-0004's decision to settle;
this PRD requires only that nothing the engine uses has gone unchecked. The
current implementation remembers a measured digest in-process against path,
length and modification time, so a same-length rewrite that preserves mtime
(silent bit rot, or a writer that restores mtime) is accepted for the rest of
the process; that residual window is accepted, since closing it would mean
re-hashing 574 MB on every resolve.

A digest identifies bytes only if the URL names one artifact. Every catalogue row
today names a moving target — `resolve/main` for the four Hugging Face rows
(`models.rs:104`, `:116`, `:128`, `:147`) and `raw/main` for the kokoro-tiny
model (`:136`), plus a release tag for the voicepack (`:177`) that its maintainer
can re-upload — so an upstream re-upload would change the bytes under a URL whose
digest stayed the same, and every download would then refuse with `model:error`
and no recovery short of an app update. R1 therefore pins each URL to the
upstream revision its digest was taken from, so the file a row names and the
digest it publishes cannot drift apart. Re-reading the digest from upstream at
runtime is a different thing, and is rejected below.

RFC-0004 §4.9's prescribed handling — PTT disabled with a tray indicator, and a
prompt to import or re-download — is not built anywhere in the tree today. R3 and
R4 keep the refusal the app already prints and add the verification that is
missing; they do not add the indicator, and this PRD does not claim §4.9 is
satisfied.

| Rejected | Reason |
| --- | --- |
| Compare `size_bytes` instead of a digest | A truncated file is a different length, but a substituted or hand-edited file of the same length passes. Length is not identity, and the download's `Content-Length` is the server's claim, not the bytes'. |
| Trust the `.sha256` sidecar the downloader writes | That file is the hash of whatever arrived — it says a download happened, not that the right file did — and a substituted download writes its own matching sidecar. It is also absent for the manual-import path §4.3 keeps. |
| Re-download automatically when the bytes disagree | Turns a local corruption into a network event with no consent, against §4.3's "the download is the ONLY model-related network event". The refusal tells the person, and Settings' existing download does the rest. |
| Verify only when a file is imported by hand | Leaves the common case — a download interrupted by a full disk or a killed process — unverified, and splits one rule into two behaviours to test. |
| Add a signature, or a digest the app publishes itself | The upstream repository already publishes a sha256 for each artifact it serves; a second trust root is a new decision, not this requirement. |
| Leave the URL on a mutable branch (`resolve/main`) and trust the digest | The digest is the identity of one artifact; a branch may serve different bytes tomorrow, and every download would then refuse with no recovery short of an app update. A pinned revision is what makes the digest mean something. |
| Ask upstream for the digest at load time | Turns a local check into the only other model-related network event §4.3 allows, and an offline app (§4.3's manual-import path) could not verify at all. The digest is fixed at build time, beside the URL it describes. |

## Northstar

- **Metric:** Count of the feature's five shipped guarantees that hold: every
  downloadable row publishes its digest at a pinned revision, a mismatched
  download is discarded without leaving a model or part file, a matching
  download still becomes the model, a corrupted speech model is refused before
  the engine opens with expected beside actual in the log, and a corrupted
  Kokoro model or voicepack is refused the same way
- **Command:** `bash scripts/northstar/verify-the-model-checksum.sh` → one
  number on stdout, exit 0 only at the target (anchors itself to the repo root,
  prints `0` with a non-zero status when it cannot find it, runs the five named
  Rust tests from `cargo test --lib -- --list`, runs each with `--exact` so a
  substring match cannot inflate a leg, counts a leg only when that exact test
  reports `1 passed; 0 failed`, names a failed leg with its cargo output on
  stderr, and stops with one `--list` report (including cargo's stderr) when the
  list itself fails)
- **Target:** 5
- **Last measured:** 5 — 2026-12-31

## 3. Requirements

- [x] R1 — Every downloadable row in `CATALOG` and `TTS_CATALOG` shall publish
  the sha256 the upstream repository serves for the exact file it names, and
  name that file at a pinned upstream revision rather than a mutable branch, so
  the bytes and the digest describe one artifact.
  - Serves: the registry entry RFC-0004 §5 names, which the code does not have —
    without it nothing can be compared.
  - Gate: `cd shell/src-tauri && cargo test --lib models::tests::every_downloadable_row_publishes_its_digest -- --exact` → `1 passed`
  - Evidence: the file records where each digest was read from (the upstream
    checksums file, release-asset digest, or the pinned revision's blob digest
    where upstream publishes none), because the gate can prove a digest is
    well formed but not that it is the right one.
  · evidence: docs/evidence/2026-12-11/verify-the-model-checksum/R1.md
- [x] R2 — When a download finishes, the app shall compare the bytes it wrote
  with the row's published digest before the file becomes the model, and a
  mismatch shall leave no model file behind, remove the part file and report on
  the `model:error` channel it already uses.
  - Serves: a download that is served to the engine without ever being checked.
  - Gate: `cd shell/src-tauri && cargo test --lib models::tests::a_download_that_mismatches_its_digest_is_discarded -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/verify-the-model-checksum/R2.md
- [x] R3 — When a speech file exists but its bytes do not match its row's
  published digest, resolving the model for a recording shall refuse — the
  engine is not opened, the refusal logs the row's expected digest beside the
  file's actual digest (the module already `eprintln!`s), and the person sees
  Settings' existing "no voice model downloaded — Settings → Voice input"
  instead of a failed or invented transcript.
  - Serves: a damaged or substituted file that reaches whisper.cpp, where the
    only symptom is a failed or wrong transcript with no way to tell why, and
    the log gives the diagnosis the sentence cannot.
  - Gate: `cd shell/src-tauri && cargo test --lib voice::model_tests::a_corrupted_model_refuses_before_the_engine_opens -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/verify-the-model-checksum/R3.md
- [x] R4 — When a Kokoro model or voicepack file exists but its bytes do not
  match its row's published digest, loading the synthesis engine shall refuse —
  the engine is not opened, the refusal names the damaged row and logs the
  expected digest beside the actual one, and the person sees Settings' existing
  "Kokoro not downloaded — Settings → Voice output". The rule lives in a pure
  function beside the path it guards, as `voice::resolve_model_path_in`
  (`voice.rs:648`) does, so the test needs no app handle.
  - Serves: the second load path, `tts.rs:245`, which checks only `is_file()` for
    both files before handing their paths to
    `kokoro_micro::TtsEngine::with_paths`.
  - Gate: `cd shell/src-tauri && cargo test --lib tts::tests::a_corrupted_voice_model_refuses_before_the_engine_opens -- --exact` → `1 passed`
  · evidence: docs/evidence/2026-12-11/verify-the-model-checksum/R4.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. All four
requirements are Rust, so `cd shell/src-tauri && cargo test --lib` is part of
that gate already.

## 4. Out of scope

- No new screen, label, button or icon: the refusal reuses the sentence Settings
  already prints, so nothing moves that needs a picture (`visual: false`). The
  wording stays even though a damaged file is not an undownloaded one — changing
  a user-facing string is a pixel change, and telling the two states apart is the
  next bullet.
- The RFC-0004 §4.9 handling itself — a PTT-disabled tray indicator and an
  import/re-download prompt. Neither exists today; adding the indicator is a UI
  change this PRD does not make.
- No "repair" or "re-download" affordance; the person clears the file and
  Settings downloads again, as today.
- Telling "never downloaded" apart from "downloaded but damaged" on the Models
  row — that is a state the row does not carry, and a separate PRD.
- Resumable downloads, mirrors, or a registry hosted by the app.
- Digests for anything outside the two catalogues, and for the catalogues' order,
  naming or cost labels.
- Replacing the sidecar file on disk: what happens to it is the RFC's to decide
  when it settles where a verified digest is remembered.

## 5. History

- 2026-12-11 — PRD written: the gap read from `models.rs:2`'s claim against
  `git grep -n 'sha256'`, the missing registry field, `voice.rs:661`, and
  RFC-0004 §4.3/§5/§4.9.
- 2026-12-11 — review answers: every citation re-read against `origin/stage`
  (the lines moved with `offer-whisper-large-v3-turbo`), the RFC row corrected
  from §6 to §4.9, the field count corrected to four of five, the TTS load path
  (`tts.rs:245`) given its own requirement R4, R3 and R4 required to log
  expected versus actual digests, R1 required to pin each URL to a revision and
  to record each digest's provenance, a mutable-branch row added to the rejected
  table with the no-network-at-load row beside it, and the sections renumbered
  after the omitted Visual section.
- 2026-12-11 — R1 ticked: `SttModel` carries `sha256`, all six rows name a pinned
  revision (a commit sha for the three repositories, GitHub's immutable
  release-asset id for `voices-v1.0.bin`), each digest was recomputed from the
  bytes its URL serves, and the gate is green. `fetch_to` sends
  `Accept: application/octet-stream` so the asset-id URL answers with the file
  rather than the asset's JSON.
- 2026-12-11 — R2 ticked: the rename that makes a part file the model is now
  `accept_download`, which compares the streamed digest with the row's before
  renaming; a mismatch removes the part file and returns the message `download`
  already emits on `model:error`, so neither the final file nor the `.sha256`
  sidecar nor `model:done` exists for bytes that were refused. The accepting half
  is pinned beside the refusing one.
- 2026-12-11 — R3 ticked: `voice::resolve_model_path_in` now resolves through
  `resolve_verified_model_path`, which compares the file's digest with the row's
  before returning a path, logs expected beside actual, and refuses with the
  sentence Settings already prints; a file it cannot read is refused the same
  way. `models::file_sha256` streams instead of reading the whole file, so
  verifying a 574 MB row costs no 574 MB allocation. How often the bytes are
  re-hashed stays RFC-0004's open decision; this run verifies on every resolve.
- 2026-12-11 — R4 ticked: `tts::resolve_kokoro_paths_in` resolves the Kokoro
  model and voicepack from the profile and the catalogue, then compares each
  file's digest with the one its row publishes before `kokoro_engine` can hand a
  path to the engine; a mismatch logs the row id, its file and the expected
  digest beside the actual one, and refuses with the sentence Settings already
  prints. The two duplicated `is_file()` guards (`kokoro_engine`, `tts_flash`)
  moved into that rule, so the census and the session describe the same
  artifact. `voice::model_digest_refusal` now labels the artifact it refuses, so
  the sentence is one implementation on both load paths. Every box is ticked;
  this feature is published for review.
- 2026-12-16 — northstar written and measured: five shipped guarantees (R1's
  pinned digests, R2's refusing and accepting download paths, R3's speech
  refusal, R4's Kokoro refusal) measured 5/5 with
  `bash scripts/northstar/verify-the-model-checksum.sh`, each leg requiring the
  exact named test to pass.
- 2026-12-16 — PR review answered: the harness passes `--exact` to every cargo
  leg, folds cargo's stderr into the single `--list` failure report, and stops
  before the five legs when `--list` itself fails; the Northstar section stays
  between Solution and Requirements like every other PRD.
- 2026-12-20 — measure: re-measured 5/5 on this branch. Auditing the Models
  download path found that clicking Cancel left `Download failed — cancelled`
  in the red alert because the shell's cancelled thread reports on
  `model:error`; the person's own cancel is now cleared silently, covered by
  `shell/ui/tests/model-download-error.spec.ts`.
- 2026-12-20 — measure audit, second finding: every resolve re-hashed the
  whole model (a panel recording resolved twice, read-aloud on every call, the
  Settings census again: 574 MB, or 325 MB + 28 MB for the voice pair). Unchanged
  bytes are now remembered for the process against path, length and modification
  time (`models::verified_file_sha256`), while a truncated, replaced or touched
  file is still hashed again; covered by
  `models::tests::an_unchanged_model_digest_is_remembered_until_the_file_changes`.
- 2026-12-20 — review answered: the Solution states the accepted residual window
  of the process-lifetime digest memory (same-length rewrite preserving mtime),
  the static beside it notes the parallel-test constraint and is renamed
  `MEASURED_DIGESTS` because it holds measured digests rather than verdicts, the
  cancel message the Models screen filters is a shared `DOWNLOAD_CANCELLED`
  constant pinned by a Rust test (both STT and Kokoro downloads emit it), and
  the spec block's stray blank line is removed.
- 2026-12-23 — measure: re-measured 5/5 with
  `bash scripts/northstar/verify-the-model-checksum.sh`. Auditing the recovery
  path found that a corrupt speech model was refused while Settings still showed
  the row On-Device with no way to delete it; the shell's existing `stt_delete`
  command was unwired. The speech row now exposes Remove, which calls it and
  keeps the removed row picked so Download is one click away; covered by
  `shell/ui/tests/model-download-error.spec.ts` and recorded in
  `docs/evidence/2026-12-23/verify-the-model-checksum/northstar.md`.
- 2026-12-31 — measure: re-measured 5/5 with
  `bash scripts/northstar/verify-the-model-checksum.sh`. Auditing the R4
  recovery path found the same dead end the speech row had: a corrupt Kokoro
  model or voicepack was refused while Settings still showed the bundle
  On-Device with no way to delete either file, and the shared delete command
  only resolved speech rows. The voice row now exposes Remove, wired to
  `stt_delete` for the model and its voicepack, with the command resolving any
  downloadable row like the downloader; covered by
  `shell/ui/tests/model-download-error.spec.ts` and recorded in
  `docs/evidence/2026-12-31/verify-the-model-checksum/northstar.md`.
