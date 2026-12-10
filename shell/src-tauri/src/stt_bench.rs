//! Measurement math and fixtures behind `examples/stt_bench.rs` (PRD
//! `gpu-speech-backend` R1, RFC-0012 §4.3).
//!
//! The example owns the process work — parse the arguments, load the model,
//! run the passes, print the report. This module owns the numbers it prints,
//! so they can be asserted in the library suite rather than trusted from a
//! run's terminal scrollback: percentiles, the real-time factor the backend
//! decision is made on, the process's resident bytes, and a WAV reader that
//! hands the engine 16 kHz mono samples whichever file the caller passes.

use std::path::Path;

/// Sample rate every STT path in this crate expects (`voice::TARGET_RATE`).
/// A clip at another rate is resampled here, not handed to the model raw.
pub const TARGET_RATE: u32 = 16_000;

/// The `p`-quantile of `values` (`0.0..=1.0`) by nearest rank on the sorted
/// sample. `None` for an empty sample, so a report cannot claim a p50 over
/// zero runs.
pub fn percentile(values: &[f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p = p.clamp(0.0, 1.0);
    let rank = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted.get(rank.min(sorted.len() - 1)).copied()
}

/// Real-time factor: wall time divided by the audio's own duration. Below
/// `1.0` is faster than real time, which is the number a continuous meeting
/// transcription lives inside. `None` when the clip has no duration.
pub fn real_time_factor(wall_ms: f64, audio_ms: f64) -> Option<f64> {
    if audio_ms <= 0.0 {
        return None;
    }
    Some(wall_ms / audio_ms)
}

/// Resident set size of this process in mebibytes, read the way
/// `examples/ram_probe.rs` reads it. The model's cost is the growth across the
/// first pass; RFC-0004 §4.7 bounds the whole process with the model loaded.
pub fn resident_mb() -> f64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    let Ok(out) = out else {
        return 0.0;
    };
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

/// Mono 16 kHz f32 samples from a RIFF/WAVE file. 16-bit PCM and 32-bit float
/// are the encodings this crate writes and the ones a fixture is recorded in;
/// anything else is an error rather than a silent reinterpretation. Channels
/// are averaged and another sample rate is resampled linearly, so the caller
/// measures the engine and not its own plumbing.
pub fn read_wav_mono_16k(path: &Path) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{}: not a RIFF/WAVE file", path.display()));
    }

    let mut fmt: Option<(u16, u16, u32, u16)> = None; // format, channels, rate, bits
    let mut data: Option<&[u8]> = None;
    let mut off = 12usize;
    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let size = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap()) as usize;
        let body = off + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " if body + 16 <= bytes.len() => {
                let field = |at: usize, n: usize| &bytes[body + at..body + at + n];
                let audio_format = u16::from_le_bytes(field(0, 2).try_into().unwrap());
                let channels = u16::from_le_bytes(field(2, 2).try_into().unwrap());
                let rate = u32::from_le_bytes(field(4, 4).try_into().unwrap());
                let bits = u16::from_le_bytes(field(14, 2).try_into().unwrap());
                fmt = Some((audio_format, channels, rate, bits));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        // Chunks are padded to an even length; the pad byte is not part of it.
        off = end.saturating_add(size & 1);
    }

    let (audio_format, channels, rate, bits) =
        fmt.ok_or_else(|| format!("{}: no fmt chunk", path.display()))?;
    let data = data.ok_or_else(|| format!("{}: no data chunk", path.display()))?;
    if channels == 0 {
        return Err(format!("{}: fmt declares zero channels", path.display()));
    }

    let bytes_per_sample = usize::from(bits / 8).max(1);
    let frame_bytes = bytes_per_sample * usize::from(channels);
    if frame_bytes == 0 || data.len() < frame_bytes {
        return Err(format!("{}: no samples in the data chunk", path.display()));
    }

    let mut mono: Vec<f32> = Vec::with_capacity(data.len() / frame_bytes);
    for frame in data.chunks_exact(frame_bytes) {
        let mut sum = 0.0f64;
        for ch in 0..usize::from(channels) {
            let s = &frame[ch * bytes_per_sample..(ch + 1) * bytes_per_sample];
            let sample = match (audio_format, bits) {
                (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / i16::MAX as f32,
                (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / i32::MAX as f32,
                (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (f, b) => {
                    return Err(format!(
                        "{}: unsupported WAV encoding (format {f}, {b}-bit)",
                        path.display()
                    ));
                }
            };
            sum += f64::from(sample);
        }
        mono.push((sum / f64::from(channels)) as f32);
    }

    if mono.is_empty() {
        return Err(format!("{}: no samples in the data chunk", path.display()));
    }
    Ok(resample_linear(&mono, rate, TARGET_RATE))
}

/// Linear resampling to `TARGET_RATE`. The capture path already downsamples
/// this way (`voice::Recording`); a benchmark fixture gets the same treatment
/// so the two cannot disagree about what a 3-second clip is.
fn resample_linear(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if samples.is_empty() || from == to || from == 0 {
        return samples.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let out_len = (samples.len() as f64 / ratio).floor() as usize;
    let last = samples.len() - 1;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let lo = pos.floor() as usize;
            let frac = (pos - lo as f64) as f32;
            let a = samples[lo.min(last)];
            let b = samples[(lo + 1).min(last)];
            a + (b - a) * frac
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &Path, format: u16, channels: u16, rate: u32, bits: u16, payload: &[u8]) {
        let block_align = channels * (bits / 8);
        let byte_rate = rate * u32::from(block_align);
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + payload.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&format.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        wav.extend_from_slice(payload);
        std::fs::write(path, wav).expect("write wav");
    }

    fn pcm16(samples: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
        }
        out
    }

    #[test]
    fn stt_bench_percentiles_report_the_distribution() {
        let wall = [10.0, 20.0, 30.0, 40.0, 50.0];
        assert_eq!(percentile(&wall, 0.5), Some(30.0));
        assert_eq!(percentile(&wall, 0.95), Some(50.0));
        assert_eq!(percentile(&wall, 0.0), Some(10.0));
        assert_eq!(
            percentile(&[], 0.5),
            None,
            "a p50 over zero runs is not a number"
        );
    }

    #[test]
    fn stt_bench_real_time_factor_is_wall_over_audio() {
        assert_eq!(real_time_factor(1500.0, 3000.0), Some(0.5));
        assert_eq!(real_time_factor(4000.0, 3000.0), Some(4000.0 / 3000.0));
        assert_eq!(real_time_factor(100.0, 0.0), None, "no duration, no ratio");
    }

    #[test]
    fn stt_bench_reads_a_mono_16k_clip_as_f32() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mono.wav");
        let given = [0.0f32, 0.25, -0.5, 0.75];
        write_wav(&path, 1, 1, TARGET_RATE, 16, &pcm16(&given));

        let got = read_wav_mono_16k(&path).expect("read");
        assert_eq!(got.len(), given.len());
        for (a, b) in got.iter().zip(given.iter()) {
            assert!((a - b).abs() < 0.001, "{a} vs {b}");
        }
    }

    #[test]
    fn stt_bench_downmixes_and_resamples_to_16k() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("stereo-32k.wav");
        // Eight frames of L=+0.5 / R=-0.5 at 32 kHz: a downmix of exactly zero,
        // half the frames once resampled to 16 kHz.
        let mut payload = Vec::new();
        for _ in 0..8 {
            payload.extend_from_slice(&pcm16(&[0.5])[..]);
            payload.extend_from_slice(&pcm16(&[-0.5])[..]);
        }
        write_wav(&path, 1, 2, 32_000, 16, &payload);

        let got = read_wav_mono_16k(&path).expect("read");
        assert_eq!(got.len(), 4, "8 frames at 32 kHz are 4 at 16 kHz");
        assert!(
            got.iter().all(|s| s.abs() < 0.001),
            "channels cancelled: {got:?}"
        );
    }

    #[test]
    fn stt_bench_rejects_a_missing_clip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let err = read_wav_mono_16k(&dir.path().join("absent.wav")).expect_err("no file");
        assert!(err.contains("absent.wav"), "{err}");
    }
}
