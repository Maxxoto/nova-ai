//! STT model manager (RFC-0004 §4.2/§4.3): model catalog, first-run download
//! with explicit consent + progress events, sha256 verification, storage in
//! the app data dir. The download is the only model-related network event;
//! manual import (dropping a file into `models/`) stays possible.

use std::io::Read;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::Emitter;

use crate::settings;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelKind {
    Stt,
    TtsModel,
    TtsVoices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    Whisper,
    Parakeet,
    Kokoro,
}

impl ModelFamily {
    /// The family's name as a log line spells it — the lowercase spelling the
    /// catalog's `family` field and `surfaces` use, so a reader can match
    /// `family=whisper` against the file they loaded (PRD `stt-flash-attention`
    /// R2, RFC-0013 §4.3.5).
    pub fn name(self) -> &'static str {
        match self {
            ModelFamily::Whisper => "whisper",
            ModelFamily::Parakeet => "parakeet",
            ModelFamily::Kokoro => "kokoro",
        }
    }

    /// The languages a family can transcribe, spelled the way `stt_language`
    /// spells them, and `auto` (let the model detect) only where detection is
    /// real. Parakeet is English only, so it cannot serve `id` at all — the
    /// refusal below is what stops an Indonesian meeting coming back as fluent
    /// English text (PRD `transcribe-my-language` R3).
    pub fn stt_languages(self) -> &'static [&'static str] {
        match self {
            ModelFamily::Whisper => &["auto", "en", "id"],
            ModelFamily::Parakeet => &["auto", "en"],
            ModelFamily::Kokoro => &[],
        }
    }
}

pub struct SttModel {
    pub id: &'static str,
    pub kind: ModelKind,
    pub family: ModelFamily,
    pub name: &'static str,
    pub file: &'static str,
    /// The file's upstream, pinned to an immutable revision: a commit sha for a
    /// repository that serves it, or GitHub's release-asset id for a release
    /// upload. The digest beside it identifies those bytes and nothing else, so
    /// it may never sit under a branch (`resolve/main`, `raw/main`) or a tag
    /// whose asset a maintainer can re-upload: upstream would then serve
    /// different bytes under a URL whose digest stayed the same (R1).
    pub url: &'static str,
    /// The sha256 the upstream publishes for exactly the bytes `url` serves —
    /// RFC-0004 §5's registry field, which the catalogue did not carry, so
    /// nothing could be compared with what arrived. Where it was read from is
    /// recorded per row in
    /// `docs/evidence/2026-12-11/verify-the-model-checksum/R1.md`.
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub zh: &'static str,
    pub note: &'static str,
    /// The resident MiB this row was measured to hold with the model loaded,
    /// as `examples/stt_bench.rs` reports it (RSS at the end of a pass). It is
    /// `None` where nobody measured it: a row states the cost it has evidence
    /// for, never an estimate (PRD `offer-whisper-large-v3-turbo` R2/R5).
    pub resident_mb: Option<f64>,
    /// The measured CPU latency p50 in ms for the R5 3.219 s benchmark clip
    /// (`examples/stt_bench.rs --runs 5`). Kept separate from `resident_mb` so
    /// a RAM measurement is never read as a latency claim; `None` where nobody
    /// measured it (review on #196).
    pub cpu_p50_ms: Option<u32>,
}

impl SttModel {
    /// The languages this row can transcribe, as the Languages the setting
    /// spells, so a row can say "English only" before the model is chosen
    /// rather than after an Indonesian meeting comes back in English (PRD
    /// `transcribe-my-language` R5). The row carries them whatever its state:
    /// a language limit is a property of the model, not of the download or of
    /// the current selection.
    pub fn languages(&self) -> Vec<&'static str> {
        self.family.stt_languages().to_vec()
    }

    /// One catalog row as the UI receives it.
    pub fn info(&self, downloaded: bool, selected: bool) -> SttModelInfo {
        SttModelInfo {
            id: self.id.to_string(),
            kind: self.kind,
            family: self.family,
            name: self.name.to_string(),
            file: self.file.to_string(),
            size_bytes: self.size_bytes,
            resident_mb: self.resident_mb,
            cpu_p50_ms: self.cpu_p50_ms,
            zh: self.zh.to_string(),
            note: self.note.to_string(),
            languages: self
                .languages()
                .into_iter()
                .map(str::to_string)
                .collect(),
            downloaded,
            selected,
        }
    }
}

pub const CATALOG: &[SttModel] = &[
    SttModel {
        id: "whisper-base-q5",
        kind: ModelKind::Stt,
        family: ModelFamily::Whisper,
        name: "Whisper Base",
        file: "ggml-base-q5_1.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        size_bytes: 59_707_625,
        zh: "marginal",
        note: "RFC-0004 default for M1 bring-up",
        resident_mb: None,
        cpu_p50_ms: Some(536),
    },
    SttModel {
        id: "whisper-small-q5",
        kind: ModelKind::Stt,
        family: ModelFamily::Whisper,
        name: "Whisper Small",
        file: "ggml-small-q5_1.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        size_bytes: 190_085_487,
        zh: "decent",
        note: "quality option; larger RAM envelope",
        resident_mb: None,
        cpu_p50_ms: Some(1435),
    },
    SttModel {
        id: "whisper-large-v3-turbo-q5",
        kind: ModelKind::Stt,
        family: ModelFamily::Whisper,
        name: "Whisper Large v3 Turbo",
        file: "ggml-large-v3-turbo-q5_0.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        size_bytes: 574_041_195,
        zh: "good",
        note: "largest multilingual model here; 574 MB download",
        // Measured on the reference Mac by `examples/stt_bench.rs --runs 5`:
        // RSS at the end of the pass, 101.5 MB — inside the RFC-0004 §4.7
        // 150 MB envelope. It is the only row whose cost is stated because it
        // is the only row that asks for a 574 MB download and the only one
        // measured to miss §4.6's latency (7031 ms p50 for a 3.219 s clip), so
        // it is the row a person must be warned about
        // (`docs/evidence/2026-12-11/offer-whisper-large-v3-turbo/R5.md`).
        resident_mb: Some(101.5),
        cpu_p50_ms: Some(7031),
    },
    SttModel {
        id: "parakeet-tdt-0.6b",
        kind: ModelKind::Stt,
        family: ModelFamily::Parakeet,
        name: "Parakeet 0.6B",
        file: "ggml-parakeet-tdt-0.6b-v2-q5_0.bin",
        url: "https://huggingface.co/JoaoZaokk/parakeet-tdt-0.6b-v2-ggml/resolve/873e1ee9a7e4871e407c77b2f413d8a5e8c0af17/ggml-parakeet-tdt-0.6b-v2-q5_0.bin",
        sha256: "f2d2b6eabaf77c8c67109e365db72fc4e20d69b52d1af184f3211ec7c530ae04",
        size_bytes: 427_494_308,
        zh: "none",
        note: "fast English STT (whisper.cpp libparakeet); no Chinese",
        resident_mb: None,
        cpu_p50_ms: None,
    },
];

pub const KOKORO_DEFAULT_ID: &str = "kokoro-onnx-fp32";
pub const KOKORO_VOICES_ID: &str = "kokoro-voices";

pub const TTS_CATALOG: &[SttModel] = &[
    SttModel {
        id: "kokoro-onnx-fp32",
        kind: ModelKind::TtsModel,
        family: ModelFamily::Kokoro,
        name: "Kokoro 82M",
        file: "kokoro-tiny.onnx",
        url: "https://github.com/8b-is/kokoro-tiny/raw/c3cd6b5649c6125a6c37bebf3131bb5f35c983b3/models/0.onnx",
        sha256: "7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5",
        size_bytes: 325_532_387,
        zh: "8 zh voices (v1.0)",
        note: "neural TTS, RFC-0005 primary engine; engine-compatible export (tokens input)",
        resident_mb: None,
        cpu_p50_ms: None,
    },
    SttModel {
        id: "kokoro-voices",
        kind: ModelKind::TtsVoices,
        family: ModelFamily::Kokoro,
        name: "Kokoro voicepacks",
        file: "voices-v1.0.bin",
        // GitHub's release-asset endpoint, by the asset's immutable id, which
        // was read from the release API's JSON (`releases/tags/model-files-v1.1`
        // → the `voices-v1.0.bin` asset): the tag it was uploaded under can be
        // re-pointed at a re-upload, and the digest would then refuse every
        // download. `fetch_to` sends `Accept: application/octet-stream` because
        // without it this URL answers with the asset's JSON, not the bytes. The
        // endpoint is metered — 60 requests an hour unauthenticated.
        url: "https://api.github.com/repos/thewh1teagle/kokoro-onnx/releases/assets/520134664",
        sha256: "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d",
        size_bytes: 28_214_398,
        zh: "54 voices",
        note: "required by the Kokoro model",
        resident_mb: None,
        cpu_p50_ms: None,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SttModelInfo {
    pub id: String,
    pub kind: ModelKind,
    pub family: ModelFamily,
    pub name: String,
    pub file: String,
    pub size_bytes: u64,
    /// The measured resident MiB with the model loaded (`SttModel::resident_mb`),
    /// so the list can state what a row costs before its download starts.
    #[serde(default)]
    pub resident_mb: Option<f64>,
    /// The measured CPU latency p50 in ms (`SttModel::cpu_p50_ms`), so the
    /// screen can label a slow row from latency rather than RAM.
    #[serde(default)]
    pub cpu_p50_ms: Option<u32>,
    pub zh: String,
    pub note: String,
    /// The `stt_language` names this model serves (`auto`, `en`, `id`). A row
    /// that serves two of the three says so in the row, before the pair is
    /// picked (PRD `transcribe-my-language` R5).
    #[serde(default)]
    pub languages: Vec<String>,
    pub downloaded: bool,
    pub selected: bool,
}

pub fn models_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("models"))
        .map_err(|e| format!("app data dir unavailable: {e}"))
}

pub fn catalog_entry(id: &str) -> Option<&'static SttModel> {
    CATALOG.iter().find(|m| m.id == id)
}

/// Any downloadable artifact (STT or TTS) by id — downloads are shared.
pub fn any_entry(id: &str) -> Option<&'static SttModel> {
    CATALOG
        .iter()
        .chain(TTS_CATALOG.iter())
        .find(|m| m.id == id)
}

/// The digest of a file on disk, read in chunks so verifying a 574 MB model does
/// not cost a 574 MB allocation: the load paths hash what is already there, and
/// the RAM envelope RFC-0004 §4.7 keeps is not something a check may spend.
pub fn file_sha256(path: &std::path::Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("open model: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer).map_err(|e| format!("read model: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// The identity a remembered model digest is keyed on: the path, the byte
/// length, and the modification time (seconds, nanoseconds). A file that was
/// truncated, replaced or touched changes at least one of the three and is
/// hashed again; an unchanged file keeps the measured digest remembered earlier
/// in this process.
type DigestKey = (PathBuf, u64, Option<(u64, u32)>);

/// Process-global, keyed by path too: tests run as parallel threads in one
/// process, so a test that rewrites a model at the same path with the same
/// length inside one mtime tick would read a stale measured digest. Tests that
/// reuse a path must clear this cache or use a unique temp path.
static MEASURED_DIGESTS: std::sync::Mutex<Vec<(DigestKey, String)>> =
    std::sync::Mutex::new(Vec::new());

fn digest_key(path: &std::path::Path) -> Option<DigestKey> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|when| when.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| (duration.as_secs(), duration.subsec_nanos()));
    Some((path.to_path_buf(), meta.len(), modified))
}

/// The digest of a model file, remembered for this process against the file's
/// path, length and modification time.
///
/// Verifying a 574 MB speech model or the 325 MB Kokoro pair on every resolve
/// costs a full-file read each time: a panel recording resolves twice
/// (`voice_ask_start` and `transcribe_utterance`), read-aloud resolves on each
/// call, and the Settings flash census resolves again. Remembering the digest
/// against size and modification time keeps the check on the load path — the
/// first resolve of unchanged bytes still hashes them, and a file that was
/// truncated, replaced or touched is hashed again — without re-reading the same
/// bytes for a digest already measured in this process.
pub fn verified_file_sha256(path: &std::path::Path) -> Result<String, String> {
    verified_file_sha256_with(path, &file_sha256)
}

fn verified_file_sha256_with(
    path: &std::path::Path,
    digest_of: &dyn Fn(&std::path::Path) -> Result<String, String>,
) -> Result<String, String> {
    let Some(key) = digest_key(path) else {
        // Let the digest itself report the missing or unreadable file.
        return digest_of(path);
    };
    if let Ok(cache) = MEASURED_DIGESTS.lock() {
        if let Some((_, digest)) = cache.iter().find(|(cached, _)| cached == &key) {
            return Ok(digest.clone());
        }
    }
    let digest = digest_of(path)?;
    // Only remember the measured digest when the file did not change while it
    // was read: a file rewritten mid-hash must not have its old bytes cached
    // under the new file's size and time.
    if digest_key(path).as_ref() == Some(&key) {
        if let Ok(mut cache) = MEASURED_DIGESTS.lock() {
            cache.retain(|(cached, _)| cached != &key && cached.0 != key.0);
            cache.push((key, digest.clone()));
        }
    }
    Ok(digest)
}

/// The message the shell reports on `model:error` when the person cancels a
/// download. Both STT and Kokoro downloads run through `fetch_to`, and the
/// Models screen filters exactly this word so the person's own click is not a
/// failure alert (see `a_cancelled_download_reports_the_word_the_screen_filters`).
const DOWNLOAD_CANCELLED: &str = "cancelled";

static CANCEL_REQUESTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn cancel_requested(id: &str) -> bool {
    CANCEL_REQUESTS
        .lock()
        .map(|pending| pending.iter().any(|entry| entry == id))
        .unwrap_or(false)
}

#[tauri::command]
pub fn download_cancel(id: String) {
    if let Ok(mut pending) = CANCEL_REQUESTS.lock() {
        if !pending.iter().any(|entry| entry == &id) {
            pending.push(id);
        }
    }
}

fn download(app: tauri::AppHandle, id: String) {
    let Some(model) = any_entry(&id) else {
        return;
    };
    if let Ok(mut pending) = CANCEL_REQUESTS.lock() {
        pending.retain(|entry| entry != &id);
    }
    let dir = match models_dir(&app) {
        Ok(dir) => dir,
        Err(e) => {
            let _ = app.emit("model:error", serde_json::json!({ "id": id, "message": e }));
            return;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        let _ = app.emit(
            "model:error",
            serde_json::json!({ "id": id, "message": format!("create models dir: {e}") }),
        );
        return;
    }
    let final_path = dir.join(model.file);
    if final_path.is_file() {
        let _ = app.emit(
            "model:done",
            serde_json::json!({ "id": id, "path": final_path.display().to_string() }),
        );
        return;
    }
    let stale_prefix = format!("{}.", model.file);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(&stale_prefix) && name.ends_with(".part") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let part_path = dir.join(format!("{}.{}.part", model.file, ulid::Ulid::generate()));
    let result = fetch_to(&app, &id, model, &part_path).and_then(|sha256| {
        accept_download(model, &part_path, &final_path, &sha256).map(|()| sha256)
    });
    match result {
        Ok(sha256) => {
            let _ = std::fs::write(final_path.with_extension("sha256"), &sha256);
            eprintln!("ruoxi: {id} downloaded to {} (sha256 {sha256})", final_path.display());
            let _ = app.emit(
                "model:done",
                serde_json::json!({ "id": id, "path": final_path.display().to_string(), "sha256": sha256 }),
            );
        }
        Err(message) => {
            let _ = std::fs::remove_file(&part_path);
            eprintln!("ruoxi: {id} download failed: {message}");
            let _ = app.emit("model:error", serde_json::json!({ "id": id, "message": message }));
        }
    }
}

/// Make a finished download the model, or discard it.
///
/// R2 (`verify-the-model-checksum`): the bytes that arrived are not the model
/// until they match the digest the row publishes. The download streams into
/// `<file>.<ulid>.part` and only this rename makes it the path the engine opens,
/// so a refusal here is the one place that keeps a damaged file from being
/// served — and leaves neither a final file for `voice::resolve_model_path` to
/// hand to whisper nor a part file for a later download to resume onto. The
/// error is the arm `download` reports on `model:error`.
fn accept_download(
    model: &SttModel,
    part_path: &std::path::Path,
    final_path: &std::path::Path,
    actual_sha256: &str,
) -> Result<(), String> {
    if actual_sha256 != model.sha256 {
        let _ = std::fs::remove_file(part_path);
        return Err(format!(
            "sha256 mismatch for {}: the row publishes {}, the download is {} — discarded",
            model.file, model.sha256, actual_sha256
        ));
    }
    std::fs::rename(part_path, final_path).map_err(|e| format!("finalize download: {e}"))
}

/// The shell's own `User-Agent` on every model download. GitHub's release-asset
/// API rejects a request that carries none, and `ureq`'s default (`ureq/3.x`) is
/// a library detail a version bump can change: the row that downloads through
/// `api.github.com` must not depend on it. Naming the app here also makes the
/// request in `docs/evidence/2026-12-11/verify-the-model-checksum/R1.md`
/// reproducible from outside the shell.
const DOWNLOAD_USER_AGENT: &str = concat!("ruoxi-shell/", env!("CARGO_PKG_VERSION"));

/// One model download request, built the same way for `fetch_to` and for the
/// live test that proves the release-asset URL answers.
///
/// `Accept: application/octet-stream` is what makes a release-asset URL
/// (`api.github.com/.../releases/assets/<id>`) answer with the file: without it
/// the API returns the asset's JSON metadata. Every other row serves bytes
/// whatever the header says, and GitHub's 302 to its storage host is followed by
/// ureq.
fn download_request(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    ureq::get(url)
        .header("Accept", "application/octet-stream")
        .header("User-Agent", DOWNLOAD_USER_AGENT)
}

fn fetch_to(
    app: &tauri::AppHandle,
    id: &str,
    model: &SttModel,
    part_path: &std::path::Path,
) -> Result<String, String> {
    let response = download_request(model.url)
        .call()
        .map_err(|e| format!("download request failed: {e}"))?;
    let total: u64 = response
        .headers()
        .get("Content-Length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(model.size_bytes);
    let mut file =
        std::fs::File::create(part_path).map_err(|e| format!("create temp file: {e}"))?;
    let mut reader = response.into_body().into_reader();
    let mut buffer = [0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut hasher = Sha256::new();
    let mut logged_percent = 0u64;
    eprintln!("ruoxi: downloading {id} ({total} bytes) from {}", model.url);
    let mut first_emit_logged = false;
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| format!("download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        if cancel_requested(id) {
            eprintln!("ruoxi: download {id} cancelled at {downloaded}/{total}");
            return Err(DOWNLOAD_CANCELLED.to_string());
        }
        hasher.update(&buffer[..n]);
        std::io::Write::write_all(&mut file, &buffer[..n])
            .map_err(|e| format!("write model data: {e}"))?;
        downloaded += n as u64;
        let percent = if total > 0 { downloaded * 100 / total } else { 0 };
        if percent >= logged_percent + 10 || downloaded == total {
            logged_percent = percent;
            eprintln!(
                "ruoxi: {id} {percent}% ({downloaded}/{total} bytes, {:.1} MB)",
                downloaded as f64 / 1_000_000.0
            );
        }
        match app.emit(
            "model:progress",
            serde_json::json!({ "id": id, "downloaded": downloaded, "total": total }),
        ) {
            Ok(()) if !first_emit_logged => {
                first_emit_logged = true;
                eprintln!("ruoxi: model:progress events flowing (first emit ok: {downloaded}/{total})");
            }
            Err(e) => eprintln!("ruoxi: model:progress emit failed: {e}"),
            Ok(()) => {}
        }
    }
    if downloaded == 0 {
        return Err("empty download".to_string());
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[tauri::command]
pub fn stt_catalog(app: tauri::AppHandle) -> Result<Vec<SttModelInfo>, String> {
    catalog_list(&app, CATALOG, &settings::load(&app).stt.model)
}

#[tauri::command]
pub fn tts_model_catalog(app: tauri::AppHandle) -> Result<Vec<SttModelInfo>, String> {
    catalog_list(&app, TTS_CATALOG, &settings::load(&app).tts.model)
}

/// Whether a catalog row is the selected one, given the saved setting.
///
/// The saved setting names the chosen row; no catalogue id is empty, so an
/// empty setting names none (the same answer the earlier `selected == m.id`
/// gave). The default (`whisper-base-q5`) is applied when a recording resolves
/// its file (`voice::resolve_model_path`), not by ticking a row, so adding a row
/// cannot make it look chosen before anyone chose it (PRD
/// `offer-whisper-large-v3-turbo` R2).
pub fn row_selected(setting: &str, id: &str) -> bool {
    !setting.is_empty() && setting == id
}

/// Map a catalogue to the rows the screen receives. `catalog_list` supplies the
/// filesystem check; keeping the selection rule here lets a test pin the whole
/// listing, not only `row_selected` on its own.
fn catalog_rows(
    catalog: &'static [SttModel],
    selected: &str,
    is_downloaded: impl Fn(&SttModel) -> bool,
) -> Vec<SttModelInfo> {
    catalog
        .iter()
        .map(|m| m.info(is_downloaded(m), row_selected(selected, m.id)))
        .collect()
}

fn catalog_list(
    app: &tauri::AppHandle,
    catalog: &'static [SttModel],
    selected: &str,
) -> Result<Vec<SttModelInfo>, String> {
    let dir = models_dir(app)?;
    Ok(catalog_rows(catalog, selected, |m| dir.join(m.file).is_file()))
}



/// Starts the download in the background; progress streams as
/// `model:progress` / `model:done` / `model:error` events. Shared by the STT
/// and TTS catalogs.
#[tauri::command]
pub fn stt_download(app: tauri::AppHandle, id: String) -> Result<(), String> {
    if any_entry(&id).is_none() {
        return Err(format!("unknown model: {id}"));
    }
    std::thread::spawn(move || download(app, id));
    Ok(())
}

#[tauri::command]
pub fn stt_select(app: tauri::AppHandle, id: String) -> Result<(), String> {
    if catalog_entry(&id).is_none() {
        return Err(format!("unknown model: {id}"));
    }
    settings::update(&app, |settings| settings.stt.model = id)
}

/// Removes one downloadable artifact (STT or TTS — shared like the downloader)
/// and clears any saved selection that named it.
fn remove_entry_file(dir: &std::path::Path, model: &SttModel) -> Result<(), String> {
    let path = dir.join(&model.file);
    if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| format!("delete model: {e}"))?;
        let _ = std::fs::remove_file(path.with_extension("sha256"));
    }
    Ok(())
}

#[tauri::command]
pub fn stt_delete(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let model = any_entry(&id).ok_or_else(|| format!("unknown model: {id}"))?;
    let dir = models_dir(&app)?;
    remove_entry_file(&dir, model)?;
    settings::update(&app, |settings| {
        if settings.stt.model == id {
            settings.stt.model = String::new();
        }
        if settings.tts.model == id {
            settings.tts.model = String::new();
        }
    })
}

#[tauri::command]
pub fn tts_model_select(app: tauri::AppHandle, id: String) -> Result<(), String> {
    if !TTS_CATALOG.iter().any(|m| m.id == id) {
        return Err(format!("unknown tts model: {id}"));
    }
    settings::update(&app, |settings| settings.tts.model = id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_a_tts_entry_removes_its_file_and_sidecar() {
        let dir = tempfile::tempdir().expect("tempdir");
        let model = any_entry(KOKORO_VOICES_ID)
            .expect("the voicepack row resolves through the shared catalog lookup");
        let path = dir.path().join(&model.file);
        let sidecar = path.with_extension("sha256");
        std::fs::write(&path, b"voicepack bytes").expect("write the voicepack");
        std::fs::write(&sidecar, b"digest").expect("write its digest sidecar");

        remove_entry_file(dir.path(), model).expect("delete the TTS artifact");

        assert!(!path.exists(), "the voicepack file is removed");
        assert!(!sidecar.exists(), "its digest sidecar is removed with it");
    }

    #[test]
    fn ids_are_unique_across_stt_and_tts_catalogs() {
        let mut ids: Vec<&str> = CATALOG
            .iter()
            .chain(TTS_CATALOG.iter())
            .map(|m| m.id)
            .collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count);
        assert!(any_entry("kokoro-voices").is_some());
        assert!(any_entry("whisper-base-q5").is_some());
    }

    #[test]
    fn catalogs_partition_by_kind() {
        assert!(CATALOG.iter().all(|m| m.kind == ModelKind::Stt));
        assert!(CATALOG
            .iter()
            .all(|m| matches!(m.family, ModelFamily::Whisper | ModelFamily::Parakeet)));
        assert!(TTS_CATALOG
            .iter()
            .all(|m| matches!(m.kind, ModelKind::TtsModel | ModelKind::TtsVoices)));
        assert!(TTS_CATALOG.iter().all(|m| m.family == ModelFamily::Kokoro));
        assert!(TTS_CATALOG
            .iter()
            .any(|m| m.id == KOKORO_DEFAULT_ID && m.kind == ModelKind::TtsModel));
        assert!(TTS_CATALOG
            .iter()
            .any(|m| m.id == KOKORO_VOICES_ID && m.kind == ModelKind::TtsVoices));
    }

    /// Settings phrases a refusal as "it serves <names> only" (`ModelRows.tsx`
    /// `languageRefusal`), and it skips a model that lists no language at all,
    /// so the empty `<names>` that read "it serves  only" is reachable only
    /// through a family that serves `auto` and nothing else. `auto` is a request
    /// to detect, never a language a model *only* speaks, so no family may serve
    /// it alone: the row keeps its sentence, and the shell keeps its own
    /// "serves no language a transcript can be taken in" (review, PR #80
    /// finding 2).
    #[test]
    fn a_family_that_serves_a_language_serves_one_a_sentence_can_name() {
        for family in [
            ModelFamily::Whisper,
            ModelFamily::Parakeet,
            ModelFamily::Kokoro,
        ] {
            let served = family.stt_languages();
            let pinned = served
                .iter()
                .any(|name| *name != crate::stt_language::SttLanguage::Auto.name());
            assert!(
                served.is_empty() || pinned,
                "{family:?} serves {served:?}: `auto` alone cannot be phrased as \"serves … \
                 only\", and the Settings row would render the double space"
            );
        }
    }

    #[test]
    fn catalog_ids_are_unique_and_files_map_back() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|m| m.id).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for id in ids {
            assert!(catalog_entry(id).is_some());
        }
    }

    #[test]
    fn every_catalog_entry_targets_its_own_file() {
        let mut files: Vec<&str> = CATALOG.iter().map(|m| m.file).collect();
        files.sort_unstable();
        let count = files.len();
        files.dedup();
        assert_eq!(files.len(), count);
    }

    /// R5: the Settings voice row has to say which language a model serves
    /// while it is still a choice. Parakeet is English only, and that fact
    /// belongs in the row before the model is selected — a user who picks it
    /// with `stt_language: id` otherwise learns it from a failed recording.
    #[test]
    fn the_model_row_reports_its_languages() {
        use crate::stt_language::SttLanguage;

        let parakeet = catalog_entry("parakeet-tdt-0.6b").expect("parakeet in the catalog");
        // Neither downloaded nor selected: exactly the state the row is in
        // before the model is chosen, and the language list is already there.
        let row = parakeet.info(false, false);
        assert_eq!(row.languages, vec!["auto", "en"]);
        assert!(
            !row.languages.iter().any(|name| name == "id"),
            "parakeet cannot transcribe Indonesian and the row must not imply it can"
        );

        let whisper = catalog_entry("whisper-base-q5").expect("whisper-base in the catalog");
        assert_eq!(whisper.info(false, false).languages, vec!["auto", "en", "id"]);

        // A language the row reports has to be one the setting can hold, in
        // the spelling the engine is handed, or the row would name a language
        // that reaches a model as an unknown string.
        for entry in CATALOG {
            for name in entry.info(true, true).languages {
                assert_eq!(
                    SttLanguage::from_setting(&name).name(),
                    name.as_str(),
                    "{} reports {name:?}, which is not a stt_language",
                    entry.id
                );
            }
        }

        // The download and selection state change nothing about the languages.
        assert_eq!(parakeet.info(true, true).languages, parakeet.languages());
    }

    /// R2 (`verify-the-model-checksum`): a download that does not match the
    /// digest its row publishes is discarded, not renamed into place.
    ///
    /// The bytes a broken transfer leaves behind are the case `is_file()`
    /// cannot see: a file cut short by a full disk, written short by a process
    /// killed before the rename, or replaced through §4.3's manual-import path
    /// passes the existence check and reaches the engine, where the only symptom
    /// is a failed or invented transcript. So the fixture is hashed from the
    /// bytes actually on disk — the same read the download's own digest is
    /// compared with — and its digest must disagree with the row's.
    #[test]
    fn a_download_that_mismatches_its_digest_is_discarded() {
        let dir = tempfile::tempdir().expect("tempdir");
        let row = catalog_entry("whisper-base-q5").expect("the base row is in the catalogue");
        let part_path = dir.path().join(format!("{}.test.part", row.file));
        let final_path = dir.path().join(row.file);
        std::fs::write(&part_path, b"ggml: a transfer that was cut short")
            .expect("write a part file that is not the model");
        let arrived = file_sha256(&part_path).expect("hash what arrived");
        assert_ne!(
            arrived, row.sha256,
            "the fixture's own digest must not be the one the row publishes"
        );

        let refusal = accept_download(row, &part_path, &final_path, &arrived)
            .expect_err("a digest that disagrees with the row is refused");

        assert!(
            refusal.contains(row.sha256),
            "the refusal names the expected digest, so the log can diagnose it: {refusal}"
        );
        assert!(
            refusal.contains(&arrived),
            "the refusal names what arrived: {refusal}"
        );
        assert!(
            !final_path.exists(),
            "no model file may be left where `voice::resolve_model_path` would open it"
        );
        assert!(
            !part_path.exists(),
            "the part file is discarded, not left for a later download to resume onto"
        );
    }

    #[test]
    fn a_download_that_matches_its_digest_becomes_the_model() {
        // The same path, accepting: without this, a refusal that never renames
        // anything would pass the test above while no download could ever
        // become a model. The row is a fixture because a real catalogue row's
        // 60–574 MB cannot be written here; only the digest and the two paths
        // matter to `accept_download`.
        let dir = tempfile::tempdir().expect("tempdir");
        let bytes = b"ggml: the bytes the row publishes";
        let part_path = dir.path().join("fixture.bin.1.part");
        let final_path = dir.path().join("fixture.bin");
        std::fs::write(&part_path, bytes).expect("write the part file");
        let digest = file_sha256(&part_path).expect("hash the part file");
        let row = SttModel {
            id: "fixture",
            kind: ModelKind::Stt,
            family: ModelFamily::Whisper,
            name: "fixture",
            file: "fixture.bin",
            url: "https://example.test/fixture.bin",
            // `SttModel` carries static strings; the fixture's digest is made
            // once, for this test, and lives for the process.
            sha256: Box::leak(digest.into_boxed_str()),
            size_bytes: bytes.len() as u64,
            zh: "",
            note: "",
            resident_mb: None,
            cpu_p50_ms: None,
        };

        accept_download(&row, &part_path, &final_path, row.sha256)
            .expect("a download that matches its row is accepted");

        assert_eq!(
            std::fs::read(&final_path).expect("the model file exists"),
            bytes,
            "the bytes that were checked are the bytes the engine opens"
        );
        assert!(
            !part_path.exists(),
            "the part file is consumed by the rename"
        );
    }

    #[test]
    fn sha256_of_known_bytes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("x.bin");
        std::fs::write(&path, b"abc").expect("write");
        assert_eq!(
            file_sha256(&path).expect("hash"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// The Models screen treats `model:error` with exactly "cancelled" as the
    /// person's own Cancel click and shows no failure alert. Both STT and
    /// Kokoro downloads go through `fetch_to`, so this pins the word against a
    /// silent rewording that would pass the Playwright mock and bring the red
    /// alert back.
    #[test]
    fn a_cancelled_download_reports_the_word_the_screen_filters() {
        assert_eq!(DOWNLOAD_CANCELLED, "cancelled");
    }

    /// A resolve must not re-read a 574 MB model that has not changed, but a
    /// file that has changed must be hashed again before it can reach an engine.
    /// The verdict is remembered against the file's size and modification time,
    /// so the same bytes resolve once per process and a replaced or truncated
    /// file is never served from a stale verdict.
    #[test]
    fn an_unchanged_model_digest_is_remembered_until_the_file_changes() {
        use std::cell::Cell;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("remembered.bin");
        std::fs::write(&path, b"first bytes of the model").expect("write the model file");
        let calls = Cell::new(0);
        let counting = |file: &std::path::Path| {
            calls.set(calls.get() + 1);
            file_sha256(file)
        };

        let first = verified_file_sha256_with(&path, &counting).expect("hash the first bytes");
        let second = verified_file_sha256_with(&path, &counting).expect("read the verdict again");
        assert_eq!(first, second, "the remembered digest is the file's digest");
        assert_eq!(
            calls.get(),
            1,
            "an unchanged file is hashed once, not on every resolve"
        );

        std::fs::write(&path, b"different bytes, a different length").expect("replace the model");
        let third = verified_file_sha256_with(&path, &counting).expect("hash the new bytes");
        assert_ne!(
            third, first,
            "a changed file has a new digest, not the remembered one"
        );
        assert_eq!(
            calls.get(),
            2,
            "a changed file is hashed again before it can reach an engine"
        );
        assert_eq!(third, file_sha256(&path).expect("hash on disk"));
    }

    /// R1 (`offer-whisper-large-v3-turbo`): the catalogue carries a fourth
    /// speech-to-text row — the largest multilingual one — so an Indonesian or
    /// mixed meeting is not transcribed by Small for want of anything better to
    /// pick. The row names the published ggml file and its real byte count, and it
    /// serves what a Whisper model serves: detection, English, Indonesian.
    ///
    /// It lives in `models::tests` beside the catalogue it pins: the PRD's gate
    /// names the full `models::tests::...` path, so `-- --exact` selects it here.
    #[test]
    fn catalog_carries_the_large_turbo_row() {
        use crate::models::{catalog_entry, ModelFamily, ModelKind};
        let row = catalog_entry("whisper-large-v3-turbo-q5")
            .expect("the large-v3-turbo row is in the catalogue");
        assert_eq!(row.kind, ModelKind::Stt);
        assert_eq!(row.family, ModelFamily::Whisper);
        assert_eq!(row.file, "ggml-large-v3-turbo-q5_0.bin");
        assert_eq!(row.size_bytes, 574_041_195);
        assert_eq!(
            row.sha256, "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            "the row publishes the upstream digest accept_download enforces"
        );
        assert_eq!(row.info(false, false).languages, vec!["auto", "en", "id"]);
    }

    /// R2 (`offer-whisper-large-v3-turbo`): the row adds a 574 MB download to a
    /// list whose other rows are 60–190 MB, and on this engine it costs ~102 MB of
    /// RAM and ~7 s per 3.2 s clip. A row that does not say that is a trap: the
    /// price is discovered after the download, in a slow transcript. The row
    /// therefore carries the download size and the resident bytes R5 measured,
    /// and an empty `stt.model` still marks nothing as selected — the base model
    /// is applied when a recording resolves a file, not by ticking a row.
    ///
    /// Read through the serialized row because that is what the screen receives:
    /// a value the JSON does not carry is a value the screen cannot state.
    #[test]
    fn large_turbo_row_states_its_cost() {
        use crate::models::{catalog_entry, row_selected};
        let entry = catalog_entry("whisper-large-v3-turbo-q5")
            .expect("the large-v3-turbo row is in the catalogue");
        let json = serde_json::to_value(entry.info(false, row_selected("", entry.id)))
            .expect("a catalog row serialises for the screen");
        assert_eq!(json["size_bytes"], 574_041_195, "the row states its download");
        assert_eq!(
            json["resident_mb"], 101.5,
            "the row states the resident cost R5 measured"
        );
        assert_eq!(
            json["cpu_p50_ms"], 7031,
            "the row carries the latency R5 measured separately from its RAM cost"
        );
        assert_eq!(
            json["selected"], false,
            "an empty setting marks no row selected"
        );
        let rows = catalog_rows(CATALOG, "", |_| false);
        assert!(
            rows.iter().all(|row| !row.selected),
            "the listing the screen receives marks no row selected for an empty setting"
        );
        let chosen = catalog_rows(CATALOG, "whisper-large-v3-turbo-q5", |_| false);
        let selected: Vec<&str> = chosen
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(
            selected,
            vec!["whisper-large-v3-turbo-q5"],
            "a saved setting marks exactly the row it names, through the listing path"
        );
    }

    fn is_sha256_hex(value: &str) -> bool {
        value.len() == 64
            && value
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    }

    /// A URL names an immutable revision when one of its path segments is a
    /// 40-character commit sha, or when it is GitHub's release-asset endpoint,
    /// whose numeric id is immutable even though the tag it was uploaded under
    /// is not. A branch name (`main`, `master`) is not a revision: upstream can
    /// serve different bytes under it tomorrow, and a digest pinned to it would
    /// refuse every download with no recovery short of an app update.
    fn names_a_pinned_revision(url: &str) -> bool {
        url.split('/').any(|segment| {
            segment.len() == 40
                && segment
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        }) || url
            .strip_prefix("https://api.github.com/repos/")
            .is_some_and(|rest| rest.contains("/releases/assets/"))
    }

    /// R1 (`verify-the-model-checksum`): RFC-0004 §5 names the model registry
    /// entry `{id, file, sha256, size_bytes, source_url}`, and §4.3 promises the
    /// file is "checksum-verified on load". The catalogue carried four of those
    /// five fields, so nothing could ever be compared: the `.sha256` sidecar the
    /// downloader writes records the hash of whatever arrived, and the loaders
    /// check `is_file()`. This pins the fifth field on every downloadable row,
    /// together with the half that makes a digest mean something — a URL at an
    /// immutable revision, so the bytes and the digest describe one artifact.
    ///
    /// It lives in `models::tests` beside the catalogue it pins: the PRD's gate
    /// names the full `models::tests::...` path, so `-- --exact` selects it here.
    #[test]
    fn every_downloadable_row_publishes_its_digest() {
        let mut digests: Vec<(&str, &str)> = Vec::new();
        let mut urls: Vec<(&str, &str)> = Vec::new();
        for row in CATALOG.iter().chain(TTS_CATALOG.iter()) {
            assert!(
                is_sha256_hex(row.sha256),
                "{} publishes {:?} as the sha256 of {}, which is not 64 lowercase hex \
                 characters — the bytes it downloads could not be compared with it",
                row.id,
                row.sha256,
                row.file
            );
            assert!(
                row.url.starts_with("https://"),
                "{} downloads {} over {:?}, and a model is not fetched in the clear",
                row.id,
                row.file,
                row.url
            );
            for mutable in [
                "/resolve/main/",
                "/resolve/master/",
                "/raw/main/",
                "/raw/master/",
                "/blob/main/",
            ] {
                assert!(
                    !row.url.contains(mutable),
                    "{} names {mutable}, a mutable branch: upstream may serve different bytes \
                     under it, and the digest would then refuse every download",
                    row.id
                );
            }
            assert!(
                names_a_pinned_revision(row.url),
                "{} names no pinned revision: {:?} carries neither a 40-character commit sha \
                 nor a GitHub release-asset id",
                row.id,
                row.url
            );
            if !row.url.contains("/releases/assets/") {
                // The URL has to name one artifact — a file name, not a
                // directory or a page. It need not match `file`: that is the
                // local name a row is stored under, and the kokoro row renames
                // upstream's `0.onnx` to `kokoro-tiny.onnx` rather than
                // migrating every install that already holds it.
                let served = row.url.rsplit('/').next().unwrap_or_default();
                assert!(
                    served.contains('.'),
                    "{}'s URL ends in {served:?}, which is not a file name: {}",
                    row.id,
                    row.url
                );
            }
            digests.push((row.id, row.sha256));
            urls.push((row.id, row.url));
        }
        // A copy-paste that leaves two rows on one digest, or on one artifact,
        // would make a row describe bytes nobody ships.
        for (index, (id, digest)) in digests.iter().enumerate() {
            for (other, other_digest) in &digests[index + 1..] {
                assert_ne!(
                    digest, other_digest,
                    "{id} and {other} publish the same digest; one of them is copied"
                );
            }
        }
        for (index, (id, url)) in urls.iter().enumerate() {
            for (other, other_url) in &urls[index + 1..] {
                assert_ne!(
                    url, other_url,
                    "{id} and {other} download the same artifact under two rows"
                );
            }
        }
    }

    /// The voices row is the one download that goes through GitHub's API instead
    /// of a plain file URL, and that endpoint is stricter than the storage host:
    /// it rejects a request with no `User-Agent`, and every request is charged to
    /// the unauthenticated 60-per-hour bucket. A curl transcript proves the URL
    /// serves the file; this proves the client the app uses gets it, through the
    /// same `download_request` `fetch_to` calls, and that the bytes are the ones
    /// the row publishes.
    ///
    /// Ignored in the gate on purpose: it needs the network and downloads 28 MB.
    /// The run that answered R1's review executed it and the output is in
    /// `docs/evidence/2026-12-11/verify-the-model-checksum/R1.md`.
    #[test]
    #[ignore = "downloads 28 MB from api.github.com; run explicitly for R1's evidence"]
    fn voices_asset_url_answers_with_the_file_through_the_app_client() {
        let row = any_entry("kokoro-voices").expect("the voices row is in the catalogue");
        let response = download_request(row.url)
            .call()
            .expect("the release-asset URL answers a request that names a User-Agent");
        assert_eq!(response.status(), 200, "the asset endpoint serves the file");
        let served_length: u64 = response
            .headers()
            .get("Content-Length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok())
            .expect("the storage host states the file's length");
        let mut reader = response.into_body().into_reader();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut read: u64 = 0;
        let mut hasher = Sha256::new();
        loop {
            let n = reader.read(&mut buffer).expect("the body reads");
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            read += n as u64;
        }
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        println!("kokoro-voices: {read} bytes, sha256 {digest}");
        assert_eq!(
            served_length, row.size_bytes,
            "the served length and the row's size_bytes disagree"
        );
        assert_eq!(read, row.size_bytes, "the whole file arrived");
        assert_eq!(
            digest, row.sha256,
            "the bytes the asset id serves are not the ones the row publishes"
        );
    }
}
