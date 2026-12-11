//! TTS benchmark (RFC-0005, RFC-0014 §4.3): kokoro engine init on a named
//! device, per-length RTF, and time-to-first-audio. Model files come from the
//! app-data models dir.
//!
//! ```text
//! cargo run --release --example tts_bench                      # the default device
//! cargo run --release --example tts_bench -- --backend cpu --runs 5
//! ```
//!
//! `--backend` names the device the way `tts.backend` does, so the arm a
//! profile picks and the arm a measurement reports are spelled the same
//! (RFC-0014 §4.2). The first line of output is the arm that actually ran:
//! `provider=` is read back from the loaded session, never repeated from the
//! request.
//!
//! Exit status: 0 measured, 1 a model or an arm could not be measured (missing
//! file, a provider this build cannot honour, a failed load or synthesis), 2
//! the arguments do not name a measurement.

use std::time::Instant;

use nova_shell::tts_backend;

const RATE: f64 = 24_000.0;

const USAGE: &str = "\
tts_bench — measure the Kokoro voice engine on one device

usage: tts_bench [--backend metal|cpu] [--flash-attn on|off] [--runs <n>]

  --backend metal|cpu   the device to measure (default: metal, the app's default)
  --flash-attn on|off   ONNX Runtime's fused-attention policy, set before the
                        session is built (default: on, the app's default)
  --runs <n>            passes over each case (default: 1; RFC-0014 §4.3 wants
                        at least 5 before a verdict is recorded)
  -h, --help            print this and exit";

struct Args {
    backend: String,
    flash: tts_backend::FlashAttn,
    runs: usize,
}

fn parse_args(mut argv: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        backend: tts_backend::DEFAULT_TTS_BACKEND.name().to_string(),
        flash: tts_backend::DEFAULT_FLASH_ATTN,
        runs: 1,
    };
    while let Some(flag) = argv.next() {
        let mut value = || argv.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--backend" => {
                let raw = value()?;
                if !matches!(raw.as_str(), "metal" | "cpu") {
                    return Err(format!("--backend {raw:?} is not metal or cpu"));
                }
                args.backend = raw;
            }
            "--flash-attn" => {
                let raw = value()?;
                if !matches!(raw.as_str(), "on" | "off") {
                    return Err(format!("--flash-attn {raw:?} is not on or off"));
                }
                args.flash = tts_backend::resolve_flash_attn(&raw);
            }
            "--runs" => {
                let raw = value()?;
                let runs = raw
                    .parse::<usize>()
                    .map_err(|_| format!("--runs {raw:?} is not a count"))?;
                if runs == 0 {
                    return Err("--runs must be at least 1".to_string());
                }
                args.runs = runs;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(args)
}

fn main() {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("tts_bench: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    let dir = {
        let home = std::env::var("HOME").expect("HOME");
        std::path::PathBuf::from(home).join("Library/Application Support/com.ruoxi.shell/models")
    };
    let model = dir.join("kokoro-tiny.onnx");
    let voices = dir.join("voices-v1.0.bin");
    for (name, path) in [("model", &model), ("voices", &voices)] {
        if !path.is_file() {
            eprintln!("missing {name}: {}", path.display());
            std::process::exit(1);
        }
    }

    // R4: the policy is read by ONNX Runtime while the session is built, so it
    // is set before the load — a measurement that set it afterwards would be
    // reporting a graph it never asked for.
    tts_backend::apply_flash_policy(args.flash);
    let decision = tts_backend::resolve(&args.backend, args.flash.name());
    let t0 = Instant::now();
    let (engine, landed) = match tts_backend_blocking_load(&model, &voices, decision) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("tts_bench: {e}");
            std::process::exit(1);
        }
    };
    let load_ms = t0.elapsed().as_millis();
    // The arm that ran, in the same words the app logs it in: a measurement
    // that names a device it did not get would decide the default on nothing.
    println!(
        "tts_bench: backend={} provider={} flash={} runs={} load_ms={}",
        landed.backend.name(),
        engine.backend().provider,
        landed.flash.name(),
        args.runs,
        load_ms
    );
    // R4: whether the switch does anything is the model's answer, not the
    // setting's. It is printed on every arm of the matrix, so a `flash=on` row
    // cannot be read as a speedup the graph never had.
    match nova_shell::tts_flash::fused_attention_nodes(&model) {
        Ok(nodes) => {
            if let Some(line) = nova_shell::tts_flash::not_used(nodes) {
                println!("tts_bench: {line}");
            }
        }
        Err(e) => eprintln!("tts_bench: model graph: {e}"),
    }

    let cases: &[(&str, &str)] = &[
        ("short en", "Hello from Ruo."),
        (
            "medium en",
            "The Krebs cycle turns pyruvate into energy carriers through eight enzymatic steps inside the mitochondria.",
        ),
        (
            "long en",
            "Tomorrow looks fairly packed. You have a lunch break scheduled from eleven to twelve, then a short agency tracking review at half past twelve, and the design sync occupies the afternoon block from two until four. After that the evening is mostly free apart from a reminder to review the capture timeline before bed.",
        ),
        ("short zh", "你好，我是若曦。"),
        ("medium zh", "明天上午十一点到十二点是午餐休息，下午两点有设计同步会议。"),
    ];

    for round in 0..args.runs {
        println!("══ run {} ══", round + 1);
        for (label, text) in cases {
            let t1 = Instant::now();
            let samples =
                match engine.synthesize_with_options(text, Some("af_heart"), 1.0, 1.0, None) {
                    Ok(samples) => samples,
                    Err(e) => {
                        eprintln!("tts_bench: synthesis failed on {label}: {e}");
                        std::process::exit(1);
                    }
                };
            let ms = t1.elapsed().as_millis();
            let audio_s = samples.len() as f64 / RATE;
            let rtf = ms as f64 / 1000.0 / audio_s.max(0.001);
            println!(
                "{:<10} {:>3} chars  {:>5} ms  {:>5.1}s audio  RTF {:.2}",
                label,
                text.chars().count(),
                ms,
                audio_s,
                rtf
            );
        }
    }

    let (_, long) = cases[2];
    let first_sentence = long.split('.').next().unwrap_or(long);
    let t2 = Instant::now();
    if let Err(e) = engine.synthesize_with_options(first_sentence, Some("af_heart"), 1.0, 1.0, None)
    {
        eprintln!("tts_bench: synthesis failed on the first sentence: {e}");
        std::process::exit(1);
    }
    println!(
        "tts_bench: tta_ms={} (first sentence, {} chars)",
        t2.elapsed().as_millis(),
        first_sentence.chars().count()
    );
    println!(
        "tts_bench: provider={} (what the session ended on)",
        engine.backend().provider
    );
}

/// The engine's load is async only because its downloader is; nothing here
/// downloads, so one current-thread runtime is enough and the example does not
/// pay for a second one.
fn tts_backend_blocking_load(
    model: &std::path::Path,
    voices: &std::path::Path,
    decision: tts_backend::Decision,
) -> Result<(kokoro_micro::TtsEngine, tts_backend::Decision), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))?;
    runtime.block_on(async move {
        let model = model.to_str().unwrap_or_default();
        let voices = voices.to_str().unwrap_or_default();
        match kokoro_micro::TtsEngine::on_device(model, voices, decision.device()).await {
            Ok(engine) => Ok((engine, decision)),
            Err(e) => {
                // Same rule the app's loader has: a device asked for by name
                // that cannot come up is reported, and the CPU arm is what a
                // reader is offered instead. A benchmark that silently measured
                // the CPU under `--backend metal` would record a verdict about
                // the wrong device.
                let landed = decision.landed(Some(e.clone()));
                if landed.backend == decision.backend {
                    return Err(e);
                }
                eprintln!("tts_bench: device: {e}");
                let engine =
                    kokoro_micro::TtsEngine::on_device(model, voices, landed.device()).await?;
                Ok((engine, landed))
            }
        }
    })
}
