//! Verification probe: the real model, reading a recording through the
//! recorder's own pipeline.
//!
//! Not a product binary. The device probes (`meeting_probe`) need a microphone
//! and a granted system-audio tap; this one needs neither — it feeds a known
//! speech file into `MeetingRecorder` the way a meeting feeds captured audio, so
//! "does a meeting's transcript contain words the model heard" can be answered
//! on a machine whose permissions say no.
//!
//! Usage: cargo run --example meeting_model_probe -- <speech.f32> [model.ggml]

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use nova_shell::meeting_recorder;
use nova_shell::voice;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

fn main() {
    let speech = std::env::args()
        .nth(1)
        .expect("a raw f32 16 kHz mono speech file");
    let model = std::env::args().nth(2).map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").expect("HOME");
        PathBuf::from(home).join("Library/Application Support/com.ruoxi.shell/models/ggml-base-q5_1.bin")
    });
    let bytes = std::fs::read(&speech).expect("speech file");
    let samples: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    println!(
        "probe: {} samples ({:.2} s) through the meeting recorder, model {}",
        samples.len(),
        samples.len() as f32 / 16_000.0,
        model.display()
    );

    let dir = std::env::temp_dir().join(format!("ruoxi-model-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("probe dir");

    let decode = model.clone();
    let transcribe: meeting_recorder::Transcribe = Box::new(move |window: &[f32]| {
        voice::transcribe_with(&decode, window).unwrap_or_else(|e| {
            eprintln!("probe: decode failed: {e}");
            String::new()
        })
    });
    let mut recorder = meeting_recorder::MeetingRecorder::start(
        &dir,
        "probe",
        "Model probe".to_string(),
        now_ms(),
        transcribe,
    )
    .expect("recorder");

    // Captured audio arrives in ~100 ms blocks; the recorder cuts its own
    // windows from them.
    let started = std::time::Instant::now();
    for block in samples.chunks(1_600) {
        recorder.push_audio(block).expect("audio");
    }
    let pushed = started.elapsed();
    println!("probe: pushed in {pushed:?} — the model never held the capture path");

    let record = recorder
        .stop(now_ms())
        .expect("a stop returns the record");
    println!(
        "probe: audio_bytes {}, transcript_chunks {}, duration {:.2}s",
        record.audio_bytes, record.transcript_chunks, record.duration_seconds
    );
    let transcript = dir
        .join("meetings")
        .join(&record.id)
        .join("transcript.jsonl");
    let lines = std::fs::read_to_string(&transcript).unwrap_or_default();
    for line in lines.lines() {
        println!("  {line}");
    }
    println!("probe: store kept at {}", dir.display());
}
