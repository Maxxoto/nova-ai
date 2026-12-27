//! TTS playback (RFC-0014 §4.2): Kokoro is the only engine. The system-voice
//! engine — macOS `say`, its voice list and its own rate semantics — is gone,
//! so there is one voice vocabulary, one rate and one interruption path.

use serde::{Deserialize, Serialize};

#[tauri::command]
pub fn tts_save_rate(app: tauri::AppHandle, rate: f64) -> Result<(), String> {
    if !rate.is_finite() || !(0.5..=2.0).contains(&rate) {
        return Err(format!("speaking rate out of range: {rate}"));
    }
    crate::settings::update(&app, |settings| settings.tts.rate = rate)
}

/// Writes `tts.backend` and moves the already-loaded engine to it, so the
/// device is reversible without a rebuild or a restart (RFC-0014 §4.5, §5).
///
/// The engine moves first and the file is written afterwards, with the backend
/// the engine actually landed on: a `metal` reload that fails speaks on the CPU
/// and records `cpu`, instead of returning an error with a profile that names a
/// device the process is not on (PR #108 review, findings 3 and 4).
///
/// The profile is read once to resolve the request, and the write is an
/// [`crate::settings::update`] that re-reads it under the profile write lock
/// and records only the fields the move landed on. A rebuild is seconds long,
/// so writing back the copy read before it would overwrite a voice or a rate
/// saved while it ran, and a read taken before another write landed would do
/// the same (PR #118 review, finding 1; PR #120 review, finding 3).
///
/// The whole body runs under [`crate::tts_backend::rebuild_gate`], so a switch
/// sent while this one is loading waits instead of building a session
/// underneath it.
#[tauri::command]
pub async fn tts_save_backend(app: tauri::AppHandle, backend: String) -> Result<(), String> {
    if !matches!(backend.as_str(), "metal" | "cpu") {
        return Err(format!("unknown backend: {backend}"));
    }
    let _rebuilding = crate::tts_backend::rebuild_gate().await;
    let requested =
        crate::tts_backend::resolve(&backend, &crate::settings::load(&app).tts.flash_attn);
    let (decision, provider) = match KOKORO.get() {
        Some(engine) => {
            // A session rebuild is a blocking load — 2.7 s for CoreML on the
            // machine `tts_bench` measured — so it runs off the async worker
            // rather than stalling it, the way synthesis already does.
            tauri::async_runtime::spawn_blocking(move || {
                // The policy is part of the session a rebuild creates, and ONNX
                // Runtime reads it while it builds one: applying it here is what
                // keeps a device move from inheriting a value a half-applied
                // switch left in the environment (PR #118 review, finding 6).
                crate::tts_backend::apply_flash_policy(requested.flash);
                crate::tts_backend::settle_after_move(requested, |device| {
                    engine.reload_on_device(device)
                })
                .map(|landed| (landed, engine.backend().provider))
            })
            .await
            .map_err(|e| format!("tts backend switch task: {e}"))??
        }
        // Nothing is loaded yet, so there is no engine to move: the choice is
        // recorded and the first load reads it, which is the path that already
        // logs the line and already falls back to the CPU.
        None => (requested, String::new()),
    };

    crate::settings::update(&app, |settings| decision.record(&mut settings.tts))?;

    if !provider.is_empty() {
        eprintln!("{}", decision.line(&provider));
        if let Ok(mut slot) = LOADED_PROVIDER.lock() {
            *slot = Some(provider);
        }
    }
    Ok(())
}

/// Writes `tts.flash_attn` and rebuilds the session it is read into, so the
/// switch is reversible without a rebuild or a restart (RFC-0014 §4.5, §5).
///
/// `ORT_DISABLE_FLASH_ATTENTION` is process-global and read while a session is
/// built (RFC-0014 §6), so the policy is set first and the engine is then
/// reloaded on the device it is already on; the file is written afterwards with
/// what the engine landed on, the rule `tts_save_backend` follows.
///
/// A switch that no device accepts is undone before the error comes back: the
/// profile still records the old policy, so the process has to go back to it
/// rather than leaving the new one sticky for every later rebuild (PR #118
/// review, finding 5). The write happens on a profile read *after* the rebuild,
/// so it cannot overwrite a setting saved while the session was loading
/// (finding 1).
///
/// The body runs under [`crate::tts_backend::rebuild_gate`], the same queue the
/// device switch takes: `tts_save_backend` builds its session under this
/// profile's policy, so the two cannot load at once.
#[tauri::command]
pub async fn tts_save_flash_attn(
    app: tauri::AppHandle,
    flash_attn: String,
) -> Result<(), String> {
    if !matches!(flash_attn.as_str(), "on" | "off") {
        return Err(format!("unknown flash attention setting: {flash_attn}"));
    }
    let _rebuilding = crate::tts_backend::rebuild_gate().await;
    let profile = crate::settings::load(&app);
    let recorded = crate::tts_backend::resolve_flash_attn(&profile.tts.flash_attn);
    let decision = crate::tts_backend::resolve(&profile.tts.backend, &flash_attn);
    match KOKORO.get() {
        Some(engine) => {
            let (landed, provider) = tauri::async_runtime::spawn_blocking(move || {
                crate::tts_backend::settle_flash_switch(decision, recorded, |device| {
                    engine.reload_on_device(device)
                })
                .map(|landed| (landed, engine.backend().provider))
            })
            .await
            .map_err(|e| format!("tts flash attention switch task: {e}"))??;
            crate::settings::update(&app, |settings| landed.record(&mut settings.tts))?;
            eprintln!("{}", landed.line(&provider));
            if let Ok(mut slot) = LOADED_PROVIDER.lock() {
                *slot = Some(provider);
            }
        }
        None => {
            crate::settings::update(&app, |settings| decision.record(&mut settings.tts))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn tts_save_voice(app: tauri::AppHandle, voice: String) -> Result<(), String> {
    crate::settings::update(&app, |settings| settings.tts.voice = voice)
}

/// Writes `tts.language` and resets the voice to that language's default
/// (RFC-0014 §5, §4.6). A language row that left the old voice selected would
/// keep a voice the new group does not offer, so the two move together.
#[tauri::command]
pub fn tts_save_language(app: tauri::AppHandle, language: String) -> Result<(), String> {
    let language = crate::tts_voice::TtsLanguage::from_setting(&language);
    crate::settings::update(&app, |settings| {
        settings.tts.language = language.name().to_string();
        settings.tts.voice = crate::tts_voice::default_voice(language).to_string();
    })
}

/// The voice a language speaks when the profile stores an empty `tts.voice`.
/// Settings asks the shell instead of assuming the catalogue's first entry, so
/// the picker and the engine cannot disagree about what is speaking (PR #233
/// review, finding 3).
#[tauri::command]
pub fn tts_default_voice(language: String) -> String {
    let language = crate::tts_voice::TtsLanguage::from_setting(&language);
    crate::tts_voice::default_voice(language).to_string()
}

/// Whether `text` carries a CJK character — Han, Hiragana, Katakana, Hangul or
/// the CJK compatibility block — which an English voice phonemizes as English.
fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF
                | 0xF900..=0xFAFF | 0x20000..=0x2FA1F
        )
    })
}

static KOKORO: tokio::sync::OnceCell<kokoro_micro::TtsEngine> = tokio::sync::OnceCell::const_new();

/// The provider the load line named (RFC-0014 §5). Read back before/after each
/// synthesis so a demotion the engine performs on its own is reported once,
/// instead of leaving the load line claiming a device the session left.
static LOADED_PROVIDER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The sink of the speech that is playing. Dropping it closes its stream, and
/// that is what silences playback — with one engine there is one interruption
/// path, not a child process on one branch and a sink on the other.
static SPEAK: std::sync::Mutex<Option<rodio::MixerDeviceSink>> = std::sync::Mutex::new(None);
static SPEAK_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Cuts any current speech by dropping the Kokoro sink.
pub fn stop_speaking() {
    SPEAK_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let taken = SPEAK.lock().map(|mut slot| slot.take()).ok().flatten();
    drop(taken);
}

/// Speaks a completed answer when read-aloud is on (AC-06: Esc/hide stops it).
pub fn speak_answer(app: &tauri::AppHandle, text: &str) {
    let settings = crate::settings::load(app);
    if !settings.read_aloud || text.trim().is_empty() {
        return;
    }
    speak_text(app, text);
}

/// Speaks `text` with the configured engine, rate and voice; any current
/// speech is cut first. Shared by the read-aloud setting and the panel's
/// manual Read aloud button.
pub fn speak_text(app: &tauri::AppHandle, text: &str) {
    let settings = crate::settings::load(app);
    let voice = settings.tts.voice.clone();
    let rate = settings.tts.rate;
    let language = crate::tts_voice::TtsLanguage::from_setting(&settings.tts.language);
    // R7 (RFC-0014 §4.6): with only English voices enabled, Chinese text is
    // phonemized as English — the engine takes the phoneme language from the
    // voice. Say it once per answer instead of leaving a mangled read-aloud to
    // be reported as a bug in the engine.
    if language == crate::tts_voice::TtsLanguage::En && has_cjk(text) {
        eprintln!("ruoxi: tts reading CJK text with an English voice (no zh voice is enabled)");
    }
    let app = app.clone();
    let phrase = text.to_string();
    stop_speaking();
    let generation = SPEAK_GEN.load(std::sync::atomic::Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        let engine = match kokoro_engine(&app).await {
            Ok(engine) => engine,
            // No second engine to fall back to: the model row already says the
            // voice is not installed, so say which failure silenced the answer.
            Err(e) => {
                eprintln!("ruoxi: read-aloud failed: {e}");
                return;
            }
        };
        let voice = if voice.is_empty() {
            crate::tts_voice::default_voice(language).to_string()
        } else {
            voice
        };
        let speed = rate as f32;
        let spoken = tokio::task::spawn_blocking(move || {
            speak_kokoro_chunked(engine, &phrase, &voice, speed, generation)
        })
        .await
        .unwrap_or_else(|e| Err(format!("tts task: {e}")));
        if let Err(e) = spoken {
            eprintln!("ruoxi: read-aloud playback failed: {e}");
        }
    });
}

#[tauri::command]
pub fn tts_speak_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("nothing to read".to_string());
    }
    speak_text(&app, &text);
    Ok(())
}

#[tauri::command]
pub fn tts_stop() {
    stop_speaking();
}

/// The sentence Settings prints when the voice assets cannot be used, and the
/// one a damaged file gets too (R4 `verify-the-model-checksum`): the person is
/// told what they can act on — Settings → Voice output — while the log carries
/// the diagnosis that sentence leaves out.
const KOKORO_MISSING: &str = "Kokoro not downloaded — Settings → Voice output";

/// The model and voicepack files this profile speaks from, or why it cannot.
/// Shared by the engine load and the graph census, so the settings row and the
/// session describe the same artifact.
fn kokoro_paths(app: &tauri::AppHandle) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let settings = crate::settings::load(app);
    let dir = crate::models::models_dir(app)?;
    resolve_kokoro_paths_in(
        &dir,
        &settings.tts.model,
        &crate::models::verified_file_sha256,
        &|line| eprintln!("ruoxi: {line}"),
    )
}

/// The same resolution, with the two effects a test cannot reach injected: the
/// hash of a file and the line a refusal leaves in the log. `kokoro_paths`
/// passes the real ones, so the rule a synthesis session runs is the rule this
/// tests.
///
/// Existence is not the last word (R4 `verify-the-model-checksum`, RFC-0004
/// §4.3 "checksum-verified on load"): each of the two files the session opens
/// must hash to the digest its catalogue row publishes, because a file cut
/// short by a full disk, left half-written by a killed process, or dropped into
/// `models/` by hand through §4.3's import path passes `is_file()` and is handed
/// to `TtsEngine::with_paths`, where the only symptom is a voice that fails to
/// load or speaks another model's weights.
///
/// It is a pure function beside the path it guards, the way
/// `voice::resolve_model_path_in` is (R4): the test needs no app handle and no
/// 325 MB download, which is why the rule can be pinned at all.
pub(crate) fn resolve_kokoro_paths_in(
    models_dir: &std::path::Path,
    model_setting: &str,
    digest_of: &dyn Fn(&std::path::Path) -> Result<String, String>,
    log: &dyn Fn(&str),
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let model_id = if model_setting.is_empty() {
        crate::models::KOKORO_DEFAULT_ID
    } else {
        model_setting
    };
    let model = crate::models::any_entry(model_id)
        .filter(|m| m.kind == crate::models::ModelKind::TtsModel)
        .ok_or_else(|| format!("unknown kokoro model: {model_id}"))?;
    let voices = crate::models::any_entry(crate::models::KOKORO_VOICES_ID)
        .ok_or("kokoro voicepacks missing from catalog")?;

    let mut resolved = Vec::with_capacity(2);
    for entry in [model, voices] {
        let path = models_dir.join(entry.file);
        if !path.is_file() {
            return Err(KOKORO_MISSING.to_string());
        }
        match digest_of(&path) {
            Ok(actual) if actual == entry.sha256 => resolved.push(path),
            Ok(actual) => {
                log(&crate::voice::model_digest_refusal(
                    &format!("{} ({})", entry.id, entry.file),
                    entry.sha256,
                    &actual,
                ));
                return Err(KOKORO_MISSING.to_string());
            }
            // A file that cannot be read to hash it is refused like a
            // mismatch: nothing unchecked reaches the engine, and the log says
            // which of the two happened.
            Err(e) => {
                log(&format!(
                    "{} ({}) could not be read to verify it ({e}) — the engine stays closed",
                    entry.id, entry.file
                ));
                return Err(KOKORO_MISSING.to_string());
            }
        }
    }
    let voices_path = resolved.pop().expect("the voicepack is the second file");
    let model_path = resolved.pop().expect("the model is the first file");
    Ok((model_path, voices_path))
}

/// Loads (and caches) the Kokoro engine from the app-data models. Present
/// files mean its own downloader never runs — ours owns the artifacts.
///
/// The whole body runs under [`crate::tts_backend::rebuild_gate`], the queue the
/// two switch commands take: the first load is a session built under the same
/// process-global policy, so it is the third rebuild and not a path beside them.
/// The gate is taken before the profile is read, not after, so a switch that
/// landed while this call was queued is what this session is built under
/// (PR #118 review, finding 1).
async fn kokoro_engine(app: &tauri::AppHandle) -> Result<&'static kokoro_micro::TtsEngine, String> {
    let _rebuilding = crate::tts_backend::rebuild_gate().await;
    let settings = crate::settings::load(app);
    let (model_path, voices_path) = kokoro_paths(app)?;
    // R3 (kokoro-one-voice): the device is a setting, resolved here and asked
    // for by name. `metal` requests CoreML explicitly rather than leaving the
    // choice to the engine's `auto`, which this crate resolves to the CPU.
    // R4 travels with it: the fused-attention policy is part of the same
    // decision, and it has to be set before a session exists.
    let decision = crate::tts_backend::resolve(&settings.tts.backend, &settings.tts.flash_attn);
    let started = std::time::Instant::now();
    let engine = KOKORO
        .get_or_try_init(|| async {
            let model = model_path.to_str().unwrap_or_default();
            let voices = voices_path.to_str().unwrap_or_default();
            // R4: ONNX Runtime reads this while it builds a session, so it is
            // set under the engine lock before this process's first one. Every
            // later rebuild applies its own policy in the command that triggers
            // it, because this closure runs once per process (PR #118 review,
            // finding 9).
            crate::tts_backend::apply_flash_policy(decision.flash);
            let (engine, landed) =
                match kokoro_micro::TtsEngine::on_device(model, voices, decision.device()).await {
                    Ok(engine) => (engine, decision),
                    Err(e) => {
                        // A GPU asked for by name fails loudly, which is what
                        // makes `backend=metal` mean something. It must not
                        // cost the answer its voice: say why, then load the
                        // CPU path and let the line name what actually ran.
                        let landed = decision.landed(Some(e.clone()));
                        if landed.backend == decision.backend {
                            return Err(e);
                        }
                        eprintln!("ruoxi: tts device: {e}");
                        let engine =
                            kokoro_micro::TtsEngine::on_device(model, voices, landed.device())
                                .await?;
                        (engine, landed)
                    }
                };
            let provider = engine.backend().provider;
            eprintln!("{}", landed.line(&provider));
            // R4: the switch is only as real as the graph it runs on. The count
            // is the model's, not the setting's, so the line is said once per
            // process — here, where the graph is read — and the save commands
            // say their own line after the rebuild they trigger (PR #118 review,
            // finding 9). Streaming the graph is a blocking read of the whole
            // file, so it runs off the async worker like the load beside it
            // (finding 8).
            let census_path = model_path.clone();
            match tauri::async_runtime::spawn_blocking(move || {
                crate::tts_flash::fused_attention_nodes(&census_path)
            })
            .await
            {
                Ok(Ok(nodes)) => {
                    if let Some(line) = crate::tts_flash::not_used(nodes) {
                        eprintln!("ruoxi: tts {line}");
                    }
                    remember_fused(&model_path, nodes);
                }
                Ok(Err(e)) => eprintln!("ruoxi: tts model graph: {e}"),
                Err(e) => eprintln!("ruoxi: tts model graph: census task failed: {e}"),
            }
            if let Ok(mut slot) = LOADED_PROVIDER.lock() {
                *slot = Some(provider);
            }
            Ok(engine)
        })
        .await;
    if started.elapsed().as_millis() > 0 {
        eprintln!(
            "ruoxi: tts engine {} in {} ms",
            if engine.is_ok() { "ready" } else { "failed" },
            started.elapsed().as_millis()
        );
    }
    engine
}

/// Reports the engine's provider moving off the GPU, once per transition
/// (R3: "a GPU that fails mid-inference shall fall back to the CPU and say
/// so"). The vendored engine rebuilds the session on the CPU and re-speaks the
/// failed sentence inside `synthesize_with_options`; this reads that state
/// back, so the next bug report carries a cause.
fn report_backend(engine: &kokoro_micro::TtsEngine) {
    let now = engine.backend().provider;
    let mut slot = match LOADED_PROVIDER.lock() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    let was = slot.clone().unwrap_or_else(|| now.clone());
    if let Some(line) = crate::tts_backend::demotion_line(&was, &now) {
        eprintln!("{line}");
    }
    *slot = Some(now);
}

/// The fused-attention census of the model that is loaded (R7's Settings row
/// reads it). The count is a property of the artifact, so it is remembered
/// beside the provider line instead of streaming 325 MB every time the row
/// mounts; the model file it was counted from is half the key, so selecting a
/// different model cannot read a stale number.
static LOADED_FUSED: std::sync::Mutex<Option<(String, usize)>> = std::sync::Mutex::new(None);

fn remember_fused(path: &std::path::Path, nodes: usize) {
    let key = path.to_string_lossy().to_string();
    match LOADED_FUSED.lock() {
        Ok(mut slot) => *slot = Some((key, nodes)),
        Err(poisoned) => *poisoned.into_inner() = Some((key, nodes)),
    }
}

fn cached_fused(path: &std::path::Path) -> Option<usize> {
    let key = path.to_string_lossy();
    let read = |slot: &Option<(String, usize)>| {
        slot.as_ref()
            .filter(|(counted, _)| counted == &key)
            .map(|(_, nodes)| *nodes)
    };
    match LOADED_FUSED.lock() {
        Ok(slot) => read(&slot),
        Err(poisoned) => read(&poisoned.into_inner()),
    }
}

/// What `tts.flash_attn` can act on in the loaded model (R4's requirement, the
/// row R7 shows): the fused-node count and, when it is zero, the sentence that
/// says the switch is not used by this model instead of selling a speedup.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsFlash {
    pub nodes: usize,
    pub not_used: Option<String>,
}

#[tauri::command]
pub async fn tts_flash(app: tauri::AppHandle) -> Result<TtsFlash, String> {
    // The pair is resolved together because the session opens both, so the
    // voicepack is verified with the model even though the census reads only
    // the model's graph (R4).
    let (model_path, _voices_path) = kokoro_paths(&app)?;
    let nodes = match cached_fused(&model_path) {
        Some(nodes) => nodes,
        None => {
            let census_path = model_path.clone();
            let nodes = tauri::async_runtime::spawn_blocking(move || {
                crate::tts_flash::fused_attention_nodes(&census_path)
            })
            .await
            .map_err(|e| format!("tts graph task: {e}"))?
            .map_err(|e| format!("tts model graph: {e}"))?;
            remember_fused(&model_path, nodes);
            nodes
        }
    };
    Ok(TtsFlash {
        nodes,
        not_used: crate::tts_flash::not_used(nodes),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KokoroVoice {    pub id: String,
    pub label: String,
    pub description: String,
    pub group: String,
}

/// The voice list the picker draws (R7, RFC-0014 §4.6): the ten-voice
/// catalogue intersected with the pack's own ids, so an entry the download lost
/// cannot become a dead option and a pack voice the catalogue does not name
/// cannot appear.
#[tauri::command]
pub async fn tts_kokoro_voices(app: tauri::AppHandle) -> Result<Vec<KokoroVoice>, String> {
    let engine_voices = kokoro_engine(&app).await?.voices();
    Ok(crate::tts_voice::catalogue(&engine_voices)
        .into_iter()
        .map(|voice| KokoroVoice {
            id: voice.id.to_string(),
            label: voice.name.to_string(),
            description: voice.description.to_string(),
            group: voice.group.label().to_string(),
        })
        .collect())
}

#[tauri::command]
pub fn tts_download_kokoro(app: tauri::AppHandle) -> Result<String, String> {
    crate::models::stt_download(app.clone(), crate::models::KOKORO_DEFAULT_ID.to_string())?;
    crate::models::stt_download(app, crate::models::KOKORO_VOICES_ID.to_string())?;
    Ok(crate::models::KOKORO_DEFAULT_ID.to_string())
}

/// Total download size of the Kokoro bundle (default model + voicepacks) —
/// the install-state rows read this instead of guessing which catalog
/// entries the download covers.
#[tauri::command]
pub fn tts_bundle_bytes() -> u64 {
    [crate::models::KOKORO_DEFAULT_ID, crate::models::KOKORO_VOICES_ID]
        .iter()
        .filter_map(|id| crate::models::any_entry(id))
        .map(|model| model.size_bytes)
        .sum()
}

#[tauri::command]
pub async fn tts_synthesize(
    app: tauri::AppHandle,
    text: String,
    voice: String,
) -> Result<(), String> {
    let engine = kokoro_engine(&app).await?;
    stop_speaking();
    let phrase = if text.trim().is_empty() {
        "Hello from Ruo.".to_string()
    } else {
        text.trim().to_string()
    };
    let speed = crate::settings::load(&app).tts.rate as f32;
    let generation = SPEAK_GEN.load(std::sync::atomic::Ordering::SeqCst);
    tokio::task::spawn_blocking(move || {
        if let Err(e) = speak_kokoro_chunked(engine, &phrase, &voice, speed, generation) {
            eprintln!("ruoxi: playback failed: {e}");
        }
    });
    Ok(())
}

/// Splits text into speakable sentences, keeping the delimiter. CJK and
/// Latin terminators both count; runs of whitespace collapse.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        current.push(ch);
        if matches!(ch, '.' | '!' | '?' | ';' | '。' | '！' | '？' | '；' | '\n') {
            if !current.trim().is_empty() {
                sentences.push(current.trim().to_string());
            }
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        sentences.push(current.trim().to_string());
    }
    sentences
}

/// Synthesizes sentence-by-sentence and streams into one sink: first audio
/// starts after the first chunk instead of the whole answer. `generation`
/// bails mid-stream when the user cuts speech (AC-06).
fn speak_kokoro_chunked(
    engine: &'static kokoro_micro::TtsEngine,
    text: &str,
    voice: &str,
    speed: f32,
    generation: u64,
) -> Result<(), String> {
    use rodio::{buffer::SamplesBuffer, DeviceSinkBuilder, Player};
    let sink = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("audio device: {e}"))?;
    let player = Player::connect_new(&sink.mixer());
    if let Ok(mut slot) = SPEAK.lock() {
        *slot = Some(sink);
    }
    let channels = std::num::NonZeroU16::new(1).expect("nonzero channels");
    let rate = std::num::NonZeroU32::new(24_000).expect("nonzero rate");

    let sentences = split_sentences(text);
    let started = std::time::Instant::now();
    let mut first_audio_logged = false;
    for sentence in &sentences {
        if SPEAK_GEN.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return Ok(());
        }
        let chunk_t0 = std::time::Instant::now();
        let synthesized = engine.synthesize_with_options(
            sentence,
            Some(voice),
            speed,
            1.0,
            None,
        );
        // The engine demotes itself to the CPU when a GPU inference fails and
        // re-speaks the sentence there; this is where that stops being silent.
        report_backend(engine);
        let samples = match synthesized {
            Ok(samples) if !samples.is_empty() => samples,
            _ => continue,
        };
        if !first_audio_logged {
            first_audio_logged = true;
            eprintln!(
                "ruoxi: tts first audio after {} ms ({} sentences queued)",
                started.elapsed().as_millis(),
                sentences.len()
            );
        }
        eprintln!(
            "ruoxi: tts synth: {} chars in {} ms ({:.1}s audio)",
            sentence.chars().count(),
            chunk_t0.elapsed().as_millis(),
            samples.len() as f64 / 24_000.0
        );
        player.append(SamplesBuffer::new(channels, rate, samples));
    }
    player.detach();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The queue both write findings on `a9b48cd` rest on is one line per call
    /// site, and deleting it leaves every runtime test green: the two commands
    /// need a live Tauri app and a loaded engine, and the load path needs a
    /// 325 MB model, so nothing in this suite would notice the gate had stopped
    /// being taken. It is pinned where it lives instead — the same way
    /// `the_changed_vendor_file_carries_the_changed_file_notice` pins the
    /// vendored notice — so a refactor that drops it fails here rather than in
    /// a reviewer's head (PR #118 review, findings 1 and 3).
    #[test]
    fn every_session_load_and_rebuild_takes_the_gate_before_it_reads_the_profile() {
        let source = include_str!("tts.rs");
        let gate = "crate::tts_backend::rebuild_gate().await";
        for (who, opens_at, closes_at, first_read) in [
            (
                "tts_save_backend",
                "pub async fn tts_save_backend",
                "pub async fn tts_save_flash_attn",
                "crate::settings::load(&app)",
            ),
            (
                "tts_save_flash_attn",
                "pub async fn tts_save_flash_attn",
                "pub fn tts_save_voice",
                "crate::settings::load(&app)",
            ),
            (
                "kokoro_engine",
                "async fn kokoro_engine",
                "fn report_backend",
                "crate::settings::load(app)",
            ),
        ] {
            let start = source
                .find(opens_at)
                .unwrap_or_else(|| panic!("{who} is not in this file any more"));
            let body = &source[start..];
            let end = body
                .find(closes_at)
                .unwrap_or_else(|| panic!("the body of {who} has no end marker"));
            let body = &body[..end];
            let gate_at = body
                .find(gate)
                .unwrap_or_else(|| panic!("{who} does not take the rebuild gate"));
            let read_at = body
                .find(first_read)
                .unwrap_or_else(|| panic!("{who} no longer reads the profile"));
            assert!(
                gate_at < read_at,
                "{who} reads the profile before it takes the gate, so a switch that landed \
                 while it was queued would be resolved against a stale policy"
            );
        }
    }

    /// R4 (`verify-the-model-checksum`): a Kokoro model or voicepack that
    /// exists but is not the bytes its row publishes is refused before the
    /// engine is opened, the refusal names the damaged row and logs the digest
    /// its row publishes beside the one on disk, and the person sees the
    /// sentence Settings already prints instead of a voice that speaks someone
    /// else's model or fails to load.
    ///
    /// The fixture is a pair of files at the catalogue's own names holding
    /// bytes that are not the rows' — the case `is_file()` cannot see: a
    /// transfer cut short by a full disk, a process killed before the rename,
    /// or a same-length impostor from a mirror all pass an existence check and
    /// are handed to `TtsEngine::with_paths`. Each half is damaged in turn, so
    /// neither the model row nor the voicepack row can be the one that is
    /// silently unchecked.
    #[test]
    fn a_corrupted_voice_model_refuses_before_the_engine_opens() {
        use std::cell::RefCell;

        let model_row = crate::models::any_entry(crate::models::KOKORO_DEFAULT_ID)
            .expect("the default kokoro model is in the catalogue");
        let voices_row = crate::models::any_entry(crate::models::KOKORO_VOICES_ID)
            .expect("the kokoro voicepacks are in the catalogue");

        let dir = tempfile::tempdir().expect("a temp models directory");
        let model_path = dir.path().join(model_row.file);
        let voices_path = dir.path().join(voices_row.file);
        std::fs::write(&model_path, b"onnx: the head of a model, and not the rest of it")
            .expect("write a model file whose bytes are not its row's");
        std::fs::write(&voices_path, b"voices: a pack that is not the row's bytes")
            .expect("write a voicepack whose bytes are not its row's");

        // The control: the same two files are accepted when each is the digest
        // its row publishes, so a rule that refuses everything cannot pass.
        let accepted = resolve_kokoro_paths_in(dir.path(), "", &|path| catalogue_digest(path), &|_| {})
            .expect("a pair whose digests are the rows' resolves");
        assert_eq!(accepted, (model_path.clone(), voices_path.clone()));

        for damaged in [model_row, voices_row] {
            let lines: RefCell<Vec<String>> = RefCell::new(Vec::new());
            let damaged_file = damaged.file;
            // Every row's published digest except the damaged row's, which is
            // hashed from the bytes on disk with the function production uses,
            // so the healthy half is not what refuses this fixture.
            let digest_of = |path: &std::path::Path| -> Result<String, String> {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if name == damaged_file {
                    crate::models::file_sha256(path)
                } else {
                    catalogue_digest(path)
                }
            };

            let refused = resolve_kokoro_paths_in(dir.path(), "", &digest_of, &|line| {
                lines.borrow_mut().push(line.to_string())
            })
            .expect_err("a file that is not the row's bytes is refused before the engine opens");

            assert_eq!(
                refused, "Kokoro not downloaded — Settings → Voice output",
                "the person sees the sentence Settings prints, not an engine error"
            );
            let arrived = crate::models::file_sha256(&dir.path().join(damaged.file))
                .expect("hash what is on disk");
            assert_ne!(
                arrived, damaged.sha256,
                "the fixture's digest must not be the one the row publishes"
            );
            let logged = lines.borrow();
            let line = logged
                .iter()
                .find(|line| line.contains(damaged.sha256))
                .unwrap_or_else(|| {
                    panic!(
                        "the refusal logs the digest {} publishes, so the cause is diagnosable: {logged:?}",
                        damaged.id
                    )
                });
            assert!(
                line.contains(&arrived),
                "the same line names the digest on disk, expected beside actual: {line}"
            );
            assert!(
                line.contains(damaged.id),
                "the line names the damaged row, so the log says which artifact to replace: {line}"
            );
        }

        // The rule is only worth its name if the engine is opened after it: the
        // load path resolves the pair first and hands the result to
        // `TtsEngine::on_device`, so an `Err` above is a session that is not
        // built rather than one that is built and complained about afterwards.
        let source = include_str!("tts.rs");
        let start = source
            .find("async fn kokoro_engine")
            .expect("kokoro_engine is still the load path");
        let body = &source[start..];
        let body = &body[..body
            .find("fn report_backend")
            .expect("the body of kokoro_engine has no end marker")];
        let resolved_at = body
            .find("kokoro_paths(app)?")
            .expect("kokoro_engine resolves its files through kokoro_paths");
        let engine_at = body
            .find("TtsEngine::on_device")
            .expect("kokoro_engine no longer opens the engine");
        assert!(
            resolved_at < engine_at,
            "kokoro_engine opens the engine before it verifies the files"
        );
    }

    /// The digest a row publishes for the file it names — a placeholder for the
    /// 28–325 MB download the catalogue describes, so a resolution test is
    /// about *which* files are accepted, not about the bytes.
    fn catalogue_digest(path: &std::path::Path) -> Result<String, String> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        crate::models::CATALOG
            .iter()
            .chain(crate::models::TTS_CATALOG.iter())
            .find(|row| row.file == name)
            .map(|row| row.sha256.to_string())
            .ok_or_else(|| format!("no row names {name}"))
    }

    #[test]
    fn sentences_split_on_latin_and_cjk_terminators() {
        let parts = split_sentences("Hello there. How are you? Great!\nSecond line; done");
        assert_eq!(
            parts,
            vec![
                "Hello there.",
                "How are you?",
                "Great!",
                "Second line;",
                "done"
            ]
        );
    }

    #[test]
    fn cjk_sentences_split_and_empties_drop() {
        let parts = split_sentences("你好。我是若曦！  \n很好；");
        assert_eq!(parts, vec!["你好。", "我是若曦！", "很好；"]);
    }

    /// R7: the sentence the log carries when an English voice reads CJK text.
    /// It has to fire for the scripts the app can answer in and not for an
    /// English answer with an em dash in it.
    #[test]
    fn cjk_text_is_named_and_english_text_is_not() {
        for text in ["你好。", "我是若曦！", "こんにちは", "안녕하세요", "你好，hello"] {
            assert!(has_cjk(text), "{text:?} is CJK");
        }
        for text in [
            "Hello — this is a normal answer.",
            "naïve café résumé",
            "",
            "1234 ± 5",
        ] {
            assert!(!has_cjk(text), "{text:?} is not CJK");
        }
    }
}
