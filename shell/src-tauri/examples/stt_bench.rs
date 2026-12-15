//! `stt_bench` — measure the speech engine on one audio file (PRD
//! `gpu-speech-backend` R1, RFC-0012 §4.3).
//!
//! The existing probes answer a narrower question: `parakeet_probe` times one
//! synthetic tone and `ram_probe` watches one model's footprint. This one
//! reports, for a real clip: which ggml backend the pass ran on, the model's
//! resident bytes, wall time, the real-time factor, and p50/p95 over at least
//! five passes — the numbers `auto` resolves from.
//!
//! ```text
//! cargo run --example stt_bench -- --audio clip.wav --model ggml-base-q5_1.bin
//! cargo run --example stt_bench -- --backend auto|metal|blas   # see --help
//! ```
//!
//! Exit status: 0 measured, 1 the clip/model could not be measured (missing
//! file, a backend this build cannot honour, a load or decode failure), 2
//! the arguments do not name a measurement.

use std::path::PathBuf;
use std::time::Instant;

use nova_shell::stt_bench::{percentile, read_wav_mono_16k, real_time_factor, resident_mb};
use nova_shell::voice;

/// PASSES is the floor R1 sets: p95 over fewer than five passes is an
/// anecdote, so the flag may raise the count and never lower it.
const PASSES: usize = 5;

const USAGE: &str = "\
stt_bench — measure the speech engine on one audio file

usage: stt_bench --audio <clip.wav> --model <model.bin> [--backend auto|metal|blas] \
                 [--flash-attn on|off] [--runs <n>]

  --audio <path>              a WAV clip; 16-bit PCM or 32-bit float, any rate
  --model <path>              a ggml whisper/parakeet artifact, loaded by name
  --backend auto|metal|blas   which ggml backend to run on (default: auto)
  --flash-attn on|off         whisper.cpp's flash attention (default: off, today's graph)
  --runs <n>                  passes over the clip, at least 5 (default: 5)
  -h, --help                  print this and exit

Reports the backend, resident bytes, wall time, real-time factor and p50/p95
over the passes. Exits non-zero when the clip is missing, the model cannot be
loaded, or the requested backend is not in this build.";

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Auto,
    Metal,
    Blas,
}

struct Args {
    audio: PathBuf,
    model: PathBuf,
    backend: Choice,
    /// whisper.cpp's `params.flash_attn`. Off is today's graph, and the bench
    /// says which one it ran instead of assuming (RFC-0013 §4.3).
    flash_attn: bool,
    runs: usize,
}

fn main() {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return;
        }
        Err(message) => {
            eprintln!("stt_bench: {message}");
            eprintln!("stt_bench: try --help");
            std::process::exit(2);
        }
    };
    if let Err(message) = run(&args) {
        eprintln!("stt_bench: {message}");
        std::process::exit(1);
    }
}

fn value(argv: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    argv.next().ok_or_else(|| format!("{flag} needs a value"))
}

fn parse(mut argv: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let (mut audio, mut model) = (None, None);
    let (mut backend, mut runs) = (Choice::Auto, PASSES);
    let mut flash_attn = false;
    while let Some(flag) = argv.next() {
        match flag.as_str() {
            "-h" | "--help" => return Ok(None),
            "--audio" => audio = Some(PathBuf::from(value(&mut argv, "--audio")?)),
            "--model" => model = Some(PathBuf::from(value(&mut argv, "--model")?)),
            "--backend" => {
                backend = match value(&mut argv, "--backend")?.as_str() {
                    "auto" => Choice::Auto,
                    "metal" => Choice::Metal,
                    "blas" => Choice::Blas,
                    other => return Err(format!("--backend {other:?} is not auto|metal|blas")),
                }
            }
            "--flash-attn" => {
                flash_attn = match value(&mut argv, "--flash-attn")?.as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    other => return Err(format!("--flash-attn {other:?} is not on|off")),
                }
            }
            "--runs" => {
                let raw = value(&mut argv, "--runs")?;
                runs = raw
                    .parse::<usize>()
                    .map_err(|_| format!("--runs {raw:?} is not a count"))?;
                if runs < PASSES {
                    return Err(format!("--runs must be at least {PASSES}"));
                }
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Some(Args {
        audio: audio.ok_or("--audio is required")?,
        model: model.ok_or("--model is required")?,
        backend,
        flash_attn,
        runs,
    }))
}

/// The backend this build actually has. Metal arrives with the `metal`
/// feature (R2) and the runtime choice with `stt_backend` (R3); until then a
/// request the build cannot honour is an error, never a mislabelled number.
/// The backend this build actually has, resolved by the same code the engine
/// uses (PRD R3): `auto` reads the build, the recorded verdict and Low Power
/// Mode; `metal` and `blas` force one. A requested backend the build cannot
/// honour is an error here, never a mislabelled number — the app may fall back
/// on a Mac without the feature, a measurement may not.
fn resolve_backend(
    model: &std::path::Path,
    choice: Choice,
    flash_attn: bool,
) -> Result<(nova_shell::stt_backend::Decision, String), String> {
    let requested = match choice {
        Choice::Auto => "auto",
        Choice::Metal => "metal",
        Choice::Blas => "blas",
    };
    // The arm forces both halves through the same resolver the app uses, so a
    // measurement cannot label a run with a graph it did not build: `--flash-attn`
    // reaches the decision, and the decision is what the print and the engine read.
    // The family is resolved from the model through the app's own catalog, so
    // `--backend auto` reads the verdict the app would read for that engine
    // (PRD `stt-flash-attention` R1) instead of one arm pretending to be both.
    let decision = nova_shell::stt_backend::decide_for_engine_with_flash(
        requested,
        if flash_attn { "on" } else { "off" },
        voice::family_for_path(model),
    );
    if choice == Choice::Metal
        && decision.backend != nova_shell::stt_backend::SttBackend::Metal
    {
        return Err(
            "metal is not compiled into this build — rebuild with `cargo build --features metal`"
                .into(),
        );
    }
    Ok((decision, format!("--backend {requested}")))
}

fn run(args: &Args) -> Result<(), String> {
    if !args.audio.is_file() {
        return Err(format!("audio not found: {}", args.audio.display()));
    }
    if !args.model.is_file() {
        return Err(format!("model not found: {}", args.model.display()));
    }
    let (decision, reason) = resolve_backend(&args.model, args.backend, args.flash_attn)?;

    let samples = read_wav_mono_16k(&args.audio)?;
    let audio_ms = samples.len() as f64 * 1000.0 / f64::from(nova_shell::stt_bench::TARGET_RATE);
    let model_mb =
        std::fs::metadata(&args.model).map(|m| m.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0);

    println!(
        "stt_bench: audio={} duration={:.3} s samples={}",
        args.audio.display(),
        audio_ms / 1000.0,
        samples.len()
    );
    println!(
        "stt_bench: model={} file={model_mb:.1} MB",
        args.model.display()
    );
    println!("stt_bench: backend={} ({reason})", decision.backend.name());
    println!(
        "stt_bench: flash-attn={}",
        if decision.flash_attn { "on" } else { "off" }
    );

    let before = resident_mb();
    let mut wall_ms = Vec::with_capacity(args.runs);
    let mut after_load = before;
    let mut transcript = String::new();
    for pass in 0..args.runs {
        let started = Instant::now();
        // A benchmark measures speed, not language: the model detects it, as
        // the app's default does (PRD `transcribe-my-language` R2).
        transcript = voice::transcribe_with_flash_attn(
            &args.model,
            &samples,
            decision,
            decision.flash_attn,
            nova_shell::stt_language::SttLanguage::Auto,
        )?
        .text;
        wall_ms.push(started.elapsed().as_secs_f64() * 1000.0);
        // Per-pass, not just the aggregate: a cold first pass (Metal pipeline
        // creation, shader compilation) hides inside a p50 and looks like
        // noise in a p95. RFC-0013 §4.3 reads the tail, so the bench prints
        // every pass and the reader can see which one it was.
        println!(
            "stt_bench: pass={} wall={:.0} ms",
            pass + 1,
            wall_ms[pass]
        );
        if pass == 0 {
            after_load = resident_mb();
        }
    }

    let rtf: Vec<f64> = wall_ms
        .iter()
        .map(|w| real_time_factor(*w, audio_ms).unwrap_or(f64::NAN))
        .collect();
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let (p50_wall, p95_wall) = (percentile(&wall_ms, 0.5), percentile(&wall_ms, 0.95));
    let (p50_rtf, p95_rtf) = (percentile(&rtf, 0.5), percentile(&rtf, 0.95));
    let min_wall = wall_ms.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_wall = wall_ms.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

    println!(
        "stt_bench: resident start={before:.1} MB after-load={after_load:.1} MB (+{:.1} MB) mean={:.1} MB",
        after_load - before,
        resident_mb()
    );
    println!(
        "stt_bench: runs={} wall p50={:.0} ms p95={:.0} ms mean={:.0} ms min={min_wall:.0} max={max_wall:.0}",
        args.runs,
        p50_wall.unwrap_or(f64::NAN),
        p95_wall.unwrap_or(f64::NAN),
        mean(&wall_ms)
    );
    println!(
        "stt_bench: rtf p50={:.3} p95={:.3} mean={:.3}",
        p50_rtf.unwrap_or(f64::NAN),
        p95_rtf.unwrap_or(f64::NAN),
        mean(&rtf)
    );
    println!("stt_bench: transcript={transcript:?}");
    Ok(())
}
