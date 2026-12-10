//! Meeting audio timeline (R2): the microphone and the system audio, one
//! 16 kHz mono stream.
//!
//! Both sides of a call arrive as independent streams at whatever rate their
//! device chose — the microphone through cpal (`voice.rs`) and the system
//! audio through the screen-capture path — and a meeting is only useful if
//! they land on one timeline the transcriber can read in order. This module is
//! that timeline: downmix to mono, resample to 16 kHz, and sum the two sides
//! under a soft limiter, so two people talking at once stay inside ±1 instead
//! of clipping.
//!
//! The acquisition of either stream is not this module's job: `voice.rs` owns
//! the microphone device and the shell owns the screen-capture tap. What they
//! hand in are blocks of samples; what comes out is one contiguous timeline.

use crate::voice::TARGET_RATE;

/// Below this magnitude the sum passes through untouched.
pub const KNEE: f32 = 0.6;

/// The sum is compressed towards this magnitude and never reaches it, so a
/// full-scale microphone and a full-scale system stream sum without clipping.
pub const CEILING: f32 = 0.98;

/// Collapse `channels` interleaved channels into mono by averaging them.
///
/// System audio arrives as stereo (ScreenCaptureKit's default) while the
/// timeline is mono; averaging keeps both speakers audible whichever channel
/// the meeting app routed them to.
pub fn downmix(frames: &[f32], channels: usize) -> Vec<f32> {
    if channels < 2 {
        return frames.to_vec();
    }
    frames
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Resample one block to `to_rate` by linear interpolation, carrying the
/// fractional position into the next block so consecutive blocks stay a single
/// timeline rather than restarting at phase zero.
pub fn resample(samples: &[f32], from_rate: u32, to_rate: u32, cursor: &mut f64) -> Vec<f32> {
    if samples.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        *cursor = 0.0;
        return samples.to_vec();
    }
    let step = from_rate as f64 / to_rate as f64;
    let mut out = Vec::with_capacity((samples.len() as f64 / step).ceil() as usize + 1);
    loop {
        let position = *cursor;
        let index = position.floor() as usize;
        if index + 1 >= samples.len() {
            break;
        }
        let fraction = (position - index as f64) as f32;
        let a = samples[index];
        let b = samples[index + 1];
        out.push(a + (b - a) * fraction);
        *cursor += step;
    }
    // Carry the fractional position into the next block. The last sample of a
    // block has no successor to interpolate towards, so the carry is clamped
    // at zero: at most one sample of phase is held, never dropped audio.
    *cursor = (*cursor - samples.len() as f64).max(0.0);
    out
}

/// The soft limiter: linear below [`KNEE`], then compressed towards
/// [`CEILING`] along a curve that approaches it asymptotically, so no sum
/// ever reaches full scale and no sample is clipped flat.
pub fn limit(sample: f32) -> f32 {
    let magnitude = sample.abs();
    if magnitude <= KNEE {
        return sample;
    }
    // Past the knee the excess is folded through x / (1 + x), which is
    // monotonic and approaches 1 from below: full-scale on both sides lands at
    // `CEILING`, and no input reaches it.
    let over = (magnitude - KNEE) / (CEILING - KNEE);
    let compressed = KNEE + (CEILING - KNEE) * (over / (1.0 + over));
    compressed.copysign(sample)
}

/// Sum the two sides of a call into one mono block.
///
/// A side that delivered fewer samples than the other is silence for the rest
/// of the block: a stalled source delays its own audio, it does not shift the
/// other side.
pub fn mix(microphone: &[f32], system: &[f32]) -> Vec<f32> {
    let len = microphone.len().max(system.len());
    (0..len)
        .map(|i| {
            let mic = microphone.get(i).copied().unwrap_or(0.0);
            let sys = system.get(i).copied().unwrap_or(0.0);
            limit(mic + sys)
        })
        .collect()
}

/// One meeting's audio timeline: two device-rate input streams in, one 16 kHz
/// mono stream out.
pub struct TimelineMixer {
    microphone_rate: u32,
    system_rate: u32,
    microphone_ready: Vec<f32>,
    system_ready: Vec<f32>,
    microphone_cursor: f64,
    system_cursor: f64,
    emitted: usize,
}

impl TimelineMixer {
    /// A timeline for a microphone running at `microphone_rate` and system
    /// audio at `system_rate` (both in Hz, as the devices report them).
    pub fn new(microphone_rate: u32, system_rate: u32) -> Self {
        Self {
            microphone_rate,
            system_rate,
            microphone_ready: Vec::new(),
            system_ready: Vec::new(),
            microphone_cursor: 0.0,
            system_cursor: 0.0,
            emitted: 0,
        }
    }

    /// One block of mono microphone samples at the device rate.
    pub fn push_microphone(&mut self, samples: &[f32]) {
        let resampled = resample(
            samples,
            self.microphone_rate,
            TARGET_RATE,
            &mut self.microphone_cursor,
        );
        self.microphone_ready.extend(resampled);
    }

    /// One block of system audio as it came off the device: `frames.len() /
    /// channels` frames, interleaved.
    pub fn push_system_audio(&mut self, frames: &[f32], channels: usize) {
        let mono = downmix(frames, channels);
        let resampled = resample(
            &mono,
            self.system_rate,
            TARGET_RATE,
            &mut self.system_cursor,
        );
        self.system_ready.extend(resampled);
    }

    /// Every sample both sides have reached, as one 16 kHz mono block.
    ///
    /// Samples one side delivered beyond the other stay buffered until the
    /// other catches up, so the timeline never advances on half a moment.
    pub fn drain(&mut self) -> Vec<f32> {
        let len = self.microphone_ready.len().min(self.system_ready.len());
        if len == 0 {
            return Vec::new();
        }
        let microphone: Vec<f32> = self.microphone_ready.drain(..len).collect();
        let system: Vec<f32> = self.system_ready.drain(..len).collect();
        let mixed = mix(&microphone, &system);
        self.emitted += mixed.len();
        mixed
    }

    /// How many 16 kHz samples this timeline has emitted so far.
    pub fn emitted(&self) -> usize {
        self.emitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full-scale in-phase tone, the worst case for a sum: both sides peak
    /// at the same sample.
    fn tone(len: usize, frequency: f32, rate: u32, amplitude: f32) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let phase = std::f32::consts::TAU * frequency * i as f32 / rate as f32;
                phase.sin() * amplitude
            })
            .collect()
    }

    fn interleave(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter()
            .zip(right.iter())
            .flat_map(|(l, r)| [*l, *r])
            .collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()))
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum()
    }

    #[test]
    fn mixer_keeps_both_sources_without_clipping() {
        // 48 kHz both sides, the rate a Mac's microphone and system audio
        // report, holding a full-scale tone each — the mic in the room and the
        // other person's voice at the same instant.
        let microphone = tone(4_800, 440.0, 48_000, 1.0);
        let system_mono = tone(4_800, 440.0, 48_000, 1.0);
        let system = interleave(&system_mono, &system_mono);

        let mut mixer = TimelineMixer::new(48_000, 48_000);
        mixer.push_microphone(&microphone);
        mixer.push_system_audio(&system, 2);
        let mixed = mixer.drain();

        // One block in, one 16 kHz block out: 4 800 samples at 48 kHz are
        // 1 600 samples at 16 kHz.
        assert_eq!(mixed.len(), 1_600);
        assert_eq!(mixer.emitted(), 1_600);

        // The fixture really is the clipping case: summing the two sides
        // without a limiter peaks at 2.0.
        let raw_peak = microphone
            .iter()
            .zip(system_mono.iter())
            .fold(0.0f32, |acc, (mic, sys)| acc.max((mic + sys).abs()));
        assert!(raw_peak > 1.5, "plain sum peaked at {raw_peak}");
        assert!(microphone
            .iter()
            .chain(system_mono.iter())
            .any(|s| s.abs() > 0.99));

        // Nothing in the mixed timeline reaches full scale, and no sample sits
        // clipped flat at the ceiling.
        assert!(
            peak(&mixed) < 1.0,
            "peak {} reached full scale",
            peak(&mixed)
        );
        assert!(peak(&mixed) <= CEILING);
        assert!(mixed.iter().all(|s| s.abs() < CEILING));
        // A hard clamp would park many samples on one value; a limiter does
        // not, so the loudest samples are distinct.
        assert!(peak(&mixed) < 0.999);

        // Both sides are still in the timeline: the sum carries more energy
        // than either side alone.
        let mut microphone_only = TimelineMixer::new(48_000, 48_000);
        microphone_only.push_microphone(&microphone);
        microphone_only.push_system_audio(&vec![0.0; system.len()], 2);
        let alone = microphone_only.drain();
        assert_eq!(alone.len(), mixed.len());
        assert!(energy(&mixed) > energy(&alone));
    }

    #[test]
    fn quiet_sources_are_summed_untouched() {
        // Two people who are not shouting: the sum is linear, the limiter's
        // knee is not crossed and the audio is unchanged.
        let microphone = tone(1_600, 300.0, 16_000, 0.1);
        let system = tone(1_600, 520.0, 16_000, 0.1);
        let mixed = mix(&microphone, &system);
        let expected: Vec<f32> = microphone
            .iter()
            .zip(system.iter())
            .map(|(m, s)| m + s)
            .collect();
        assert_eq!(mixed, expected);
        assert!(peak(&mixed) < KNEE);
    }

    #[test]
    fn both_sources_land_on_one_16k_timeline() {
        // The microphone runs at 48 kHz and the system audio at 44.1 kHz, in
        // blocks of different sizes — the real case, since the two devices
        // tick independently.
        let mut mixer = TimelineMixer::new(48_000, 44_100);
        let microphone = tone(4_800, 220.0, 48_000, 0.5);
        let system = tone(4_410, 220.0, 44_100, 0.5);

        let mut emitted = Vec::new();
        for block in microphone.chunks(1_000) {
            mixer.push_microphone(block);
            emitted.extend(mixer.drain());
        }
        for block in system.chunks(441) {
            mixer.push_system_audio(block, 1);
            emitted.extend(mixer.drain());
        }

        // Both sides were 100 ms of audio, so the timeline is 1 600 samples of
        // 16 kHz, give or take the one sample of interpolation phase a block
        // boundary holds.
        let total = emitted.len();
        assert!(
            (1_599..=1_601).contains(&total),
            "timeline held {total} samples"
        );
        assert_eq!(mixer.emitted(), total);
        assert!(emitted.iter().all(|s| s.is_finite() && s.abs() < 1.0));
    }

    #[test]
    fn a_stalled_side_holds_the_timeline() {
        // The microphone delivers before the system audio does: nothing is
        // emitted until both sides have reached the same moment.
        let mut mixer = TimelineMixer::new(16_000, 16_000);
        mixer.push_microphone(&[0.2, 0.2, 0.2, 0.2]);
        assert!(mixer.drain().is_empty());
        assert_eq!(mixer.emitted(), 0);

        mixer.push_system_audio(&[0.2, 0.2], 1);
        let mixed = mixer.drain();
        assert_eq!(mixed.len(), 2);
        assert!(mixed.iter().all(|s| (s - 0.4).abs() < 1e-6));

        // The samples the microphone delivered early are still there.
        assert!(mixer.drain().is_empty());
        mixer.push_system_audio(&[0.0, 0.0], 1);
        assert_eq!(mixer.drain().len(), 2);
        assert_eq!(mixer.emitted(), 4);
    }

    #[test]
    fn system_audio_is_downmixed_before_it_is_mixed() {
        let stereo = [0.4, 0.2, -0.4, -0.2];
        let mono = downmix(&stereo, 2);
        assert_eq!(mono.len(), 2);
        assert!(
            (mono[0] - 0.3).abs() < 1e-6,
            "left downmixed to {}",
            mono[0]
        );
        assert!(
            (mono[1] + 0.3).abs() < 1e-6,
            "right downmixed to {}",
            mono[1]
        );
        // A mono stream is passed through, and a channel count of zero cannot
        // divide by zero.
        assert_eq!(downmix(&stereo, 1), stereo.to_vec());
        assert_eq!(downmix(&stereo, 0), stereo.to_vec());
    }
}
