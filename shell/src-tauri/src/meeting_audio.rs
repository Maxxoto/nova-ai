//! The meeting's timeline: two sources in, the blocks the recorder reads out.
//!
//! [`crate::mixer::TimelineMixer`] is the arithmetic — downmix, resample, a
//! soft-limited sum. This module is the wiring: a meeting has a microphone block
//! and a system-audio block arriving from two different threads at two device
//! rates, and the recorder reads one 16 kHz mono stream. Without this, the
//! mixer had no caller and the capture pushed the microphone straight through, so
//! half of every call was missing from the transcript.
//!
//! A meeting with no system audio (Screen Recording refused, no display, older
//! macOS) still records: [`MeetingAudio::microphone_only`] feeds the timeline the
//! silence the other side would have been, so the recorder receives the
//! microphone at the same rate and the note is not empty while it says why.

use crate::mixer::{MixedBlock, TimelineMixer};
use crate::voice::TARGET_RATE;

/// One meeting's audio, whichever sides it can hear.
pub struct MeetingAudio {
    timeline: TimelineMixer,
    silent_system: bool,
}

impl MeetingAudio {
    /// A timeline for a microphone at `microphone_rate` and a tap at
    /// `system_rate`, both in Hz as the devices report them.
    pub fn new(microphone_rate: u32, system_rate: u32) -> Self {
        Self {
            timeline: TimelineMixer::new(microphone_rate, system_rate),
            silent_system: false,
        }
    }

    /// A timeline for a meeting that hears only the microphone.
    ///
    /// The missing side is pushed as silence of the same length, so the mixed
    /// stream keeps the microphone's timing instead of stallng in the mixer
    /// waiting for audio that will never arrive.
    pub fn microphone_only(microphone_rate: u32) -> Self {
        Self {
            timeline: TimelineMixer::new(microphone_rate, microphone_rate),
            silent_system: true,
        }
    }

    /// Whether this meeting is hearing the other side of the call.
    pub fn hears_system_audio(&self) -> bool {
        !self.silent_system
    }

    /// Whether the call's side has been written off: the tap opened and the
    /// other side of the meeting has said nothing for longer than the timeline
    /// waits for it. From here the meeting is recording the microphone alone,
    /// and the state that reports which sides are heard should say so rather
    /// than claim a call it has never heard a word of.
    pub fn gave_up_on_system(&self) -> bool {
        !self.silent_system && self.timeline.gave_up_on_system()
    }

    /// Whether the call has said nothing long enough that the state should stop
    /// claiming it.
    ///
    /// A different question from [`Self::gave_up_on_system`], and a longer
    /// bound: that one is how long the mixer waits, this one is what a person
    /// reads on the panel. A conversational pause is not a missing permission
    /// (review, PR #137 review 11:25 UTC, finding 3).
    pub fn call_has_gone_quiet(&self) -> bool {
        !self.silent_system && self.timeline.has_been_quiet_for(crate::mixer::CALL_QUIET_SAMPLES)
    }

    /// One block of mono microphone samples at the device rate; returns every
    /// mixed block the timeline can now hand the recorder.
    pub fn push_microphone_blocks(&mut self, samples: &[f32]) -> Vec<MixedBlock> {
        self.timeline.push_microphone(samples);
        if self.silent_system {
            let silence = vec![0.0f32; samples.len()];
            self.timeline.push_system_audio(&silence, 1);
        }
        self.timeline.drain_mixed()
    }

    /// One block of mono microphone samples at the device rate; returns every
    /// mixed block the timeline can now hand the recorder.
    pub fn push_microphone(&mut self, samples: &[f32]) -> Vec<f32> {
        self.push_microphone_blocks(samples)
            .into_iter()
            .flat_map(|block| block.samples)
            .collect()
    }

    /// One block of system audio as it came off the stream: interleaved frames
    /// at the tap's rate; returns every mixed block ready for the recorder.
    pub fn push_system_blocks(&mut self, frames: &[f32], channels: usize) -> Vec<MixedBlock> {
        if self.silent_system {
            return Vec::new();
        }
        self.timeline.push_system_audio(frames, channels);
        self.timeline.drain_mixed()
    }

    /// One block of system audio as it came off the stream: interleaved frames
    /// at the tap's rate; returns every mixed block ready for the recorder.
    pub fn push_system(&mut self, frames: &[f32], channels: usize) -> Vec<f32> {
        self.push_system_blocks(frames, channels)
            .into_iter()
            .flat_map(|block| block.samples)
            .collect()
    }

    /// How many 16 kHz samples this timeline has emitted.
    pub fn emitted(&self) -> usize {
        self.timeline.emitted()
    }

    /// Everything still buffered, as one last block. Called when the meeting
    /// stops, so the seconds held back while the timeline waited for a side are
    /// transcribed instead of dropped.
    pub fn release(&mut self) -> Vec<f32> {
        self.release_blocks()
            .into_iter()
            .flat_map(|block| block.samples)
            .collect()
    }

    /// The buffered tail with the energy each side carried.
    pub fn release_blocks(&mut self) -> Vec<MixedBlock> {
        self.timeline.release_mixed()
    }
}

/// The one 16 kHz rate the recorder reads, re-exported so a caller does not have
/// to reach into `voice` to say what a block is.
pub const TIMELINE_RATE: u32 = TARGET_RATE;

/// A block of `len` samples at `rate` holding one frequency, the fixture the
/// timeline tests assert against.
#[cfg(test)]
fn tone(len: usize, frequency: f32, rate: u32) -> Vec<f32> {
    (0..len)
        .map(|i| {
            let phase = std::f32::consts::TAU * frequency * i as f32 / rate as f32;
            phase.sin() * 0.5
        })
        .collect()
}

#[cfg(test)]
fn interleave(left: &[f32], right: &[f32]) -> Vec<f32> {
    left.iter()
        .zip(right.iter())
        .flat_map(|(l, r)| [*l, *r])
        .collect()
}

#[cfg(test)]
fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer;

    #[test]
    fn meeting_timeline_carries_both_sides() {
        // R2: the microphone and the other side of the call land on one 16 kHz
        // timeline, in order, instead of the microphone alone.
        let mic = tone(4_800, 1_000.0, 48_000); // 100 ms of the room
        let call = tone(4_800, 2_000.0, 48_000); // 100 ms of the call
        let system = interleave(&call, &call); // stereo, as ScreenCaptureKit sends it

        let mut audio = MeetingAudio::new(48_000, 48_000);
        assert!(
            audio.push_microphone(&mic).is_empty(),
            "the timeline must not advance on half a moment"
        );
        let mixed = audio.push_system(&system, 2);

        // One block in from each side, one 16 kHz block out.
        assert_eq!(mixed.len(), 1_600);
        assert_eq!(audio.emitted(), 1_600);

        // Both sides are in it: the block is exactly the mixer over the two
        // resampled sides, which no microphone-only path can produce.
        let mut mic_cursor = 0.0;
        let mut system_cursor = 0.0;
        let mic_16k = mixer::resample(&mic, 48_000, 16_000, &mut mic_cursor);
        let call_mono = mixer::downmix(&system, 2);
        let system_16k = mixer::resample(&call_mono, 48_000, 16_000, &mut system_cursor);
        assert_eq!(mixed, mixer::mix(&mic_16k, &system_16k));

        // The call alone is audible in the block, not just summed away: the
        // call's tone contributes energy the microphone does not have.
        let mic_only = mixer::mix(&mic_16k, &vec![0.0; system_16k.len()]);
        assert!(
            energy(&mixed) > energy(&mic_only),
            "the other side must add energy, mixed={} mic_only={}",
            energy(&mixed),
            energy(&mic_only)
        );

        // And it is a timeline, not a one-shot: the next microphone block comes
        // out once the call delivers its next block.
        let next_mic = tone(4_800, 1_000.0, 48_000);
        assert!(audio.push_microphone(&next_mic).is_empty());
        let next_call = tone(4_800, 2_000.0, 48_000);
        let next = audio.push_system(&interleave(&next_call, &next_call), 2);
        assert_eq!(next.len(), 1_600);
        assert_eq!(audio.emitted(), 3_200);
    }

    #[test]
    fn a_call_side_that_says_nothing_is_written_off_but_the_room_is_kept() {
        // The reproduction end to end at this level: the tap opened (so this is
        // not the microphone-only path) and then delivered nothing, which is what
        // put 44 bytes in every `audio.wav` since 2026-12-11.
        let mut audio = MeetingAudio::new(48_000, 48_000);
        assert!(audio.hears_system_audio(), "the tap opened");
        let mut released: Vec<f32> = Vec::new();
        for _ in 0..30 {
            released.extend(audio.push_microphone(&tone(4_800, 1_000.0, 48_000)));
        }
        assert!(
            audio.gave_up_on_system(),
            "a call side that never speaks must be written off"
        );
        assert!(
            audio.hears_system_audio(),
            "the tap is still open, only quiet"
        );
        assert!(energy(&released) > 0.0, "the room reached the recorder");
        assert!(
            !audio.release().is_empty(),
            "and the held tail came with it"
        );
    }

    #[test]
    fn the_call_speaking_again_ends_the_write_off() {
        // The timeline writes the call off after two seconds of nothing; the
        // other person joining ends that, and the state says both sides again.
        let mut audio = MeetingAudio::new(48_000, 48_000);
        // 20 s of the room, the call silent: past the state's quiet bound.
        for _ in 0..200 {
            let _ = audio.push_microphone(&tone(4_800, 1_000.0, 48_000));
        }
        assert!(audio.gave_up_on_system(), "the call said nothing");
        assert!(audio.call_has_gone_quiet(), "long enough for the state to say so");

        let call = tone(4_800, 2_000.0, 48_000);
        let _ = audio.push_system(&interleave(&call, &call), 2);
        assert!(
            !audio.gave_up_on_system(),
            "the call speaking again ends the write-off"
        );
        assert!(
            !audio.call_has_gone_quiet(),
            "and the state says both sides again"
        );
        assert!(audio.hears_system_audio(), "and the tap is still open");
    }

    #[test]
    fn a_pause_between_sentences_is_not_the_state_writing_the_call_off() {
        // Review, PR #137 review 11:25 UTC, finding 3: five seconds of the room
        // alone is an ordinary pause, and the state must keep saying both sides
        // through it. 50 blocks of 4,800 at this test's 48 kHz resample to
        // 80,000 on the 16 kHz timeline — five seconds, a third of
        // `CALL_QUIET_SAMPLES`, not on the bound (review 11:52 UTC, finding 4).
        let mut audio = MeetingAudio::new(48_000, 48_000);
        for _ in 0..50 {
            let _ = audio.push_microphone(&tone(4_800, 1_000.0, 48_000));
        }
        assert!(!audio.call_has_gone_quiet(), "a pause is not a permission");
    }

    #[test]
    fn microphone_only_still_emits_the_room() {
        // The refused-tap path (R3) must still record: the recorder reads the
        // microphone, at the timeline's rate, with no tap at all.
        let mic = tone(4_800, 1_000.0, 48_000);
        let mut audio = MeetingAudio::microphone_only(48_000);
        assert!(!audio.hears_system_audio());
        let blocks = audio.push_microphone(&mic);
        assert_eq!(blocks.len(), 1_600);
        assert_eq!(audio.emitted(), 1_600);
        assert!(energy(&blocks) > 0.0, "the room must still be audible");
        assert_eq!(TIMELINE_RATE, 16_000);
    }
}
