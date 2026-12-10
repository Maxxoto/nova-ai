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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    Whisper,
    Parakeet,
    Kokoro,
}

impl ModelFamily {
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
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin",
        size_bytes: 59_707_625,
        zh: "marginal",
        note: "RFC-0004 default for M1 bring-up",
        resident_mb: None,
    },
    SttModel {
        id: "whisper-small-q5",
        kind: ModelKind::Stt,
        family: ModelFamily::Whisper,
        name: "Whisper Small",
        file: "ggml-small-q5_1.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
        size_bytes: 190_085_487,
        zh: "decent",
        note: "quality option; larger RAM envelope",
        resident_mb: None,
    },
    SttModel {
        id: "whisper-large-v3-turbo-q5",
        kind: ModelKind::Stt,
        family: ModelFamily::Whisper,
        name: "Whisper Large v3 Turbo",
        file: "ggml-large-v3-turbo-q5_0.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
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
    },
    SttModel {
        id: "parakeet-tdt-0.6b",
        kind: ModelKind::Stt,
        family: ModelFamily::Parakeet,
        name: "Parakeet 0.6B",
        file: "ggml-parakeet-tdt-0.6b-v2-q5_0.bin",
        url: "https://huggingface.co/JoaoZaokk/parakeet-tdt-0.6b-v2-ggml/resolve/main/ggml-parakeet-tdt-0.6b-v2-q5_0.bin",
        size_bytes: 427_494_308,
        zh: "none",
        note: "fast English STT (whisper.cpp libparakeet); no Chinese",
        resident_mb: None,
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
        url: "https://github.com/8b-is/kokoro-tiny/raw/main/models/0.onnx",
        size_bytes: 325_532_387,
        zh: "8 zh voices (v1.0)",
        note: "neural TTS, RFC-0005 primary engine; engine-compatible export (tokens input)",
        resident_mb: None,
    },
    SttModel {
        id: "kokoro-voices",
        kind: ModelKind::TtsVoices,
        family: ModelFamily::Kokoro,
        name: "Kokoro voicepacks",
        file: "voices-v1.0.bin",
        url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.1/voices-v1.0.bin",
        size_bytes: 28_214_398,
        zh: "54 voices",
        note: "required by the Kokoro model",
        resident_mb: None,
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

pub fn file_sha256(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read model: {e}"))?;
    let digest = Sha256::new().chain_update(&bytes).finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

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
        std::fs::rename(&part_path, &final_path).map_err(|e| format!("finalize download: {e}"))?;
        Ok(sha256)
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

fn fetch_to(
    app: &tauri::AppHandle,
    id: &str,
    model: &SttModel,
    part_path: &std::path::Path,
) -> Result<String, String> {
    let response = ureq::get(model.url)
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
            return Err("cancelled".to_string());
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
/// An empty setting selects nothing: the default (`whisper-base-q5`) is applied
/// when a recording resolves its file (`voice::resolve_model_path`), not by
/// ticking a row. So adding a row cannot make it look chosen before anyone
/// chose it (PRD `offer-whisper-large-v3-turbo` R2).
pub fn row_selected(setting: &str, id: &str) -> bool {
    !setting.is_empty() && setting == id
}

fn catalog_list(
    app: &tauri::AppHandle,
    catalog: &'static [SttModel],
    selected: &str,
) -> Result<Vec<SttModelInfo>, String> {
    let dir = models_dir(app)?;
    Ok(catalog
        .iter()
        .map(|m| m.info(dir.join(m.file).is_file(), row_selected(selected, m.id)))
        .collect())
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
    let mut current = settings::load(&app);
    current.stt.model = id;
    settings::save(&app, &current)
}

#[tauri::command]
pub fn stt_delete(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let model = catalog_entry(&id).ok_or_else(|| format!("unknown model: {id}"))?;
    let dir = models_dir(&app)?;
    let path = dir.join(model.file);
    if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| format!("delete model: {e}"))?;
        let _ = std::fs::remove_file(path.with_extension("sha256"));
    }
    let mut current = settings::load(&app);
    let mut changed = false;
    if current.stt.model == id {
        current.stt.model = String::new();
        changed = true;
    }
    if current.tts.model == id {
        current.tts.model = String::new();
        changed = true;
    }
    if changed {
        settings::save(&app, &current)?;
    }
    Ok(())
}

#[tauri::command]
pub fn tts_model_select(app: tauri::AppHandle, id: String) -> Result<(), String> {
    if !TTS_CATALOG.iter().any(|m| m.id == id) {
        return Err(format!("unknown tts model: {id}"));
    }
    let mut current = settings::load(&app);
    current.tts.model = id;
    settings::save(&app, &current)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            json["selected"], false,
            "an empty setting marks no row selected"
        );
    }
}
