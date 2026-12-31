//! `live_stt_bridge` — the local Whisper/Parakeet bridge for live conversation
//! (R3 of `docs/prd/live-conversation.md`, RFC-0034).
//!
//! The LiveKit agent worker's local STT adapter (`scripts/live_stt.py`) starts
//! this helper once per endpointed utterance. It reads raw PCM16 little-endian
//! 16 kHz mono audio from stdin and writes the transcript to stdout through the
//! same `voice::transcribe_with_backend` path PTT and meetings use. No audio
//! leaves the machine and no cloud STT provider is involved.
//!
//! Model settings come from the app profile (`settings.json`) when present;
//! `--model` and the explicit flags override them (tests and probes):
//!
//! ```text
//! live_stt_bridge [--model <path>] [--settings <path>] [--models-dir <path>]
//!                 [--language auto|en|id] [--backend auto|metal|blas]
//!                 [--flash-attn auto|on|off]
//! ```
//!
//! Exit status: 0 with the transcript on stdout, 1 when the profile, model or
//! decode failed (the reason is on stderr, never credentials), 2 bad arguments.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use nova_shell::{settings, stt_backend, stt_language::SttLanguage, voice};

const USAGE: &str = "\
live_stt_bridge — transcribe one endpointed live utterance locally

usage: live_stt_bridge [options] < pcm16-16k-mono.raw

  --model <path>              a ggml whisper/parakeet artifact (overrides settings)
  --settings <path>           settings.json to read stt model/language/backend from
  --models-dir <path>         directory holding the downloaded models
  --language auto|en|id       language to transcribe in (default: profile or auto)
  --backend auto|metal|blas   ggml backend (default: profile or auto)
  --flash-attn auto|on|off    whisper.cpp flash attention (default: profile or auto)
  -h, --help                  print this and exit

stdin: raw PCM16 little-endian, 16 kHz, mono
stdout: transcript text
";

struct Args {
    model: Option<PathBuf>,
    settings: Option<PathBuf>,
    models_dir: Option<PathBuf>,
    language: Option<String>,
    backend: Option<String>,
    flash_attn: Option<String>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            model: None,
            settings: None,
            models_dir: None,
            language: None,
            backend: None,
            flash_attn: None,
        }
    }
}

fn value(argv: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    argv.next().ok_or_else(|| format!("{flag} needs a value"))
}

fn parse(mut argv: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut args = Args::default();
    while let Some(flag) = argv.next() {
        match flag.as_str() {
            "-h" | "--help" => return Ok(None),
            "--model" => args.model = Some(PathBuf::from(value(&mut argv, "--model")?)),
            "--settings" => args.settings = Some(PathBuf::from(value(&mut argv, "--settings")?)),
            "--models-dir" => {
                args.models_dir = Some(PathBuf::from(value(&mut argv, "--models-dir")?))
            }
            "--language" => {
                let raw = value(&mut argv, "--language")?;
                if !matches!(raw.as_str(), "auto" | "en" | "id") {
                    return Err(format!("--language {raw:?} is not auto|en|id"));
                }
                args.language = Some(raw);
            }
            "--backend" => {
                let raw = value(&mut argv, "--backend")?;
                if !matches!(raw.as_str(), "auto" | "metal" | "blas") {
                    return Err(format!("--backend {raw:?} is not auto|metal|blas"));
                }
                args.backend = Some(raw);
            }
            "--flash-attn" => {
                let raw = value(&mut argv, "--flash-attn")?;
                if !matches!(raw.as_str(), "auto" | "on" | "off") {
                    return Err(format!("--flash-attn {raw:?} is not auto|on|off"));
                }
                args.flash_attn = Some(raw);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Some(args))
}

fn default_settings_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("RUOXI_SETTINGS_PATH") {
        return Some(PathBuf::from(path));
    }
    if let Some(dir) = std::env::var_os("RUOXI_APP_DATA_DIR") {
        return Some(PathBuf::from(dir).join("settings.json"));
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        return Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("com.ruoxi.shell")
                .join("settings.json"),
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn run(args: Args) -> Result<(), String> {
    let settings_path = args
        .settings
        .or_else(default_settings_path);
    let settings = match settings_path.as_deref() {
        Some(path) => settings::read_path_checked(path)?,
        None => None,
    }
    .unwrap_or_default();

    let models_dir = args
        .models_dir
        .or_else(|| std::env::var_os("RUOXI_MODELS_DIR").map(PathBuf::from))
        .or_else(|| {
            settings_path
                .as_deref()
                .and_then(Path::parent)
                .map(|parent| parent.join("models"))
        })
        .unwrap_or_else(|| PathBuf::from("models"));
    let model = match args.model {
        Some(path) => path,
        None => voice::resolve_model_path_in(&models_dir, &settings.stt.model)?,
    };
    if !model.is_file() {
        return Err(format!("model not found: {}", model.display()));
    }

    let language_setting = args.language.unwrap_or_else(|| settings.stt.language.clone());
    let backend = args.backend.unwrap_or_else(|| settings.stt.backend.clone());
    let flash_attn = args
        .flash_attn
        .unwrap_or_else(|| settings.stt.flash_attn.clone());

    let decision = stt_backend::decide_for_engine_with_flash(
        &backend,
        &flash_attn,
        voice::family_for_path(&model),
    );
    let language = SttLanguage::from_setting(&language_setting);

    let mut raw = Vec::new();
    std::io::stdin()
        .read_to_end(&mut raw)
        .map_err(|e| format!("read microphone audio: {e}"))?;
    if raw.len() % 2 != 0 {
        return Err("microphone audio must be PCM16 (even byte count)".to_string());
    }
    let samples: Vec<f32> = raw
        .chunks_exact(2)
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.0)
        .collect();
    if samples.is_empty() {
        return Ok(());
    }

    let utterance = voice::transcribe_with_backend(&model, &samples, decision, language)?;
    if utterance.gave_up {
        return Err("local STT gave up on this utterance".to_string());
    }
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{}", utterance.text).map_err(|e| format!("write transcript: {e}"))?;
    stdout.flush().map_err(|e| format!("flush transcript: {e}"))?;
    Ok(())
}

fn main() {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            print!("{USAGE}");
            return;
        }
        Err(message) => {
            eprintln!("live_stt_bridge: {message}");
            eprintln!("live_stt_bridge: try --help");
            std::process::exit(2);
        }
    };
    if let Err(message) = run(args) {
        eprintln!("live_stt_bridge: {message}");
        std::process::exit(1);
    }
}
