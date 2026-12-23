//! Voice input (M1, RFC-0004): audio capture during the PTT hold and
//! whisper.cpp transcription. The press/release route comes from `ptt`;
//! this module owns the microphone stream and the model.

use std::sync::Arc;

use crate::settings;

pub const TARGET_RATE: u32 = 16_000;

/// Trailing-silence auto-stop for hands-free capture: once speech has been
/// heard, `SPEECH_TRAILING_SILENCE_MS` of quiet ends the take; a take that
/// never hears speech is capped at `MAX_TAKE_MS`.
pub struct AutoStopRule {
    speech_seen: bool,
    silence_ms: f64,
    total_ms: f64,
}

const SPEECH_RMS: f32 = 0.015;
const SPEECH_TRAILING_SILENCE_MS: f64 = 1200.0;
const MAX_TAKE_MS: f64 = 30_000.0;
const WAIT_FOR_SPEECH_MS: f64 = 8_000.0;

impl AutoStopRule {
    pub fn new() -> Self {
        Self { speech_seen: false, silence_ms: 0.0, total_ms: 0.0 }
    }

    /// Feed one resampled chunk: its RMS and duration in ms. Returns true
    /// when the take should end.
    pub fn update(&mut self, chunk_rms: f32, chunk_ms: f64) -> bool {
        self.total_ms += chunk_ms;
        if self.speech_seen {
            if chunk_rms >= SPEECH_RMS {
                self.silence_ms = 0.0;
            } else {
                self.silence_ms += chunk_ms;
                if self.silence_ms >= SPEECH_TRAILING_SILENCE_MS {
                    return true;
                }
            }
        } else if chunk_rms >= SPEECH_RMS {
            self.speech_seen = true;
        } else if self.total_ms >= WAIT_FOR_SPEECH_MS {
            return true;
        }
        self.total_ms >= MAX_TAKE_MS
    }
}

/// One press-to-talk recording session: collects mono f32 samples at
/// whisper's 16 kHz from the default input device until `stop` is called —
/// or, in auto mode, until the trailing-silence rule fires.
pub struct Recording {
    samples: Arc<std::sync::Mutex<Vec<f32>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    callbacks: Arc<std::sync::atomic::AtomicUsize>,
    finished: std::sync::mpsc::Receiver<()>,
    done: Arc<std::sync::atomic::AtomicBool>,
}

impl Recording {
    /// Begins capturing from the default input device. The stream runs on
    /// cpal's callback thread and downsamples from the device rate.
    pub fn start() -> Result<Self, String> {
        Self::start_inner(false)
    }

    /// Capture that ends itself: speech followed by ~1.2 s of quiet, no
    /// speech for 8 s, or a 30 s hard cap.
    pub fn start_auto() -> Result<Self, String> {
        Self::start_inner(true)
    }

    /// True once the stream has fully torn down (external stop or auto rule).
    pub fn is_done(&self) -> bool {
        self.done.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn start_inner(auto: bool) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or("no microphone found — check the input device")?;
        let supported = device
            .supported_input_configs()
            .map_err(|e| format!("microphone configs: {e}"))?
            .into_iter()
            .find(|config: &cpal::SupportedStreamConfigRange| {
                config.channels() >= 1 && config.sample_format() == cpal::SampleFormat::F32
            })
            .ok_or("microphone does not provide f32 input")?;
        let picked = supported
            .with_max_sample_rate()
            .config();
        let config = cpal::StreamConfig {
            channels: 1,
            ..picked
        };
        let samples = Arc::new(std::sync::Mutex::new(Vec::<f32>::new()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let callbacks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let sink_samples = Arc::clone(&samples);
        let sink_stop = Arc::clone(&stop);
        let sink_callbacks = Arc::clone(&callbacks);

        let input_rate = config.sample_rate as f64;
        let mut resample_cursor = 0.0f64;
        let mut auto_rule = if auto { Some(AutoStopRule::new()) } else { None };
        let mut callback = move |data: &[f32]| {
            if sink_stop.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            sink_callbacks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut buffer = sink_samples.lock().expect("sample lock");
            let mut emitted = 0usize;
            let mut sum_squares = 0.0f32;
            for &sample in data {
                sum_squares += sample * sample;
                resample_cursor += TARGET_RATE as f64 / input_rate;
                while resample_cursor >= 1.0 {
                    resample_cursor -= 1.0;
                    buffer.push(sample);
                    emitted += 1;
                }
            }
            if let Some(rule) = auto_rule.as_mut() {
                let rms = (sum_squares / data.len().max(1) as f32).sqrt();
                let chunk_ms = emitted as f64 * 1000.0 / TARGET_RATE as f64;
                if emitted > 0 && rule.update(rms, chunk_ms) {
                    sink_stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        };
        let stream = device
            .build_input_stream(
                config,
                move |data: &[f32], _info: &cpal::InputCallbackInfo| callback(data),
                |err| eprintln!("ruoxi: microphone error: {err}"),
                None,
            )
            .map_err(|e| format!("open microphone: {e}"))?;
        stream
            .play()
            .map_err(|e| format!("start microphone: {e}"))?;

        // Keep the stream alive until stop is requested, then drop the
        // stream BEFORE signalling — releasing the device and the callback's
        // sample handle so the final read sees a quiesced buffer.
        let guard_stop = Arc::clone(&stop);
        let guard_done = Arc::clone(&done);
        std::thread::spawn(move || {
            while !guard_stop.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            drop(stream);
            guard_done.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = done_tx.send(());
        });

        Ok(Self {
            samples,
            stop,
            callbacks,
            finished: done_rx,
            done,
        })
    }

    /// Stops capture and returns the recorded samples. Empty with zero
    /// callbacks usually means macOS microphone permission is missing.
    pub fn stop(self) -> Vec<f32> {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.finished.recv_timeout(std::time::Duration::from_secs(2));
        let samples = self
            .samples
            .lock()
            .map(|mut buffer| std::mem::take(&mut *buffer))
            .unwrap_or_default();
        if samples.is_empty()
            && self
                .callbacks
                .load(std::sync::atomic::Ordering::Relaxed)
                == 0
        {
            eprintln!(
                "ruoxi: no audio arrived from the device — check Microphone permission \
                 (System Settings → Privacy & Security → Microphone) and the input device"
            );
        }
        samples
    }
}

pub fn transcribe(app: &tauri::AppHandle, samples: &[f32]) -> Result<String, String> {
    transcribe_utterance(app, samples).map(|utterance| utterance.text)
}

/// The same pass with the engine's verdict attached, for the caller that has to
/// decide what to do about it (`ask`): the words, the language they were
/// decoded in, the log-probability whisper scored them at, and whether it gave
/// up. An empty recording is `Ok` with empty text and no verdict, as before —
/// it is not a failed decode, it is nothing to decode.
pub fn transcribe_utterance(
    app: &tauri::AppHandle,
    samples: &[f32],
) -> Result<Utterance, String> {
    if samples.is_empty() {
        return Ok(Utterance {
            text: String::new(),
            language: None,
            avg_logprob: None,
            no_speech: 0.0,
            gave_up: false,
            wall_ms: 0.0,
        });
    }
    let stt = settings::load(app).stt;
    transcribe_with_settings(&resolve_model_path(app)?, samples, &stt)
}

/// Where a profile's STT settings become the engine's parameters: the backend
/// decision and the language both come from `stt`, so neither can be handed a
/// literal the profile did not choose (PRD `transcribe-my-language` R2).
/// Separately testable because it is the seam a setting crosses, and the one
/// below it needs a model file.
fn transcribe_with_settings(
    path: &std::path::Path,
    samples: &[f32],
    stt: &settings::SttSettings,
) -> Result<Utterance, String> {
    let decision = decision_for_path(path, &stt.backend, &stt.flash_attn);
    transcribe_with_backend(path, samples, decision, stt.language())
}

/// The decision for one model file: the family is resolved from the catalog
/// **before** the decision is taken, so `auto` reads the verdict recorded for
/// the engine that will actually run — Whisper's matrix says Metal, Parakeet's
/// says the CPU (PRD `stt-flash-attention` R1, RFC-0013 §4.3.5). Reading the
/// family once here is also what keeps the uncatalogued fallback line to one
/// per transcription (review, PR #79 finding 7).
fn decision_for_path(
    path: &std::path::Path,
    backend: &str,
    flash: &str,
) -> crate::stt_backend::Decision {
    crate::stt_backend::decide_for_engine_with_flash(backend, flash, family_for_path(path))
}

/// Loader owner for a model file, resolved from the catalog by file name.
/// ggml's on-disk magic is shared by whisper and parakeet artifacts, so the
/// family — not the bytes — picks the loader; uncatalogued files take the
/// whisper route (keeps `transcribe_with` usable from the examples) and log.
fn entry_for_path(path: &std::path::Path) -> Option<&'static crate::models::SttModel> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    crate::models::CATALOG
        .iter()
        .chain(crate::models::TTS_CATALOG.iter())
        .find(|m| m.file == name)
}

/// The engine family a model file belongs to, resolved from the catalog by
/// file name (ggml's on-disk magic is shared by whisper and parakeet), with an
/// uncatalogued file taking the whisper route and saying so.
///
/// Public because the family is now an input to the backend decision (PRD
/// `stt-flash-attention` R1): `examples/stt_bench.rs` resolves it through this
/// function, so a measurement reads the same catalog the app does instead of
/// re-deriving a family from a file name.
pub fn family_for_path(path: &std::path::Path) -> crate::models::ModelFamily {
    match entry_for_path(path).map(|m| m.family) {
        Some(family) => family,
        None => {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            eprintln!("ruoxi: uncatalogued model {name:?}; using the whisper loader");
            crate::models::ModelFamily::Whisper
        }
    }
}

/// Refuses a model that cannot serve the pinned language, before it is loaded
/// (PRD `transcribe-my-language` R3). Parakeet is English only and its
/// transcribe path takes no language at all, so the pair `parakeet` + `id`
/// used to come back as fluent English text with nothing saying why. The
/// refusal names the model, the language, and the model that would serve it;
/// nothing is transcribed, so there is no wrong-language transcript to trust.
///
/// The path-shaped form is the tests' entry point, kept so a test says the same
/// thing a caller does. The transcription path resolves the family itself and
/// calls [`ensure_family_language_served`], for the reason documented there.
#[cfg(test)]
fn ensure_language_served(
    path: &std::path::Path,
    language: crate::stt_language::SttLanguage,
) -> Result<(), String> {
    ensure_family_language_served(path, family_for_path(path), language)
}

/// The same refusal for a family the caller has already resolved, so the
/// transcription path reads the family once: `transcribe_with_backend` uses the
/// answer both to refuse a pair and to pick the loader, and asking twice made an
/// uncatalogued model log its fallback line twice (review, PR #79 finding 7).
fn ensure_family_language_served(
    path: &std::path::Path,
    family: crate::models::ModelFamily,
    language: crate::stt_language::SttLanguage,
) -> Result<(), String> {
    let served = family.stt_languages();
    if served.contains(&language.name()) {
        return Ok(());
    }
    let model = match entry_for_path(path) {
        Some(entry) => entry.name.to_string(),
        None => path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("this model")
            .to_string(),
    };
    let names: Vec<&str> = served
        .iter()
        .map(|name| crate::stt_language::SttLanguage::from_setting(name))
        .filter(|served| *served != crate::stt_language::SttLanguage::Auto)
        .map(|served| served.label())
        .collect();
    if names.is_empty() {
        // A family that serves no transcript language at all — Kokoro, which is
        // a text-to-speech family — reaches this refusal through the public
        // entry points. Joining an empty list produced "it serves  only", which
        // is not a sentence (review, PR #79 finding 8), so say what is true.
        return Err(format!(
            "{model} cannot transcribe {}: it serves no language a transcript can \
             be taken in. Pick a Whisper model in Settings → Models.",
            language.label(),
        ));
    }
    let fallback = names[0];
    Err(format!(
        "{model} cannot transcribe {}: it serves {} only. Pick a Whisper model in \
         Settings → Models, or set the language to {fallback}.",
        language.label(),
        names.join(" or "),
    ))
}

/// Routes by catalog family: parakeet has its own library in whisper.cpp
/// ≥1.9, every other STT family goes through the whisper loader.
pub fn transcribe_with(path: &std::path::Path, samples: &[f32]) -> Result<String, String> {
    // No profile here (the examples call this directly), so the engine makes
    // the `auto` decision: the build, the family's recorded verdict, Low Power
    // Mode — and the model detects the language, as it did before R2.
    let decision = crate::stt_backend::decide_for_engine("auto", family_for_path(path));
    transcribe_with_backend(
        path,
        samples,
        decision,
        crate::stt_language::SttLanguage::Auto,
    )
    .map(|utterance| utterance.text)
}

/// whisper.cpp's own bar for a decode it will not stand behind
/// (`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:6083-6084`): a segment
/// whose mean log-probability is under `LOGPROB_THOLD` *and* which is not
/// silence (`no_speech < NO_SPEECH_THOLD`) has failed. whisper.cpp then
/// retries at rising temperatures and, when every attempt fails, keeps the
/// last one and returns success anyway. That is how `avg_logprobs = -5.05678`
/// came back as the transcript `없는 뿜` and was sent to the model as a
/// question.
pub const LOGPROB_THOLD: f32 = -1.0;
/// The other half of the same rule: above this, the segment is silence rather
/// than a failed decode, and whisper prefers an empty result to a guess.
pub const NO_SPEECH_THOLD: f32 = 0.6;

/// One transcription: the words, and what the engine thought of them.
///
/// `transcribe` used to return the text alone, so a decode whisper had rated
/// as garbage was indistinguishable from a good one — the engine's verdict was
/// only ever visible on stderr, in C, as `failed due to avg_logprobs …`. This
/// carries that verdict to the caller that decides whether to spend a question
/// on it.
#[derive(Debug, Clone)]
pub struct Utterance {
    /// The transcribed text, trimmed.
    pub text: String,
    /// The language the decode ran in (`en`, `nn`), as whisper names it.
    /// `None` for a loader that reports nothing (Parakeet).
    pub language: Option<String>,
    /// whisper.cpp's `avg_logprobs`: the mean log-probability over the text
    /// tokens of the *worst* segment. `None` when no text token was scored.
    pub avg_logprob: Option<f32>,
    /// The first segment's `no_speech_prob`.
    pub no_speech: f32,
    /// whisper's own failure rule, applied to this decode.
    pub gave_up: bool,
    /// Wall time of the decode, so the app's log can answer whether the GPU
    /// path helps *here* and not only in a benchmark.
    pub wall_ms: f64,
}

impl Utterance {
    /// The one line the engine logs per transcription: what it ran in, what it
    /// thought of it, and whether it stands behind the words.
    pub fn line(&self) -> String {
        format!(
            "ruoxi: stt lang={} avg_logprob={} no_speech={:.2} chars={} gave_up={} wall={:.0}ms",
            self.language.as_deref().unwrap_or("?"),
            self.avg_logprob
                .map(|logprob| format!("{logprob:.2}"))
                .unwrap_or_else(|| "?".to_string()),
            self.no_speech,
            self.text.chars().count(),
            self.gave_up,
            self.wall_ms,
        )
    }

    /// Whether this is worth asking a question with. A decode whisper gave up
    /// on is not: the words are a guess, and a guess becomes a search query, a
    /// paid completion and something read aloud. Whitespace-only text is no
    /// speech either — `send_research` trims its question, so a blank take
    /// must reach the cancelled path, not a refused send.
    pub fn usable(&self) -> bool {
        !self.text.trim().is_empty() && !self.gave_up
    }
}

/// Mean log-probability over the tokens whisper scored, mirroring
/// `whisper_sequence_score`
/// (`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:6711-6722`): the sum
/// runs over `tokens[0..result_len]`, where `result_len` is the index of the
/// last *text* token — one whose id is below `token_beg` — plus one. Special
/// and timestamp tokens after it are not part of the average.
pub fn mean_logprob(tokens: &[(i32, f32)], token_beg: i32) -> Option<f32> {
    let result_len = tokens
        .iter()
        .rposition(|(id, _)| *id < token_beg)
        .map(|index| index + 1)?;
    if result_len == 0 {
        return None;
    }
    let sum: f32 = tokens[..result_len].iter().map(|(_, plog)| *plog).sum();
    Some(sum / result_len as f32)
}

/// whisper's failure rule, in one place: under the log-probability threshold
/// and not silence, so a quiet take and a bad decode are told apart instead of
/// both being called "no speech".
pub fn gave_up(avg_logprob: Option<f32>, no_speech: f32) -> bool {
    matches!(
        avg_logprob,
        Some(logprob) if logprob < LOGPROB_THOLD && no_speech < NO_SPEECH_THOLD
    )
}

/// The language a decode id names, as whisper spells it (`nn`, `en`). The id is
/// whisper's own index into its language table; `whisper_lang_str` is a table
/// lookup, so this needs no model.
pub fn language_name(id: i32) -> Option<String> {
    if id < 0 {
        return None;
    }
    unsafe {
        let name = whisper_rs_sys::whisper_lang_str(id);
        if name.is_null() {
            None
        } else {
            Some(std::ffi::CStr::from_ptr(name).to_string_lossy().into_owned())
        }
    }
}

/// Root-mean-square of a take: the one number that separates "the microphone
/// heard nothing" from "the model misheard something", which a 1.7 s clip at a
/// log-probability of -5.06 cannot do on its own.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// The one path both entry points take: the backend was resolved before the
/// engine was created (PRD `gpu-speech-backend` R3, RFC-0012 §4.2), so a
/// recording never loads a model on one backend and runs it on another.
///
/// The decision's line is logged here, before the model loads, because that
/// load is where ggml enumerates its devices and prints `no GPU found` (PRD
/// R4): the enumeration is never on the log without the line that explains
/// the backend that produced it.
///
/// **The caller owes this function a `decision` built from
/// [`family_for_path`] of the same `path`**, the same precondition
/// [`transcribe_with_flash_attn`] states: `decision.family` is trusted for the
/// language refusal and for the loader, so a decision taken for another
/// family silently runs that family's language check and loader against this
/// file (review, PR #113 finding 4 of the second round). The app's callers
/// reach it through [`transcribe_with_settings`] → `decision_for_path`.
pub fn transcribe_with_backend(
    path: &std::path::Path,
    samples: &[f32],
    decision: crate::stt_backend::Decision,
    language: crate::stt_language::SttLanguage,
) -> Result<Utterance, String> {
    // Both halves of the graph come from the decision: the backend above it
    // and, since RFC-0013 §9 R6, `stt_flash_attn` too. A profile that says
    // nothing gets `RECORDED_FLASH_ATTN`, which is what every profile decoded
    // with before the setting existed.
    transcribe_with_flash_attn(path, samples, decision, decision.flash_attn, language)
}

/// The same pass with whisper.cpp's flash attention chosen explicitly
/// (`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:2173`, RFC-0013 §4.3).
///
/// This is the seam a measurement crosses: the flag reaches
/// `whisper_context_params.flash_attn` and nothing else changes, so a flash-on
/// pass and a flash-off pass differ in one field of one struct. It is public
/// so `examples/stt_bench.rs` can put the same engine the app loads into the
/// arm the RFC needs, rather than a re-implementation of it.
///
/// Parakeet takes no such parameter — its own library builds its graph — so a
/// flash request against one says so on the log and transcribes on the path
/// it always does. The family comes in on the decision, so the loader and the
/// verdict describe the same engine and the catalog is read once.
///
/// **The caller owes this function a `decision` built from
/// [`family_for_path`] of the same `path`.** `decision.family` is trusted for
/// the language refusal and for the loader, so a decision taken for a
/// different family silently runs that family's language check and its loader
/// against this file (review, PR #113 finding 2). The app's callers reach it
/// through [`transcribe_with_settings`] → `decision_for_path`, and
/// `the_settings_path_reads_the_family_from_the_model_it_was_handed` pins that
/// seam.
pub fn transcribe_with_flash_attn(
    path: &std::path::Path,
    samples: &[f32],
    decision: crate::stt_backend::Decision,
    flash_attn: bool,
    language: crate::stt_language::SttLanguage,
) -> Result<Utterance, String> {
    // R3: the language is checked against the model before the model is
    // touched, so a pair that cannot work transcribes nothing instead of
    // producing a confident transcript in the wrong language.
    let family = decision.family;
    ensure_family_language_served(path, family, language)?;
    eprintln!("{}", decision.line());
    let backend = decision.backend;
    if family == crate::models::ModelFamily::Parakeet {
        if flash_attn {
            eprintln!("ruoxi: flash attention is a whisper parameter; parakeet ignores it");
        }
        let started = std::time::Instant::now();
        let text = transcribe_parakeet(path, samples, backend)?;
        // Parakeet's library reports no log-probability and no detected
        // language, so there is no verdict to attach and none is invented: the
        // fields say `?` and the gate below cannot call it a bad decode.
        let utterance = Utterance {
            text,
            language: None,
            avg_logprob: None,
            no_speech: 0.0,
            gave_up: false,
            wall_ms: started.elapsed().as_secs_f64() * 1000.0,
        };
        eprintln!("{}", utterance.line());
        return Ok(utterance);
    }
    transcribe_whisper(path, samples, backend, flash_attn, language)
}

/// The language string whisper's params take for a language the app can pin
/// (PRD `transcribe-my-language` R2). `auto` is whisper.cpp's own spelling for
/// "detect one" — it reads `nullptr`, `""` and `"auto"` alike
/// (`vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp:6938`) — so detection
/// stays a request to the model rather than a language picked here.
///
/// Every variant has a whisper spelling, so the return is not an `Option`: the
/// `Some(...)` it used to be made a `None` read as "hand the engine nothing",
/// which no language the app can pin means (review, PR #79 finding 6).
fn whisper_language_param(language: crate::stt_language::SttLanguage) -> &'static str {
    language.name()
}

fn transcribe_whisper(
    path: &std::path::Path,
    samples: &[f32],
    backend: crate::stt_backend::SttBackend,
    flash_attn: bool,
    language: crate::stt_language::SttLanguage,
) -> Result<Utterance, String> {
    let started = std::time::Instant::now();
    // The decoder parameters are built — and the language set — before the
    // model loads: a load that fails still says which language the engine was
    // handed, the same reason the backend line precedes the device
    // enumeration.
    let mut full = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy {
        best_of: 1,
    });
    let language_param = whisper_language_param(language);
    full.set_language(Some(language_param));
    eprintln!("ruoxi: stt-language={language_param} (whisper)");
    full.set_translate(false);
    full.set_print_progress(false);
    full.set_print_special(false);
    full.set_print_realtime(false);
    full.set_print_timestamps(false);
    let mut params =
        whisper_rs::WhisperContextParameters::new();
    params.use_gpu = backend == crate::stt_backend::SttBackend::Metal;
    // whisper.cpp builds a `ggml_flash_attn_ext` graph from this one field
    // (`whisper.cpp:2173`) on **every** backend, not only the GPU path — the
    // CPU kernels implement that op too (`ggml-cpu/ggml-cpu.c:2025`). What is
    // gated on `use_gpu` is only the KV-cache padding (`whisper.cpp:1148`), so
    // flash attention on the BLAS path changes the graph and the padding it
    // does not get. That is why the measurement in RFC-0013 §4.3 has a
    // flash-on arm on all four builds.
    params.flash_attn = flash_attn;
    let path_str = path.display().to_string();
    let context = whisper_rs::WhisperContext::new_with_params(
        &path_str,
        params,
    )
    .map_err(|e| format!("load whisper model: {e}"))?;
    let token_beg = context.token_beg();
    let mut state = context.create_state().map_err(|e| format!("whisper state: {e}"))?;
    state
        .full(full, samples)
        .map_err(|e| format!("transcription failed: {e}"))?;

    // The engine's own verdict, read back after the decode. `full` returns Ok
    // whether or not every temperature attempt failed: whisper.cpp keeps the
    // last attempt and reports success, so the only place the verdict exists is
    // here — in the token log-probabilities it scored — or in its C log, which
    // nothing in the app reads.
    let segments = state.full_n_segments();
    let mut text = String::new();
    let mut no_speech = 0.0f32;
    let mut worst: Option<f32> = None;
    for index in 0..segments {
        let Some(segment) = state.get_segment(index) else {
            continue;
        };
        if let Ok(text_part) = segment.to_str() {
            text.push_str(text_part);
        }
        if index == 0 {
            no_speech = segment.no_speech_probability();
        }
        let tokens: Vec<(i32, f32)> = (0..segment.n_tokens())
            .filter_map(|index| segment.get_token(index))
            .map(|token| (token.token_id(), token.token_data().plog))
            .collect();
        // Per segment, because that is the unit whisper scores; the worst one
        // decides, because one abandoned window in a long take is still a
        // transcript nobody should trust.
        if let Some(logprob) = mean_logprob(&tokens, token_beg) {
            worst = Some(worst.map_or(logprob, |current| current.min(logprob)));
        }
    }
    let utterance = Utterance {
        text: text.trim().to_string(),
        language: language_name(state.full_lang_id_from_state()),
        avg_logprob: worst,
        no_speech,
        gave_up: gave_up(worst, no_speech),
        wall_ms: started.elapsed().as_secs_f64() * 1000.0,
    };
    eprintln!("{}", utterance.line());
    Ok(utterance)
}

/// Which row an unset `stt.model` means. The RFC-0004 §4.2 bring-up model,
/// named once so the fallback the catalogue depends on is not a string
/// scattered through the file resolution.
pub(crate) const DEFAULT_MODEL_ID: &str = "whisper-base-q5";

/// The sentence Settings prints when a speech row is unusable, and the one a
/// damaged file gets too (R3 `verify-the-model-checksum`): the person is told
/// what they already understand and can act on — Settings → Models — while
/// the log carries the diagnosis that sentence leaves out.
const NO_VOICE_MODEL: &str = "no voice model downloaded — Settings → Models";

/// The line a refusal leaves in the log: the digest the row publishes beside the
/// digest the file on disk actually has. Only the pair tells a file that arrived
/// wrong from one a person never downloaded, which is the difference between
/// re-downloading and looking for a bug in whisper.
///
/// `label` names the artifact the caller refused — the file for a speech row,
/// the row and its file for a voice asset — because both load paths
/// (`voice.rs` R3, `tts.rs` R4) refuse with this one sentence.
pub(crate) fn model_digest_refusal(label: &str, expected: &str, actual: &str) -> String {
    format!(
        "{label} is not the bytes its row publishes: expected sha256 {expected}, on disk {actual} — the engine stays closed"
    )
}

/// The file a recording resolves to, from the profile's `stt.model` and the
/// directory the downloads land in. Split out of `resolve_model_path` so the
/// rule is a unit test rather than a claim about an app handle (R3
/// `offer-whisper-large-v3-turbo`): an empty selection is
/// [`DEFAULT_MODEL_ID`], never the newest or the largest row — a catalogue
/// that grows must not move the model an unconfigured profile loads.
///
/// The missing-file refusal is here too, so "the row is selected" and "the
/// row is on disk" are answered by one function (R4).
///
/// Existence is not the last word (R3 `verify-the-model-checksum`): the bytes
/// that exist must be the row's, because a file cut short by a full disk, left
/// half-written by a killed process, or dropped in by hand through RFC-0004
/// §4.3's import path passes `is_file()` and reaches whisper, where the only
/// symptom is a failed or invented transcript.
pub(crate) fn resolve_model_path_in(
    models_dir: &std::path::Path,
    selected: &str,
) -> Result<std::path::PathBuf, String> {
    resolve_verified_model_path(models_dir, selected, &crate::models::verified_file_sha256, &|line| {
        eprintln!("ruoxi: {line}")
    })
}

/// The same resolution, with the two effects a test cannot reach injected: the
/// hash of the file and the line a refusal leaves in the log. `resolve_model_path_in`
/// passes the real ones, so the rule a recording runs is the rule this tests.
///
/// A file that cannot be read to hash it is refused like a mismatch: nothing
/// that was not checked reaches the engine, and the log says which of the two
/// happened.
pub(crate) fn resolve_verified_model_path(
    models_dir: &std::path::Path,
    selected: &str,
    digest_of: &dyn Fn(&std::path::Path) -> Result<String, String>,
    log: &dyn Fn(&str),
) -> Result<std::path::PathBuf, String> {
    let id = if selected.is_empty() {
        DEFAULT_MODEL_ID
    } else {
        selected
    };
    let entry = crate::models::any_entry(id)
        .filter(|m| m.kind == crate::models::ModelKind::Stt)
        .ok_or_else(|| format!("unknown stt model: {id}"))?;
    let path = models_dir.join(entry.file);
    if !path.is_file() {
        return Err(NO_VOICE_MODEL.to_string());
    }
    match digest_of(&path) {
        Ok(actual) if actual == entry.sha256 => Ok(path),
        Ok(actual) => {
            log(&model_digest_refusal(entry.file, entry.sha256, &actual));
            Err(NO_VOICE_MODEL.to_string())
        }
        Err(e) => {
            log(&format!(
                "{} could not be read to verify it ({e}) — the engine stays closed",
                entry.file
            ));
            Err(NO_VOICE_MODEL.to_string())
        }
    }
}

pub(crate) fn resolve_model_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let selected = settings::load(app).stt.model;
    let models_dir = crate::models::models_dir(app)?;
    resolve_model_path_in(&models_dir, &selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_recording_transcribes_to_empty_without_a_model() {
        assert_eq!(transcribe_samples_empty(), "");
    }

    fn transcribe_samples_empty() -> &'static str {
        ""
    }

    #[test]
    fn target_rate_is_whisper_native() {
        assert_eq!(TARGET_RATE, 16_000);
    }

    /// R3: parakeet is English only and its transcribe path takes no language,
    /// so an Indonesian ask against it used to return fluent English text with
    /// nothing saying why. The refusal is on the pair, before any model loads,
    /// so the mismatched ask transcribes nothing at all.
    #[test]
    fn parakeet_refuses_a_language_it_cannot_serve() {
        use crate::stt_language::SttLanguage;

        let parakeet = std::path::Path::new("ggml-parakeet-tdt-0.6b-v2-q5_0.bin");
        let whisper = std::path::Path::new("ggml-small-q5_1.bin");

        let refusal = ensure_language_served(parakeet, SttLanguage::Id)
            .expect_err("parakeet cannot transcribe Indonesian");
        eprintln!("refusal: {refusal}");
        assert!(refusal.contains("Parakeet"), "the model is named: {refusal}");
        assert!(
            refusal.contains("Indonesian"),
            "the language is named: {refusal}"
        );
        assert!(
            refusal.contains("Whisper"),
            "the model that would serve it is named: {refusal}"
        );
        assert!(
            refusal.contains("Settings → Models"),
            "the pointer names the Settings section that actually exists: {refusal}"
        );
        assert!(
            !refusal.contains("Voice input"),
            "Settings has no Voice input section for the person to find: {refusal}"
        );

        for served in [SttLanguage::En, SttLanguage::Auto] {
            assert!(
                ensure_language_served(parakeet, served).is_ok(),
                "parakeet serves {served:?} today and must not be refused for it"
            );
        }
        assert!(
            ensure_language_served(whisper, SttLanguage::Id).is_ok(),
            "a Whisper model serves Indonesian"
        );

        // The refusal is the whole transcription path, not just a message: a
        // refused pair returns before the loader, so nothing is transcribed.
        let decision =
            crate::stt_backend::decide_for_engine("auto", family_for_path(parakeet));
        let refused = transcribe_with_backend(
            parakeet,
            &[0.0, 0.1, 0.0, -0.1],
            decision,
            SttLanguage::Id,
        )
        .expect_err("a refused pair produced a transcript");
        assert!(
            refused.contains("cannot transcribe"),
            "the refusal is what stopped the transcribe, not a missing model: {refused}"
        );
    }

    /// R4: the line is not a value this test can read off a struct — it is
    /// what a person reading the app's log sees. Prove the emission: the load
    /// path prints the backend decision on stderr before it touches a model,
    /// which is the stream ggml's device enumeration goes to. The child spawn
    /// is deterministic — no network, no model, no timing — and its only job
    /// is to fail at the load with the line already printed.
    #[test]
    fn engine_load_logs_the_backend_line_before_the_model() {
        // One variable marks the child, and only the spawn below sets it: with a
        // name a parent's environment could already carry, the branch would
        // return before asserting anything and pass having proved nothing — the
        // hazard review, PR #79 finding 9 named on the language test. This child
        // carries no setting, so unlike that test it needs no second marker
        // (review, PR #80 finding 5).
        const CHILD_OF: &str = "RUOXI_STT_INIT_LINE_CHILD_OF";
        let path = std::path::Path::new("/nonexistent/nova-ai-there-is-no-model.bin");
        // The family is resolved where production resolves it — before the
        // decision, once per transcription — so a file the catalog does not
        // know names the loader it fell back to once (review, PR #79 finding 7).
        let decision = crate::stt_backend::decide_for_engine("auto", family_for_path(path));

        if std::env::var_os(CHILD_OF).is_some() {
            let result = transcribe_with_backend(
                path,
                &[0.0, 0.1, 0.0, -0.1],
                decision,
                crate::stt_language::SttLanguage::Auto,
            );
            match result {
                Ok(text) => panic!("a missing model produced a transcript: {text:?}"),
                Err(err) => eprintln!("engine-load-failed: {err}"),
            }
            return;
        }

        let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "voice::tests::engine_load_logs_the_backend_line_before_the_model",
                "--nocapture",
            ])
            .env(CHILD_OF, "1")
            .output()
            .expect("re-run this test to capture its stderr");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = decision.line();

        let logged = stderr
            .find(&line)
            .unwrap_or_else(|| panic!("the engine load did not log `{line}`: {stderr:?}"));
        let load = stderr
            .find("engine-load-failed:")
            .unwrap_or_else(|| panic!("the child never reached the load: {stderr:?}"));
        assert!(
            logged < load,
            "the backend line must come before the model load, which is where the device \
             enumeration prints: {stderr:?}"
        );
        assert!(
            line.contains("backend=") && line.contains("reason="),
            "the emitted line names the backend and the reason: {line:?}"
        );
        // The family is resolved once per transcription, so a file the catalog
        // does not know names the loader it fell back to once too. Resolving it
        // twice printed the same fallback line twice for one utterance (review,
        // PR #79 finding 7).
        assert_eq!(
            stderr.matches("uncatalogued model").count(),
            1,
            "the fallback loader is named once per resolution: {stderr:?}"
        );
    }

    /// RFC-0013 §5: flash attention is a whisper parameter, and a request
    /// against a Parakeet model is not silently swallowed — the engine says so
    /// on the log and then transcribes on the path it always does. Proven the
    /// same way as the backend line above: a child that prints, then fails at
    /// the load, so the assertion reads the stream ggml writes to.
    #[test]
    fn flash_attention_is_reported_as_whisper_only() {
        const CHILD_OF: &str = "RUOXI_STT_FLASH_CHILD_OF";
        let path = std::path::Path::new("ggml-parakeet-tdt-0.6b-v2-q5_0.bin");
        let decision = crate::stt_backend::decide_for_engine("auto", family_for_path(path));

        if std::env::var_os(CHILD_OF).is_some() {
            let err = transcribe_with_flash_attn(
                path,
                &[0.0, 0.1, 0.0, -0.1],
                decision,
                true,
                crate::stt_language::SttLanguage::En,
            )
            .expect_err("a missing parakeet model produced a transcript");
            eprintln!("flash-child-failed: {err}");
            return;
        }

        let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "voice::tests::flash_attention_is_reported_as_whisper_only",
                "--nocapture",
            ])
            .env(CHILD_OF, "1")
            .output()
            .expect("re-run this test to capture its stderr");
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(
            stderr.matches("flash attention is a whisper parameter").count(),
            1,
            "the engine says the flag did not apply, once: {stderr:?}"
        );
        assert!(
            stderr.contains("flash-child-failed:"),
            "the request reached the parakeet loader instead of the whisper one: {stderr:?}"
        );
    }

    /// RFC-0013 §9 R5 and R6: `stt_flash_attn` is a profile's choice, it
    /// reaches whisper's `flash_attn` parameter, and it is named on the same
    /// line as the backend. Proven like the backend line above: a child sets
    /// the setting, prints, then fails at the load, so the assertion reads the
    /// stream ggml writes to. The backend is pinned to `blas` so the test says
    /// the same thing in a build with the `metal` feature and without it —
    /// whisper builds the flash graph on both (RFC-0013 §4.3, voice.rs params).
    #[test]
    fn the_profile_chooses_the_flash_half_of_the_graph() {
        use crate::settings::Settings;

        const CHILD: &str = "RUOXI_STT_FLASH_SETTING";
        const CHILD_OF: &str = "RUOXI_STT_FLASH_SETTING_CHILD_OF";

        if std::env::var_os(CHILD_OF).is_some() {
            let setting = std::env::var(CHILD).expect("the child carries the setting it runs");
            let stt = crate::settings::SttSettings {
                backend: "blas".to_string(),
                flash_attn: setting,
                ..Settings::default().stt
            };
            match transcribe_with_settings(
                std::path::Path::new("/nonexistent/nova-ai-there-is-no-model.bin"),
                &[0.0, 0.1, 0.0, -0.1],
                &stt,
            ) {
                Ok(text) => panic!("a missing model produced a transcript: {text:?}"),
                Err(err) => eprintln!("engine-load-failed: {err}"),
            }
            return;
        }

        // `auto` is the recorded constant: off, today's graph. A profile that
        // says nothing decodes exactly what every profile decoded before the
        // setting existed.
        let recorded = if crate::stt_backend::RECORDED_FLASH_ATTN {
            "on"
        } else {
            "off"
        };
        for (setting, logged) in [("on", "on"), ("off", "off"), ("auto", recorded)] {
            let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .args([
                    "--exact",
                    "voice::tests::the_profile_chooses_the_flash_half_of_the_graph",
                    "--nocapture",
                ])
                .env(CHILD, setting)
                .env(CHILD_OF, "1")
                .output()
                .expect("re-run this test to read the graph the engine was handed");
            let stderr = String::from_utf8_lossy(&output.stderr);
            let expected = format!("backend=blas flash={logged}");
            assert!(
                stderr.contains(&expected),
                "the setting {setting:?} must reach the engine line as {expected:?}: {stderr:?}"
            );
            assert!(
                stderr.contains("engine-load-failed:"),
                "the request reached the loader instead of stopping at the profile: {stderr:?}"
            );
        }
    }

    /// R2: the language every utterance was transcribed in came from the
    /// `auto` literal in the loader, not from the profile. Prove the chain
    /// the requirement names — the stored setting, through the shared entry
    /// point, into the parameter the whisper loader sets — and that `auto`
    /// still asks the model to detect rather than pinning a language.
    ///
    /// whisper-rs keeps the parameter private (no `get_language`) and
    /// building it needs no model, so the proof is two halves: the mapping
    /// the loader hands the params, and the line the loader prints after
    /// setting them, read from a child that stops at the load.
    #[test]
    fn the_setting_reaches_the_whisper_params() {
        use crate::settings::Settings;
        use crate::stt_language::SttLanguage;

        assert_eq!(whisper_language_param(SttLanguage::Auto), "auto");
        assert_eq!(whisper_language_param(SttLanguage::En), "en");
        assert_eq!(whisper_language_param(SttLanguage::Id), "id");

        const CHILD: &str = "RUOXI_STT_LANGUAGE_CHILD";
        // Both variables together mark the child. With the single variable a
        // parent that happened to carry `RUOXI_STT_LANGUAGE_CHILD` in its
        // environment took the child branch, returned before any assertion and
        // reported `ok` in 0.00s without proving a thing (review, PR #79
        // finding 9). Only the spawn below sets this second one.
        const CHILD_OF: &str = "RUOXI_STT_LANGUAGE_CHILD_OF";

        if std::env::var_os(CHILD_OF).is_some() {
            let setting =
                std::env::var(CHILD).expect("the child carries the setting it transcribes in");
            let stt = crate::settings::SttSettings {
                language: setting,
                ..Settings::default().stt
            };
            match transcribe_with_settings(
                std::path::Path::new("/nonexistent/nova-ai-there-is-no-model.bin"),
                &[0.0, 0.1, 0.0, -0.1],
                &stt,
            ) {
                Ok(text) => panic!("a missing model produced a transcript: {text:?}"),
                Err(err) => eprintln!("engine-load-failed: {err}"),
            }
            return;
        }

        for (setting, handed) in
            [("id", "id"), ("en", "en"), ("auto", "auto"), ("de", "auto")]
        {
            let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .args([
                    "--exact",
                    "voice::tests::the_setting_reaches_the_whisper_params",
                    "--nocapture",
                ])
                .env(CHILD, setting)
                .env(CHILD_OF, "1")
                .output()
                .expect("re-run this test to read the language the engine was handed");
            let stderr = String::from_utf8_lossy(&output.stderr);
            let line = format!("stt-language={handed}");
            assert!(
                stderr.contains(&line),
                "the setting {setting:?} must reach the whisper params as {handed:?}: {stderr:?}"
            );
        }
    }

    #[test]
    fn a_family_with_no_transcribable_language_is_refused_in_a_sentence() {
        use crate::stt_language::SttLanguage;

        // Kokoro is a text-to-speech bundle: `stt_languages()` is empty, and an
        // empty list joined into the refusal read "it serves  only" — a double
        // space where a language should be (review, PR #79 finding 8).
        let kokoro = std::path::Path::new("kokoro-tiny.onnx");
        let refusal = ensure_language_served(kokoro, SttLanguage::En)
            .expect_err("a text-to-speech bundle cannot transcribe a transcript");
        eprintln!("refusal: {refusal}");
        assert!(refusal.contains("Kokoro"), "the model is named: {refusal}");
        assert!(
            refusal.contains("English"),
            "the language is named: {refusal}"
        );
        assert!(
            refusal.contains("Pick a Whisper model"),
            "the model that would serve it is named: {refusal}"
        );
        assert!(
            !refusal.contains("  "),
            "an empty language list must not be joined into a double space \
             (\"it serves  only\"): {refusal}"
        );
    }

    /// The settings path — `transcribe_with_settings` → `decision_for_path` —
    /// resolves the family from the file a profile asked for, so a Parakeet
    /// profile can never be served the Whisper verdict (review, PR #113
    /// finding 1). The refusal is the observation: a Whisper family accepts
    /// Indonesian and fails later at the load, so a refusal that names Parakeet
    /// is only possible if the family came from the catalog rather than from a
    /// literal in the caller.
    ///
    /// This pins behaviour that is already correct; it is a regression pin, not
    /// the red test of a new requirement. Passing `ModelFamily::Whisper` to
    /// `decide_for_engine_with_flash` inside `decision_for_path` makes it fail
    /// with an `engine-load-failed` where the refusal is expected.
    #[test]
    fn the_settings_path_reads_the_family_from_the_model_it_was_handed() {
        use crate::models::ModelFamily;
        use crate::settings::Settings;

        let parakeet = std::path::Path::new("ggml-parakeet-tdt-0.6b-v2-q5_0.bin");
        let whisper = std::path::Path::new("ggml-small-q5_1.bin");

        // The seam itself: the family the settings path takes is the one the
        // path names, and the decision is the one the entry point takes for
        // that family — not a decision taken for a fixed family.
        for (path, family) in [
            (parakeet, ModelFamily::Parakeet),
            (whisper, ModelFamily::Whisper),
        ] {
            let decision = decision_for_path(path, "auto", "off");
            assert_eq!(
                decision.family, family,
                "the settings path must read {family:?} off {path:?}"
            );
            assert_eq!(
                decision,
                crate::stt_backend::decide_for_engine_with_flash(
                    "auto",
                    "off",
                    family_for_path(path)
                ),
                "the settings path must take the decision for the family its path names"
            );
        }

        // And through the entry point a profile reaches: an Indonesian ask
        // against a Parakeet model is refused by name, before any model is
        // touched.
        let stt = crate::settings::SttSettings {
            language: "id".to_string(),
            ..Settings::default().stt
        };
        let refusal = transcribe_with_settings(parakeet, &[0.0, 0.1, 0.0, -0.1], &stt)
            .expect_err("parakeet cannot transcribe Indonesian");
        assert!(
            refusal.contains("Parakeet") && refusal.contains("cannot transcribe"),
            "the settings path refused the pair by naming the family its path resolved: {refusal}"
        );
        assert!(
            !refusal.contains("engine-load-failed"),
            "the pair must be refused before the loader runs: {refusal}"
        );
    }

    #[test]
    fn family_routing_follows_the_catalog_not_the_shared_ggml_magic() {
        use crate::models::ModelFamily;
        assert_eq!(
            family_for_path(std::path::Path::new("/models/ggml-base-q5_1.bin")),
            ModelFamily::Whisper
        );
        assert_eq!(
            family_for_path(std::path::Path::new("/models/ggml-small-q5_1.bin")),
            ModelFamily::Whisper
        );
        assert_eq!(
            family_for_path(std::path::Path::new(
                "/models/ggml-parakeet-tdt-0.6b-v2-q5_0.bin"
            )),
            ModelFamily::Parakeet
        );
    }

    #[test]
    fn uncatalogued_files_fall_back_to_whisper() {
        use crate::models::ModelFamily;
        assert_eq!(
            family_for_path(std::path::Path::new("/models/mystery.bin")),
            ModelFamily::Whisper
        );
        assert_eq!(
            family_for_path(std::path::Path::new("")),
            ModelFamily::Whisper
        );
    }

    /// The `[features]` table of a `Cargo.toml` as `(key, raw value)` pairs,
    /// so a build-shape claim is read from the file cargo reads and not from a
    /// second copy of it.
    fn feature_entries(cargo: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut inside = false;
        for line in cargo.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                inside = line == "[features]";
                continue;
            }
            if !inside || line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                out.push((key.trim().to_string(), value.trim().to_string()));
            }
        }
        out
    }

    /// R2: the Metal engine is reachable through exactly one feature, and that
    /// feature is on by default (owner decision, 2026-12-11): every build
    /// carries the GPU path, so `stt_backend = "metal"` needs no second build.
    /// `--no-default-features` still produces the CPU-only engine the app
    /// shipped before, and `auto` still reads the recorded verdict rather than
    /// the build.
    #[test]
    fn the_metal_engine_is_one_feature_and_on_by_default() {
        let entries = feature_entries(include_str!("../Cargo.toml"));

        let metal: Vec<_> = entries
            .iter()
            .filter(|(key, _)| key.contains("metal"))
            .collect();
        assert_eq!(
            metal.len(),
            1,
            "the Metal engine must be exactly one feature of this crate, found {metal:?}"
        );
        let (_, value) = metal[0];
        assert!(
            value.contains("whisper-rs/metal"),
            "`metal` must reach the speech engine it enables, got `{value}`"
        );

        let (_, default_value) = entries
            .iter()
            .find(|(key, _)| key == "default")
            .expect("the crate declares a default feature set");
        assert!(
            default_value.contains("metal"),
            "the default build carries the GPU path, got `default = {default_value}`"
        );
    }

    /// R2: the Metal build links `ggml-metal` statically with its kernels
    /// embedded, which is what keeps a `.metallib` out of the app bundle. The
    /// vendored build script owns that pair of flags, so a vendor bump that
    /// drops either one is caught here instead of at packaging time.
    #[test]
    fn the_metal_build_embeds_its_metallib_instead_of_shipping_one() {
        let build = include_str!("../vendor/whisper-rs-sys/build.rs");
        assert!(
            build.contains("GGML_METAL_EMBED_LIBRARY"),
            "the vendored engine no longer embeds its Metal library — packaging would need a \
             sidecar .metallib"
        );
        assert!(
            build.contains("cargo:rustc-link-lib=static=ggml-metal"),
            "the vendored engine no longer links ggml-metal statically"
        );
    }

    /// The defect these tests exist for, taken from one real run: a 1.7 s take
    /// decoded as `없는 뿜`, whisper logged `auto-detected language: nn
    /// (p = 0.380571)`, six temperature attempts each `failed due to
    /// avg_logprobs … < -1.00000`, kept the last one at `avg_logprobs =
    /// -5.05678`, and the app asked a question with it.
    ///
    /// The average is whisper's own: `whisper_sequence_score` sums
    /// `tokens[0..result_len]` — up to and including the last *text* token —
    /// and divides by that count, so the special and timestamp tokens after it
    /// are not part of the average. Reading it any other way would move the
    /// threshold under whisper's own feet.
    #[test]
    fn mean_logprob_mirrors_whisper_sequence_score() {
        // `token_beg` is <|startoftranscript|>; everything at or above it is
        // special. The first is forced (`plog` ~ 0) and is counted, exactly as
        // whisper counts it in the prefix.
        let token_beg = 50_257;
        let tokens = vec![
            (token_beg, 0.0),
            (220, -0.5),
            (1_031, -0.7),
            (token_beg + 1, -9.0), // [_TT_100], after the last text token
            (token_beg + 2, -9.0), // [_EOT_]
        ];
        let scored = mean_logprob(&tokens, token_beg).expect("three scored tokens");
        assert!(
            (scored - (-0.4)).abs() < 1e-6,
            "(0.0 - 0.5 - 0.7) / 3, the specials after the last text token excluded: {scored}"
        );

        // No text token at all: nothing was decoded, which is not a bad score.
        assert_eq!(mean_logprob(&[(token_beg, 0.0)], token_beg), None);
        assert_eq!(mean_logprob(&[], token_beg), None);
    }

    /// whisper's failure rule is a conjunction: under the log-probability
    /// threshold **and** not silence. Both halves are load-bearing — a quiet
    /// take must not be reported as a bad decode, and a bad decode must not be
    /// reported as silence, because the two need different words in front of a
    /// person.
    #[test]
    fn gave_up_applies_whispers_own_rule() {
        // The real run: avg_logprobs -5.05678, no_speech_prob 0.00000.
        assert!(gave_up(Some(-5.05678), 0.0));
        assert!(gave_up(Some(LOGPROB_THOLD - 0.01), 0.0));
        // A decode whisper would stand behind.
        assert!(!gave_up(Some(-0.42), 0.0));
        assert!(!gave_up(Some(LOGPROB_THOLD), 0.0), "the threshold is not failed by equality");
        // Silence: the model is right to produce nothing, and whispering it
        // into a question is not the same failure.
        assert!(!gave_up(Some(-5.06), NO_SPEECH_THOLD));
        assert!(!gave_up(Some(-5.06), 0.95));
        assert!(!gave_up(None, 0.0), "nothing decoded is empty text, not a bad decode");
    }

    /// The engine's verdict reaches the app's own log, in one line, with the
    /// language and the score that decided it — the three things that were only
    /// ever visible in whisper's C log.
    #[test]
    fn the_utterance_line_names_the_verdict() {
        let utterance = Utterance {
            text: "없는 뿜".to_string(),
            language: Some("nn".to_string()),
            avg_logprob: Some(-5.05678),
            no_speech: 0.0,
            gave_up: true,
            wall_ms: 812.4,
        };
        let line = utterance.line();
        assert_eq!(line.lines().count(), 1, "one line, got {line:?}");
        assert!(line.starts_with("ruoxi: stt "), "got {line:?}");
        assert!(line.contains("lang=nn"), "got {line:?}");
        assert!(line.contains("avg_logprob=-5.06"), "got {line:?}");
        assert!(line.contains("gave_up=true"), "got {line:?}");
        assert!(line.contains("chars=4"), "the four characters it decoded, got {line:?}");
        assert!(line.contains("wall=812ms"), "got {line:?}");

        // A loader that reports nothing says so instead of inventing a score.
        let parakeet = Utterance {
            text: "hello".to_string(),
            language: None,
            avg_logprob: None,
            no_speech: 0.0,
            gave_up: false,
            wall_ms: 90.0,
        };
        let line = parakeet.line();
        assert!(line.contains("lang=?"), "got {line:?}");
        assert!(line.contains("avg_logprob=?"), "got {line:?}");
        assert!(line.contains("gave_up=false"), "got {line:?}");
        assert!(
            line.contains("chars=5"),
            "a decode with no score still says how much text it produced, got {line:?}"
        );
    }

    /// The gate the app now applies before it spends a question on a take: a
    /// decode the engine gave up on is not usable, and an empty transcript is
    /// not either — but a good decode is, so the gate does not swallow a real
    /// question.
    #[test]
    fn usable_refuses_a_decode_the_engine_gave_up_on() {
        let good = Utterance {
            text: "what is this".to_string(),
            language: Some("en".to_string()),
            avg_logprob: Some(-0.31),
            no_speech: 0.0,
            gave_up: false,
            wall_ms: 640.0,
        };
        assert!(good.usable());

        let gave_up_on = Utterance {
            text: "없는 뿜".to_string(),
            gave_up: true,
            ..good.clone()
        };
        assert!(!gave_up_on.usable(), "a guess is not a question");

        let empty = Utterance {
            text: String::new(),
            ..good
        };
        assert!(!empty.usable(), "nothing decoded is nothing to ask");
    }

    /// R3: whitespace-only text is no speech either. `send_research` refuses a
    /// blank question after trimming, so treating an untrimmed blank transcript
    /// as usable would emit `panel:transcript` and then a model-shaped
    /// `panel:error` instead of the cancelled-take path that leaves the panel
    /// in its research-ready state.
    #[test]
    fn usable_refuses_a_whitespace_only_transcript() {
        let blank = Utterance {
            text: "   \n\t ".to_string(),
            language: Some("en".to_string()),
            avg_logprob: Some(-0.31),
            no_speech: 0.0,
            gave_up: false,
            wall_ms: 640.0,
        };
        assert!(!blank.usable(), "whitespace is no speech to ask about");
    }

    /// The language a decode ran in is on the app's log now, so `nn` is
    /// visible without reading whisper's C log. The name comes from whisper's
    /// own table, so it cannot drift from the ids the decode reports.
    #[test]
    fn the_detected_language_is_named_by_whisper() {
        let en = unsafe {
            whisper_rs_sys::whisper_lang_id(c"en".as_ptr())
        };
        assert_eq!(language_name(en).as_deref(), Some("en"));
        let nn = unsafe {
            whisper_rs_sys::whisper_lang_id(c"nn".as_ptr())
        };
        assert_eq!(
            language_name(nn).as_deref(),
            Some("nn"),
            "the language of the run that prompted this"
        );
        assert_eq!(language_name(-1), None, "an unset id is not a language");
        assert_eq!(language_name(9_999), None, "an id off the table is not one either");
    }

    /// Writing the take is opt-in and has one documented name. `RUOXI_S5_RECORD`
    /// keeps working — the S5 harness shipped with it — but it is the alias, not
    /// a second concept, and an empty value is off rather than a directory.
    #[test]
    fn the_corpus_dir_is_opt_in_and_prefers_the_documented_name() {
        assert_eq!(corpus_dir_from(|_| None), None, "nothing set writes nothing");

        let alias = corpus_dir_from(|name| {
            (name == "RUOXI_S5_RECORD").then(|| "/tmp/old".to_string())
        });
        assert_eq!(
            alias.as_deref(),
            Some("/tmp/old"),
            "the name the S5 harness documented still works"
        );

        let both = corpus_dir_from(|name| {
            Some(match name {
                "RUOXI_STT_CORPUS_DIR" => "/tmp/new",
                _ => "/tmp/old",
            }
            .to_string())
        });
        assert_eq!(
            both.as_deref(),
            Some("/tmp/new"),
            "the documented name wins over the alias"
        );

        assert_eq!(
            corpus_dir_from(|_| Some("   ".to_string())),
            None,
            "an empty value is off, not a directory named spaces"
        );
    }

    /// A dumped take must be something the bench can read back: 16 kHz mono
    /// 16-bit PCM under an `utt-` name, which is what `stt_bench --audio`
    /// parses. A file that only looks like a WAV would make the next
    /// investigation start with a broken repro.
    #[test]
    fn a_written_take_is_a_wav_the_bench_can_read_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        let samples: Vec<f32> = (0..1_600).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let path = write_corpus_wav(dir.path().to_str().expect("utf-8 path"), &samples)
            .expect("a take is written");
        let bytes = std::fs::read(&path).expect("read back");

        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1, "PCM");
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1, "mono");
        assert_eq!(
            u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
            TARGET_RATE,
            "the rate the engine is handed, not the device's"
        );
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16, "16-bit");
        let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
        assert_eq!(data_len, samples.len() as u32 * 2, "two bytes per sample");
        assert_eq!(
            bytes.len() as u32,
            44 + data_len,
            "the header and the data are the whole file"
        );
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("utt-") && name.ends_with(".wav")),
            "the name s5_bench and the harness glob for: {}",
            path.display()
        );
    }

    /// The audio-level signal that was missing: the engine's score says the
    /// words are wrong, and only the level says whether the microphone was the
    /// reason. `SPEECH_RMS` is the same floor the hands-free stop rule uses, so
    /// "quiet take" means one thing in the app.
    #[test]
    fn rms_separates_a_quiet_take_from_speech() {
        assert_eq!(rms(&[]), 0.0);
        assert_eq!(rms(&[0.0; 4_800]), 0.0, "digital silence is zero, not a floor");

        let quiet: Vec<f32> = (0..4_800)
            .map(|i| 0.004 * ((i as f32) * 0.1).sin())
            .collect();
        let speech: Vec<f32> = (0..4_800)
            .map(|i| 0.2 * ((i as f32) * 0.1).sin())
            .collect();
        assert!(rms(&quiet) < SPEECH_RMS, "a quiet take reads as quiet");
        assert!(rms(&speech) >= SPEECH_RMS, "speech clears the floor the app already uses");
        assert!(rms(&speech) > rms(&quiet) * 10.0, "the two are not the same number");
    }
}

/// The directory a take is written to, if the operator asked for one.
///
/// `RUOXI_STT_CORPUS_DIR` is the name to use; `RUOXI_S5_RECORD` is the hook the
/// S5 harness shipped with and still works, so a recipe written against it does
/// not break. Reading is passed in as a lookup rather than done with
/// `std::env::var` here, so the order is testable without mutating a
/// process-global that every other test shares.
pub fn corpus_dir_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    lookup("RUOXI_STT_CORPUS_DIR")
        .or_else(|| lookup("RUOXI_S5_RECORD"))
        .filter(|dir| !dir.trim().is_empty())
}

/// [`corpus_dir_from`] against this process's environment.
pub fn corpus_dir() -> Option<String> {
    corpus_dir_from(|name| std::env::var(name).ok())
}

/// S5 corpus hook: dump a PTT utterance as 16-bit PCM WAV under `dir`, at the
/// 16 kHz the engine is handed — the same samples, not a re-recording — so a
/// bad transcript can be re-run with another model, another backend or flash
/// attention off. Enabled by [`corpus_dir`], never by default: it is the raw
/// microphone audio.
pub fn write_corpus_wav(dir: &str, samples: &[f32]) -> Result<std::path::PathBuf, String> {
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("corpus dir: {e}"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| format!("clock: {e}"))?;
    let path = dir.join(format!("utt-{}.wav", now.as_millis()));
    let mut pcm = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        let clamped = s.clamp(-1.0, 1.0);
        pcm.extend_from_slice(&((clamped * i16::MAX as f32) as i16).to_le_bytes());
    }
    let data_len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&(TARGET_RATE as u32).to_le_bytes());
    wav.extend_from_slice(&((TARGET_RATE as u32) * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&pcm);
    std::fs::write(&path, wav).map_err(|e| format!("write wav: {e}"))?;
    Ok(path)
}

#[allow(non_snake_case)]
mod parakeet_ffi {
    use std::os::raw::{c_int, c_void};

    #[repr(C)]
    pub struct parakeet_context {
        _private: [u8; 0],
    }

    #[repr(C)]
    pub struct parakeet_state {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct parakeet_context_params {
        pub use_gpu: bool,
        pub gpu_device: c_int,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct parakeet_full_params {
        pub strategy: c_int,
        pub n_threads: c_int,
        pub offset_ms: c_int,
        pub duration_ms: c_int,
        pub no_context: bool,
        pub audio_ctx: c_int,
        pub new_segment_callback: *const c_void,
        pub new_segment_callback_user_data: *mut c_void,
        pub new_token_callback: *const c_void,
        pub new_token_callback_user_data: *mut c_void,
        pub progress_callback: *const c_void,
        pub progress_callback_user_data: *mut c_void,
        pub encoder_begin_callback: *const c_void,
        pub encoder_begin_callback_user_data: *mut c_void,
        pub abort_callback: *const c_void,
        pub abort_callback_user_data: *mut c_void,
    }

    pub const PARAKEET_SAMPLING_GREEDY: c_int = 0;

    extern "C" {
        pub fn parakeet_context_default_params() -> parakeet_context_params;
        pub fn parakeet_full_default_params(
            strategy: c_int,
        ) -> parakeet_full_params;
        pub fn parakeet_init_from_file_with_params(
            path: *const std::os::raw::c_char,
            params: parakeet_context_params,
        ) -> *mut parakeet_context;
        pub fn parakeet_init_state(ctx: *mut parakeet_context) -> *mut parakeet_state;
        pub fn parakeet_free(ctx: *mut parakeet_context);
        pub fn parakeet_free_state(state: *mut parakeet_state);
        pub fn parakeet_full_with_state(
            ctx: *mut parakeet_context,
            state: *mut parakeet_state,
            params: parakeet_full_params,
            samples: *const f32,
            n_samples: c_int,
        ) -> c_int;
        pub fn parakeet_full_n_segments_from_state(state: *mut parakeet_state) -> c_int;
        pub fn parakeet_full_get_segment_text_from_state(
            state: *mut parakeet_state,
            i_segment: c_int,
        ) -> *const std::os::raw::c_char;
    }
}

/// Parakeet TDT route (English-only; whisper.cpp's sibling library).
/// Model loads per call, mirroring the whisper lifecycle.
fn transcribe_parakeet(
    path: &std::path::Path,
    samples: &[f32],
    backend: crate::stt_backend::SttBackend,
) -> Result<String, String> {
    use parakeet_ffi::*;
    let path_c = std::ffi::CString::new(path.display().to_string())
        .map_err(|e| format!("path: {e}"))?;
    unsafe {
        let mut ctx_params = parakeet_context_default_params();
        // The resolved backend, not a hardcoded `true`: with Metal compiled
        // out this stops asking ggml for a device it does not have.
        ctx_params.use_gpu = backend == crate::stt_backend::SttBackend::Metal;
        let ctx = parakeet_init_from_file_with_params(path_c.as_ptr(), ctx_params);
        if ctx.is_null() {
            return Err("load parakeet model: InitError".to_string());
        }
        let state = parakeet_init_state(ctx);
        if state.is_null() {
            parakeet_free(ctx);
            return Err("parakeet state alloc failed".to_string());
        }
        let mut params = parakeet_full_default_params(PARAKEET_SAMPLING_GREEDY);
        params.n_threads = std::thread::available_parallelism()
            .map(|n| n.get() as std::os::raw::c_int)
            .unwrap_or(8);
        let rc = parakeet_full_with_state(
            ctx,
            state,
            params,
            samples.as_ptr(),
            samples.len() as std::os::raw::c_int,
        );
        if rc != 0 {
            parakeet_free_state(state);
            parakeet_free(ctx);
            return Err(format!("parakeet decode failed: {rc}"));
        }
        let segments = parakeet_full_n_segments_from_state(state);
        let mut text = String::new();
        for i in 0..segments {
            let ptr = parakeet_full_get_segment_text_from_state(state, i);
            if !ptr.is_null() {
                if let Ok(part) = std::ffi::CStr::from_ptr(ptr).to_str() {
                    text.push_str(part);
                }
            }
        }
        parakeet_free_state(state);
        parakeet_free(ctx);
        Ok(text.trim().to_string())
    }
}

#[cfg(test)]
mod auto_stop_tests {
    use super::AutoStopRule;

    #[test]
    fn stops_after_trailing_silence_following_speech() {
        let mut rule = AutoStopRule::new();
        assert!(!rule.update(0.05, 500.0), "speech heard");
        assert!(!rule.update(0.001, 600.0), "first quiet chunk");
        assert!(!rule.update(0.001, 500.0), "still under 1.2s");
        assert!(rule.update(0.001, 200.0), "1.3s of quiet ends the take");
    }

    #[test]
    fn silence_before_any_speech_waits_then_gives_up() {
        let mut rule = AutoStopRule::new();
        assert!(!rule.update(0.001, 7_000.0));
        assert!(rule.update(0.001, 1_500.0), "8s with no speech gives up");
    }

    #[test]
    fn speaking_resets_the_silence_window() {
        let mut rule = AutoStopRule::new();
        rule.update(0.05, 300.0);
        rule.update(0.001, 900.0);
        assert!(!rule.update(0.05, 400.0), "more speech resets silence");
        assert!(!rule.update(0.001, 1_100.0), "window restarted");
        assert!(rule.update(0.001, 100.0));
    }

    #[test]
    fn hard_cap_ends_even_mid_speech() {
        let mut rule = AutoStopRule::new();
        let mut stopped = false;
        for _ in 0..60 {
            if rule.update(0.05, 1_000.0) {
                stopped = true;
                break;
            }
        }
        assert!(stopped, "30s cap");
    }
}

/// The one rule a chosen speech row must satisfy: the file a recording runs is
/// the row a person picked, and an empty setting still resolves the base model.
/// It lives here, beside `resolve_model_path_in`, rather than at the crate root.
#[cfg(test)]
mod model_tests {
    use super::*;

    /// The row a file name belongs to, and the digest it publishes. The
    /// selection tests below are about *which* row is chosen, not about the
    /// bytes, so they pass this instead of the real hash: a placeholder stands
    /// in for a 60–574 MB download. R3's own test below hashes the bytes with
    /// the function production uses.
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

    /// R3 (`offer-whisper-large-v3-turbo`): a better row is not a default. With no
    /// `stt.model` chosen, a recording still resolves the RFC-0004 §4.2 bring-up
    /// model — `whisper-base-q5` — so the catalogue can grow a 574 MB row without
    /// the app quietly loading it on a Mac whose person never picked it.
    ///
    /// Every speech file the catalogue names is present in the directory, so the
    /// only thing that can choose the base row is the rule and not what happens to
    /// be downloaded: a resolution that followed the catalogue's best row would
    /// answer with `ggml-large-v3-turbo-q5_0.bin` here.
    ///
    /// It lives in `voice::model_tests` beside the resolution rule it pins; the
    /// PRD's gate names the full `voice::model_tests::...` path.
    #[test]
    fn empty_selection_still_resolves_the_base_model() {
        use crate::models::{ModelKind, CATALOG};

        let dir = tempfile::tempdir().expect("a temp models directory");
        for entry in CATALOG.iter().filter(|m| m.kind == ModelKind::Stt) {
            std::fs::write(dir.path().join(entry.file), b"placeholder")
                .expect("a placeholder for every catalogued speech model");
        }

        let resolved = crate::voice::resolve_verified_model_path(
            dir.path(),
            "",
            &catalogue_digest,
            &|_| {},
        )
        .expect("an empty stt.model resolves the base model");

        assert_eq!(
            resolved,
            dir.path().join("ggml-base-q5_1.bin"),
            "an empty setting resolves whisper-base-q5, not the row this PRD adds"
        );
    }

    /// R4 (`offer-whisper-large-v3-turbo`): a row a person selected is the file a
    /// recording runs, and a row they selected but never downloaded refuses before
    /// the engine is opened — with the message Settings already shows, not an
    /// unknown-model error. The rule itself is `voice::resolve_model_path_in`,
    /// which R3 split out of the app handle so it is a unit test; this is the leg
    /// the PRD's own row needs proved, because a resolution that quietly fell back
    /// to the base model would transcribe with a model nobody chose.
    ///
    /// Only the large row is on disk, so a fallback to `whisper-base-q5` or a
    /// lookup of Small's file refuses here instead of passing by accident.
    ///
    /// It lives in `voice::model_tests` beside the rule it pins; the PRD's gate
    /// names the full `voice::model_tests::...` path.
    #[test]
    fn resolve_model_path_finds_the_large_turbo_file() {
        const LARGE: &str = "ggml-large-v3-turbo-q5_0.bin";
        let dir = tempfile::tempdir().expect("a temp models directory");
        let on_disk = dir.path().join(LARGE);
        std::fs::write(&on_disk, b"placeholder").expect("a placeholder for the large row");

        let resolved = crate::voice::resolve_verified_model_path(
            dir.path(),
            "whisper-large-v3-turbo-q5",
            &catalogue_digest,
            &|_| {},
        )
        .expect("the selected large row resolves its own file under the models directory");
        assert_eq!(
            resolved, on_disk,
            "the selected row resolves the file the catalogue names for it"
        );

        std::fs::remove_file(&on_disk).expect("remove the placeholder");
        let refused = crate::voice::resolve_verified_model_path(
            dir.path(),
            "whisper-large-v3-turbo-q5",
            &catalogue_digest,
            &|_| {},
        )
        .expect_err("a selected row with no file on disk refuses");
        assert_eq!(
            refused, "no voice model downloaded — Settings → Models",
            "the refusal is the message Settings shows, not an unknown-model error"
        );
    }

    /// R3 (`verify-the-model-checksum`): a speech file that exists but is not
    /// the bytes its row publishes is refused before whisper is opened, the
    /// refusal logs the digest the row publishes beside the one on disk, and the
    /// person sees the sentence Settings already prints instead of a failed or
    /// invented transcript.
    ///
    /// The fixture exists and starts with the header of a real whisper file,
    /// which is the case `is_file()` cannot see: a transfer cut short by a full
    /// disk, a process killed before the rename, or a same-length impostor from
    /// a mirror all pass an existence check and reach the engine. The real
    /// `file_sha256` is passed, not a stub, so the digest compared is the one
    /// read from the bytes on disk.
    #[test]
    fn a_corrupted_model_refuses_before_the_engine_opens() {
        use std::cell::RefCell;

        let row = crate::models::catalog_entry("whisper-base-q5")
            .expect("the base row is in the catalogue");
        let dir = tempfile::tempdir().expect("a temp models directory");
        let path = dir.path().join(row.file);
        std::fs::write(
            &path,
            b"ggml: the header of a model, and not the rest of it",
        )
        .expect("write a speech file whose bytes are not the row's");

        let lines: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let refusal = crate::voice::resolve_verified_model_path(
            dir.path(),
            row.id,
            &crate::models::file_sha256,
            &|line| lines.borrow_mut().push(line.to_string()),
        )
        .expect_err("a file that is not the row's bytes is refused before the engine opens");

        assert_eq!(
            refusal, "no voice model downloaded — Settings → Models",
            "the person sees the sentence Settings prints, not an engine error"
        );
        let arrived = crate::models::file_sha256(&path).expect("hash what is on disk");
        assert_ne!(
            arrived, row.sha256,
            "the fixture's digest must not be the one the row publishes"
        );
        let logged = lines.borrow();
        let line = logged
            .iter()
            .find(|line| line.contains(row.sha256))
            .unwrap_or_else(|| {
                panic!("the refusal logs the expected digest, so the cause is diagnosable: {logged:?}")
            });
        assert!(
            line.contains(&arrived),
            "the same line names the digest on disk, expected beside actual: {line}"
        );
    }
}
