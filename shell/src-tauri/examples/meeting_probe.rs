//! Reproduction probe: does a meeting record and transcribe anything?
//!
//! Not a product binary and not shipped: it drives the same seams the tray does
//! — `voice::Recording` for the microphone, `meeting_capture::start` for the
//! whole meeting (microphone plus the ScreenCaptureKit tap, mixed into one
//! timeline, windowed by `meeting_recorder`) — and runs every window through the
//! same whisper engine `voice::transcribe` uses, so "the meeting transcribed
//! nothing" can be answered with numbers instead of a guess.
//!
//! Usage: cargo run --example meeting_probe -- [seconds] [model.ggml]
//!
//! Model resolution: the second argument, else `$RUOXI_STT_MODEL`, else the
//! shipped `ggml-base-q5_1.bin` in the app data dir, else windows are counted
//! without a decode.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_shell::meeting_capture;
use nova_shell::meeting_recorder;
use nova_shell::voice;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt()
}

fn model_path() -> Option<PathBuf> {
    if let Some(arg) = std::env::args().nth(2) {
        return Some(PathBuf::from(arg));
    }
    if let Some(env) = std::env::var_os("RUOXI_STT_MODEL") {
        return Some(PathBuf::from(env));
    }
    let home = std::env::var_os("HOME")?;
    let candidate = PathBuf::from(home)
        .join("Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin");
    candidate.exists().then_some(candidate)
}

fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(6);
    let span = Duration::from_secs(seconds);
    let model = model_path();
    println!(
        "probe: {seconds}s, model {}",
        model
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none (windows counted, not decoded)".to_string())
    );

    println!("== 1. microphone alone (voice::Recording, the PTT device path) ==");
    match voice::Recording::start() {
        Ok(recording) => {
            std::thread::sleep(span);
            let samples = recording.stop();
            println!(
                "mic: {} samples ({:.2}s), rms {:.4}",
                samples.len(),
                samples.len() as f32 / 16_000.0,
                rms(&samples)
            );
        }
        Err(e) => println!("mic: REFUSED — {e}"),
    }

    println!("== 2. one meeting end to end (meeting_capture::start) ==");
    let dir = std::env::temp_dir().join(format!("ruoxi-meeting-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("probe dir");

    let windows = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let loud = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (heard, heard_loud) = (
        std::sync::Arc::clone(&windows),
        std::sync::Arc::clone(&loud),
    );
    let decode = model.clone();
    let transcribe: meeting_recorder::Transcribe = Box::new(move |window: &[f32]| {
        heard.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if rms(window) > 0.001 {
            heard_loud.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        match decode.as_ref() {
            Some(path) => voice::transcribe_with(path, window).unwrap_or_else(|e| {
                eprintln!("probe: decode failed: {e}");
                String::new()
            }),
            None => String::new(),
        }
    });

    let recorder = meeting_recorder::MeetingRecorder::start(
        &dir,
        meeting_capture::MANUAL_RULE,
        "Probe".to_string(),
        now_ms(),
        transcribe,
    )
    .expect("recorder");
    meeting_recorder::install(recorder).expect("install");

    match meeting_capture::start() {
        Ok(capture) => {
            meeting_recorder::set_sources(
                meeting_recorder::MeetingSources::from_hears_system_audio(
                    capture.hears_system_audio(),
                ),
            );
            println!(
                "meeting: capture opened, hears_system_audio={}",
                capture.hears_system_audio()
            );
            std::thread::sleep(span);
            capture.stop();
        }
        Err(e) => println!("meeting: REFUSED — {e}"),
    }
    match meeting_recorder::stop_active(now_ms()) {
        Some(Ok(record)) => println!(
            "meeting: id {}, audio_bytes {}, transcript_chunks {}, duration {:.2}s",
            record.id, record.audio_bytes, record.transcript_chunks, record.duration_seconds
        ),
        other => println!("meeting: close failed — {other:?}"),
    }
    println!(
        "meeting: windows offered = {}, of those audible = {}",
        windows.load(std::sync::atomic::Ordering::SeqCst),
        loud.load(std::sync::atomic::Ordering::SeqCst)
    );
    if let Ok(entries) = std::fs::read_dir(dir.join("meetings")) {
        for entry in entries.flatten() {
            let audio = std::fs::metadata(entry.path().join("audio.wav"))
                .map(|m| m.len())
                .unwrap_or(0);
            let transcript =
                std::fs::read_to_string(entry.path().join("transcript.jsonl")).unwrap_or_default();
            println!(
                "meeting: {} audio.wav {} bytes, transcript.jsonl {} lines",
                entry.file_name().to_string_lossy(),
                audio,
                transcript.lines().count()
            );
            for line in transcript.lines().take(6) {
                println!("  {line}");
            }
        }
    }
    println!("probe: store kept at {}", dir.display());
}
