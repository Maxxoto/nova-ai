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

/// How much one side may buffer while the other has delivered nothing before
/// the timeline stops waiting for it: two seconds at 16 kHz.
///
/// A source that opened and then says nothing — a system-audio tap that is
/// granted and never delivers, a device another app has taken — must not hold
/// the other side hostage. Waiting on it forever is not patience, it is a
/// meeting that records 44 bytes and transcribes nothing while both the tray
/// and the panel report that it is recording.
pub const STARVATION_SAMPLES: usize = 32_000;

/// A block of the call whose peak is below this is the call not speaking: a
/// voice is orders of magnitude above it, and a tap that is open without the
/// permission behind it delivers exact zeros.
pub const CALL_SPEAKING_PEAK: f32 = 0.001;

/// How long the call may say nothing before the *state* stops claiming it:
/// fifteen seconds at 16 kHz.
///
/// Longer than [`STARVATION_SAMPLES`] on purpose. That bound answers a mixing
/// question — how long may one side hold the other — and two seconds is the
/// right answer. This one answers a question a person reads on screen: is the
/// call being heard at all, or is the permission missing. A conversational
/// pause is neither, and using the mixing bound here made every ordinary pause
/// flip the panel to "Microphone only — allow Screen Recording" and back,
/// logging and calling `set_sources` on each flap (review, PR #137 review
/// 11:25 UTC, finding 3).
pub const CALL_QUIET_SAMPLES: usize = 240_000;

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

/// One block of the mixed timeline and the energy each side put into it.
#[derive(Debug, Clone, PartialEq)]
pub struct MixedBlock {
    pub samples: Vec<f32>,
    /// Sum of squared amplitudes from the microphone side.
    pub microphone_energy: f64,
    /// Sum of squared amplitudes from the call (system audio) side.
    pub call_energy: f64,
}

impl MixedBlock {
    /// Which side of the call dominates this block; an empty block is the room.
    pub fn source(&self) -> crate::meeting_session::TranscriptSource {
        if self.call_energy > self.microphone_energy {
            crate::meeting_session::TranscriptSource::Call
        } else {
            crate::meeting_session::TranscriptSource::Microphone
        }
    }
}

fn block_energy(samples: &[f32]) -> f64 {
    samples
        .iter()
        .map(|sample| f64::from(*sample) * f64::from(*sample))
        .sum()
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
    /// Where in the timeline the call last said something audible. A meeting
    /// that started before the other person joined hears them from the moment
    /// they speak, so the write-off is read from this rather than remembered.
    call_last_spoke: usize,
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
            call_last_spoke: 0,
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
    ///
    /// A block the call is actually speaking in ends the write-off: the tap was
    /// quiet, it is not quiet now, and the state that says which sides a meeting
    /// hears follows the audio rather than the moment the timeline gave up.
    pub fn push_system_audio(&mut self, frames: &[f32], channels: usize) {
        let mono = downmix(frames, channels);
        if mono.iter().any(|sample| sample.abs() >= CALL_SPEAKING_PEAK) {
            self.call_last_spoke = self.position();
        }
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
    /// other catches up, so the timeline never advances on half a moment —
    /// until one side has gone quiet for [`STARVATION_SAMPLES`], at which point
    /// what the other side has is released with silence where the missing side
    /// would have been. A source that never delivers costs its own audio, never
    /// the whole meeting.
    pub fn drain(&mut self) -> Vec<f32> {
        self.drain_mixed()
            .into_iter()
            .flat_map(|block| block.samples)
            .collect()
    }

    /// Every block both sides have reached, with the energy each side carried,
    /// so the recorder can label the window with the side that spoke.
    pub fn drain_mixed(&mut self) -> Vec<MixedBlock> {
        let (microphone_len, system_len) = (self.microphone_ready.len(), self.system_ready.len());
        let len = match (microphone_len, system_len) {
            (microphone, 0) if microphone > STARVATION_SAMPLES => microphone,
            (0, system) if system > STARVATION_SAMPLES => system,
            (microphone, system) => microphone.min(system),
        };
        if len == 0 {
            return Vec::new();
        }
        // One side may be shorter than `len` on the starved path; `mix` reads a
        // side it does not have as silence, which is exactly the timeline the
        // missing source owed us.
        let microphone: Vec<f32> = self
            .microphone_ready
            .drain(..len.min(microphone_len))
            .collect();
        let system: Vec<f32> = self.system_ready.drain(..len.min(system_len)).collect();
        let microphone_energy = block_energy(&microphone);
        let call_energy = block_energy(&system);
        let samples = mix(&microphone, &system);
        self.emitted += samples.len();
        vec![MixedBlock {
            samples,
            microphone_energy,
            call_energy,
        }]
    }

    /// How many 16 kHz samples this timeline has emitted so far.
    pub fn emitted(&self) -> usize {
        self.emitted
    }

    /// Whether the call's side of this timeline is written off right now: the
    /// microphone is being recorded and the other side has said nothing for
    /// longer than the timeline waits.
    ///
    /// Read from where the call last spoke, not remembered, so a meeting that
    /// started before the other person joined stops being written off the moment
    /// they speak — and a tap that delivers nothing but silence is written off
    /// the same way as one that delivers nothing at all.
    pub fn gave_up_on_system(&self) -> bool {
        self.has_been_quiet_for(STARVATION_SAMPLES)
    }

    /// Whether the call has said nothing for `quiet` samples of this timeline.
    ///
    /// One measure, two bounds: [`STARVATION_SAMPLES`] for the mixer's own wait
    /// and [`CALL_QUIET_SAMPLES`] for what the state reports, so the panel is
    /// not made to call an ordinary pause a missing permission.
    pub fn has_been_quiet_for(&self, quiet: usize) -> bool {
        self.position() > self.call_last_spoke + quiet
    }

    /// How far into the timeline this mixer has got: what it emitted plus what
    /// it is holding, so a source's silence is measured in audio, not in calls.
    fn position(&self) -> usize {
        self.emitted + self.microphone_ready.len().max(self.system_ready.len())
    }

    /// Everything still buffered, released as one last block: the tail a
    /// meeting owes the recorder when it stops between windows.
    ///
    /// A timeline that is waiting for a side keeps up to
    /// [`STARVATION_SAMPLES`] back; a meeting that stops during that wait used
    /// to drop the last seconds the person spoke, which is exactly the part
    /// they will look for in the transcript.
    pub fn release(&mut self) -> Vec<f32> {
        self.release_mixed()
            .into_iter()
            .flat_map(|block| block.samples)
            .collect()
    }

    /// The buffered tail as one source-labelled block, if there is any.
    pub fn release_mixed(&mut self) -> Vec<MixedBlock> {
        if self.microphone_ready.is_empty() && self.system_ready.is_empty() {
            return Vec::new();
        }
        let microphone = std::mem::take(&mut self.microphone_ready);
        let system = std::mem::take(&mut self.system_ready);
        let microphone_energy = block_energy(&microphone);
        let call_energy = block_energy(&system);
        let samples = mix(&microphone, &system);
        self.emitted += samples.len();
        vec![MixedBlock {
            samples,
            microphone_energy,
            call_energy,
        }]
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
    fn a_call_side_that_never_delivers_does_not_silence_the_meeting() {
        // The reproduction, without Apple in the loop: ScreenCaptureKit's tap
        // opened and then handed over nothing, which is what this Mac does since
        // 2026-12-11 (every recording since is a 44-byte `audio.wav` and an
        // empty transcript). The microphone kept delivering the whole time, and
        // the timeline held all of it waiting for a side that never spoke.
        let mut timeline = TimelineMixer::new(48_000, 48_000);
        let mut released: Vec<f32> = Vec::new();
        // 3 s of the room in 100 ms blocks, no system audio at all.
        for _ in 0..30 {
            timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
            released.extend(timeline.drain());
        }

        assert!(
            timeline.gave_up_on_system(),
            "a call side that delivers nothing must be written off"
        );
        assert!(
            timeline.emitted() >= STARVATION_SAMPLES,
            "the microphone must reach the recorder, emitted {}",
            timeline.emitted()
        );
        // And what came out is the microphone, not the silence that replaced it:
        // a timeline of zeros is still a meeting nobody can transcribe.
        assert!(
            energy(&released) > 0.0,
            "the room must be audible in what the timeline released"
        );
        assert!(peak(&released) > 0.3, "peak {}", peak(&released));

        // Half a second of waiting is not starvation: while the other side is
        // still inside the bound the two streams stay block-aligned.
        let mut patient = TimelineMixer::new(48_000, 48_000);
        patient.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
        assert!(patient.drain().is_empty());
        assert!(!patient.gave_up_on_system());
    }

    #[test]
    fn a_stopped_meeting_releases_what_the_timeline_was_holding() {
        // The other half of the wait: a meeting that ends while the timeline is
        // still holding a block for the missing side must hand that block over,
        // not take the last seconds of the call to disk with it.
        let mut timeline = TimelineMixer::new(48_000, 48_000);
        timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
        assert!(timeline.drain().is_empty(), "half a moment is still a wait");

        let tail = timeline.release();
        assert_eq!(tail.len(), 1_600, "the held block is one timeline block");
        assert!(energy(&tail) > 0.0, "and it is the room, not silence");
        assert_eq!(timeline.emitted(), 1_600);
        assert!(
            timeline.release().is_empty(),
            "a second release has nothing left"
        );
    }

    #[test]
    fn a_call_that_speaks_again_is_no_longer_written_off() {
        // The review's finding: a meeting started before the other person joined
        // wrote the call off after two seconds and said `MicrophoneOnly` for the
        // rest of it, even though their voice was captured and mixed from the
        // moment they spoke.
        let mut timeline = TimelineMixer::new(48_000, 48_000);
        for _ in 0..30 {
            timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
            let _ = timeline.drain();
        }
        assert!(timeline.gave_up_on_system(), "the tap said nothing");

        // They join: one block of the call, and the write-off is over.
        let call = tone(4_800, 220.0, 48_000, 0.3);
        timeline.push_system_audio(&interleave(&call, &call), 2);
        assert!(
            !timeline.gave_up_on_system(),
            "the call speaking again ends the write-off"
        );

        // A tap that is open without permission delivers zeros, and zeros are
        // still not the call speaking.
        for _ in 0..30 {
            timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
            timeline.push_system_audio(&vec![0.0f32; 9_600], 2);
            let _ = timeline.drain();
        }
        assert!(
            timeline.gave_up_on_system(),
            "silence from the tap does not count as the call speaking"
        );
    }

    #[test]
    fn an_ordinary_pause_is_not_the_state_writing_the_call_off() {
        // Review, PR #137 review 11:25 UTC, finding 3: the state reused the
        // mixer's two-second starvation bound, so a normal pause between
        // sentences flipped the panel to "Microphone only — allow Screen
        // Recording" and back, logging and calling `set_sources` on each flap.
        let mut timeline = TimelineMixer::new(48_000, 48_000);
        // 50 blocks of 4,800 at the test's 48 kHz resample to 80,000 on the
        // 16 kHz timeline: five seconds, a third of `CALL_QUIET_SAMPLES`, not on
        // the bound. The production threshold is that count at 16 kHz, fifteen
        // seconds (review 11:52 UTC, finding 4).
        for _ in 0..50 {
            timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
            let _ = timeline.drain();
        }
        assert!(
            timeline.gave_up_on_system(),
            "the mixer has stopped waiting for the call"
        );
        assert!(
            !timeline.has_been_quiet_for(CALL_QUIET_SAMPLES),
            "but five seconds of pause is not a missing permission"
        );

        // 20 s of nothing from the call is.
        for _ in 0..150 {
            timeline.push_microphone(&tone(4_800, 440.0, 48_000, 0.4));
            let _ = timeline.drain();
        }
        assert!(
            timeline.has_been_quiet_for(CALL_QUIET_SAMPLES),
            "twenty seconds of silence is the call not being heard"
        );

        // Speech ends it at once: the audio is the fact, not an elapsed timer.
        let call = tone(4_800, 220.0, 48_000, 0.3);
        timeline.push_system_audio(&interleave(&call, &call), 2);
        assert!(
            !timeline.has_been_quiet_for(CALL_QUIET_SAMPLES),
            "the call speaking again ends the quiet"
        );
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
