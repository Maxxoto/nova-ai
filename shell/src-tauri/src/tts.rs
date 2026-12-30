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

/// The answer reduced to what a voice should say.
///
/// Read aloud spoke the shell's bookkeeping. A live-context answer opens with
/// its provenance (`Live context: Terminal — "make test", last 14 s.`, R2 of
/// `live-companion`) and carries the citation ids RFC-0006's guard deliberately
/// keeps (`[mem_01J8…]`, `[cap_2025…]`, R1 of `keep-tool-found-citations`).
/// Both belong to the eye: the panel's context row states the same window and
/// span one line above, and a voice reads the rest as a log file — "Live
/// context … 14 s … bracket mem underscore …".
///
/// So the spoken phrase is the prose: provenance lines go, citation ids go,
/// markdown that draws rather than speaks goes (fences, table pipes, bullets,
/// emphasis), and what a voice stumbles over is written out instead — `14 s`
/// is "14 seconds", `300 ms` is "300 milliseconds", `%` is "percent", `→` is
/// "to".
///
/// Pure and total, so the two read-aloud paths (the `read_aloud` setting through
/// [`speak_answer`] and the panel's button through `tts_speak_text`) speak the
/// same words and a test can pin them without an engine, a model or a device.
pub(crate) fn spoken_text(answer: &str) -> String {
    let mut out = String::new();
    let mut in_fence = false;
    for raw in answer.lines() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || line.is_empty() || is_provenance(line) || is_rule(line) {
            continue;
        }
        let body = strip_markers(line);
        if is_table_rule(body)
            // A line of nothing but step characters (`-`, `##`, `| _ |`) is
            // drawing with no words behind it.
            || body
                .chars()
                .all(|c| matches!(c, '-' | '*' | '+' | '>' | '#' | '|' | '_'))
        {
            continue;
        }
        let flat = tidy(&expand_units(&flatten_inline(body)));
        if flat.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&flat);
    }
    tidy(&out)
}

/// Lines that say where the answer came from rather than what it says. The
/// live-context line is the one this fix exists for; `Sources:` and `Refs:` are
/// the same fact in a research brief — a list of paths and links, unreadable
/// aloud and already on screen.
fn is_provenance(line: &str) -> bool {
    let lower = line.trim_start().to_ascii_lowercase();
    ["live context:", "sources:", "refs:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

/// A horizontal rule (`---`, `***`, `___`) — drawing, never speech.
fn is_rule(line: &str) -> bool {
    let marks = line.chars().filter(|c| !c.is_whitespace()).count();
    marks >= 3
        && line
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '*' | '_' | '─' | '—'))
}

/// A table's separator row (`|---|:--:|`) — drawing, never speech.
fn is_table_rule(line: &str) -> bool {
    line.contains('|')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | '+' | ' '))
}

/// Drops the line's leading drawing: blockquote arrows, heading hashes and list
/// bullets. The words behind them are the sentence.
fn strip_markers(line: &str) -> &str {
    let mut rest = line.trim_start();
    loop {
        let mut next = None;
        for marker in ["> ", ">", "#", "- ", "* ", "+ "] {
            if let Some(tail) = rest.strip_prefix(marker) {
                next = Some(tail.trim_start());
                break;
            }
        }
        match next {
            // A marker with nothing behind it is drawing alone: it reduces to
            // nothing, not to its own character.
            Some(tail) if tail.len() < rest.len() => rest = tail,
            _ => return rest,
        }
    }
}

/// One line's inline markup flattened to words: images dropped, links reduced
/// to their label, citation ids removed, bare URLs removed, emphasis unwrapped
/// and the punctuation a voice cannot read written out. A table row keeps its
/// cells as a comma-separated list; its `|---|` rule is dropped before this.
fn flatten_inline(line: &str) -> String {
    let line: String = if line.starts_with('|') {
        line.trim_matches('|').replace('|', ", ")
    } else {
        line.to_string()
    };
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '!' && chars.get(i + 1) == Some(&'[') {
            i = match closing(&chars, i + 1, '[', ']') {
                Some(close) => closing(&chars, close + 1, '(', ')').map_or(close + 1, |end| end + 1),
                None => i + 1,
            };
            continue;
        }
        if starts_url(&chars, i) {
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        if c == '[' {
            if let Some(close) = closing(&chars, i, '[', ']') {
                let inner: String = chars[i + 1..close].iter().collect();
                if is_citation(&inner) {
                    i = close + 1;
                    if chars.get(i) == Some(&' ') {
                        i += 1;
                    }
                    continue;
                }
                let label = flatten_inline(&inner);
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = closing(&chars, close + 1, '(', ')') {
                        out.push_str(&label);
                        i = end + 1;
                        continue;
                    }
                }
                out.push_str(&label);
                i = close + 1;
                continue;
            }
        }
        match c {
            '`' | '*' | '~' => {}
            '—' | '–' | '•' | '·' => out.push_str(", "),
            '→' => out.push_str(" to "),
            '×' => out.push_str(" by "),
            '%' => out.push_str(" percent"),
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// `[mem_…]`, `[cap_…]`, `[live:…]` — an id the answer keeps for the eye.
fn is_citation(inner: &str) -> bool {
    let inner = inner.trim();
    ["mem_", "cap_", "live:"].iter().any(|prefix| {
        inner.starts_with(prefix) && inner.len() > prefix.len()
    })
}

fn closing(chars: &[char], from: usize, open: char, close: char) -> Option<usize> {
    if chars.get(from) != Some(&open) {
        return None;
    }
    let mut depth = 0usize;
    for (offset, c) in chars[from..].iter().enumerate() {
        if *c == open {
            depth += 1;
        } else if *c == close {
            depth -= 1;
            if depth == 0 {
                return Some(from + offset);
            }
        }
    }
    None
}

fn starts_url(chars: &[char], at: usize) -> bool {
    let head: String = chars[at..].iter().take(8).collect::<String>().to_ascii_lowercase();
    head.starts_with("http://") || head.starts_with("https://") || head.starts_with("www.")
}

/// `14 s` reads as "14 seconds", `300ms` as "300 milliseconds". Only the
/// abbreviations a spoken sentence should not carry literally are expanded, and
/// only when the unit ends a word — `3 sections` keeps its `s`.
fn expand_units(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',') {
            i += 1;
        }
        let number: String = chars[start..i].iter().collect();
        out.push_str(&number);
        let mut unit_at = i;
        while chars.get(unit_at) == Some(&' ') {
            unit_at += 1;
        }
        let head: String = chars[unit_at..]
            .iter()
            .take(3)
            .collect::<String>()
            .to_ascii_lowercase();
        let unit = if head.starts_with("ms") {
            Some((2usize, "milliseconds"))
        } else if head.starts_with("sec") {
            Some((3usize, "seconds"))
        } else if head.starts_with('s') {
            Some((1usize, "second"))
        } else {
            None
        };
        let matched = unit.filter(|(len, _)| {
            chars
                .get(unit_at + len)
                .map_or(true, |c| !c.is_alphanumeric() && *c != '_')
        });
        match matched {
            Some((len, word)) => {
                out.push(' ');
                out.push_str(word);
                if word == "second" && number != "1" {
                    out.push('s');
                }
                i = unit_at + len;
            }
            // No unit after the number: the spaces the scan skipped are text.
            None => {
                while i < unit_at {
                    out.push(chars[i]);
                    i += 1;
                }
            }
        }
    }
    out
}

/// Final pass: one space between words, no space before punctuation, no empty
/// separators left by a dropped marker.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = true;
    for c in text.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if last_space && matches!(c, ',' | '.' | ';' | ':' | '!' | '?') && !out.is_empty() {
            out.pop();
        }
        out.push(c);
        last_space = false;
    }
    out.trim().trim_matches(',').trim().to_string()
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
    // The answer on screen carries the shell's own bookkeeping — the provenance
    // line R2 of `live-companion` opens it with, the citation ids RFC-0006's
    // guard keeps, markdown that draws rather than speaks. Read aloud says the
    // prose; `spoken_text` is where that is decided, once for both callers.
    let spoken = spoken_text(text);
    if spoken.is_empty() {
        eprintln!("ruoxi: read-aloud has no prose to speak — only its provenance");
        return;
    }
    // R7 (RFC-0014 §4.6): with only English voices enabled, Chinese text is
    // phonemized as English — the engine takes the phoneme language from the
    // voice. Say it once per answer instead of leaving a mangled read-aloud to
    // be reported as a bug in the engine.
    if language == crate::tts_voice::TtsLanguage::En && has_cjk(&spoken) {
        eprintln!("ruoxi: tts reading CJK text with an English voice (no zh voice is enabled)");
    }
    let app = app.clone();
    let phrase = spoken;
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

    /// The defect this file's `spoken_text` was written for: the panel's Read
    /// aloud spoke the shell's bookkeeping — the live-context provenance line
    /// and the citation ids the guard keeps. Read against the answer the live
    /// buffer and a memory hit actually produce, a voice has to say the prose
    /// and nothing else.
    #[test]
    fn read_aloud_says_the_answer_and_not_its_provenance_or_its_ids() {
        let answer = "Live context: Terminal — \"make test\", last 14 s.\n\n\
                      The build failed because **cargo test** was never run \
                      [mem_01J8ZF5Q2W9R3T4A], and [cap_20250923140200] is the \
                      capture it came from.";
        let spoken = spoken_text(answer);
        assert_eq!(
            spoken,
            "The build failed because cargo test was never run, and is the capture it came from."
        );
        for gone in ["Live context", "14 s", "mem_", "cap_", "[", "]", "**"] {
            assert!(!spoken.contains(gone), "{gone:?} is still spoken: {spoken:?}");
        }
    }

    /// The second half of the same defect: what a voice stumbles over is written
    /// out, and the drawing around it (headings, bullets, fences, table rules,
    /// bare links) is not spoken at all. A unit that is part of a word is left
    /// alone, so `sections` keeps its `s`.
    #[test]
    fn read_aloud_humanizes_units_and_drops_the_drawing() {
        let answer = "# Build\n\n\
                      - step 1: `pnpm build` → 300 ms\n\
                      - the diff covers 14s of frames and 3 sections of the log\n\n\
                      | window | seconds |\n|---|---|\n| Terminal | 14 |\n\n\
                      ```json\n{\"key\": 1}\n```\n\n\
                      See [the log](https://example.com/x) — it is 100% done.";
        let spoken = spoken_text(answer);
        assert_eq!(
            spoken,
            "Build step 1: pnpm build to 300 milliseconds the diff covers 14 seconds of frames and 3 sections of the log window, seconds Terminal, 14 See the log, it is 100 percent done."
        );
        for gone in ["#", "- ", "|", "```", "json", "https://", "—", "→", "%"] {
            assert!(!spoken.contains(gone), "{gone:?} is still spoken: {spoken:?}");
        }
    }

    /// A read-aloud of nothing but provenance has nothing to say: it must not
    /// reach the engine as an empty phrase, and the caller says so in the log.
    #[test]
    fn an_answer_that_is_only_provenance_speaks_nothing() {
        assert_eq!(spoken_text("Live context: Terminal, last 14 s."), "");
        assert_eq!(spoken_text("Sources: rfc/0009-offline-mode.md"), "");
        assert_eq!(spoken_text("   \n\n- \n"), "");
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
