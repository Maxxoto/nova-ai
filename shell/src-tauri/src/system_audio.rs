//! The other side of a call: ScreenCaptureKit's system audio, as one stream.
//!
//! A meeting records two sides. The microphone comes through cpal
//! (`meeting_capture`); this module is the one that was missing — the audio the
//! meeting app plays, taken from ScreenCaptureKit rather than from a virtual
//! device or a second microphone.
//!
//! Two things are deliberate here:
//!
//! * **The shape is a value.** [`TapShape`] is what the tap asks Apple for —
//!   16 kHz, mono, our own output excluded — so what the stream was asked to be
//!   is a value a test can read, and a shape that would record this app's own
//!   voice is refused before any stream is opened.
//! * **The seam is a function.** [`TapFactory`] is how `meeting_capture` starts
//!   a tap, so the meeting's behaviour when the tap is refused, or when it stops,
//!   is proven by `cargo test --lib` with a stand-in. The Apple call itself can
//!   only be proven by a real call, and its evidence says so.
//!
//! The samples a tap produces are already mono 16 kHz — that is the point of the
//! shape — so nothing here resamples; [`crate::mixer`] still does, because the
//! microphone it joins arrived at its device rate.

use std::sync::mpsc::SyncSender;

use crate::voice::TARGET_RATE;

/// How many blocks a tap may queue ahead of the meeting before the oldest is
/// dropped: at 16 kHz a block is 100 ms, and eight of them is most of a second.
pub const QUEUE_BLOCKS: usize = 8;

/// The stream a meeting asks ScreenCaptureKit for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapShape {
    pub sample_rate: u32,
    pub channels: u16,
    /// Our own process's output is excluded, so the app never transcribes the
    /// answers it is speaking back into the room.
    pub excludes_own_output: bool,
}

impl TapShape {
    /// The shape a meeting records with: the timeline's own rate, mono, and not
    /// our own voice.
    pub const fn meeting() -> Self {
        Self {
            sample_rate: TARGET_RATE,
            channels: 1,
            excludes_own_output: true,
        }
    }

    /// A shape this module will open a stream for, or why it will not.
    ///
    /// Refusing here rather than in the Apple call is what makes the policy
    /// testable: a tap that would record this app's own audio is never asked for,
    /// on any macOS, whatever ScreenCaptureKit would have done with it.
    pub fn validated(self) -> Result<Self, String> {
        if self.sample_rate == 0 {
            return Err("a tap needs a sample rate".to_string());
        }
        if self.channels == 0 {
            return Err("a tap needs at least one channel".to_string());
        }
        if !self.excludes_own_output {
            return Err(
                "a tap that records this app's own output would transcribe itself".to_string(),
            );
        }
        Ok(self)
    }

    /// How many samples one block of `ms` milliseconds holds at this shape.
    pub fn frames_per_block(self, ms: u32) -> usize {
        (self.sample_rate as usize * ms as usize) / 1_000
    }
}

/// Where a running tap hands its blocks: mono f32 at [`TapShape::sample_rate`].
pub type TapSink = SyncSender<Vec<f32>>;

/// A tap that is running. Dropping it releases the stream, and [`stop`] is the
/// same teardown with the wait a meeting's stop wants.
///
/// [`stop`]: SystemAudioTap::stop
pub trait SystemAudioTap: Send {
    fn stop(self: Box<Self>);
}

/// How a meeting starts a tap. A function rather than a trait, because the only
/// variation is "the real one" and "a stand-in in a test".
pub type TapFactory = fn(TapShape, TapSink) -> Result<Box<dyn SystemAudioTap>, String>;

/// Opens one tap for `shape` and hands every block to `sink`.
///
/// `Err` when the shape is refused, ScreenCaptureKit is unavailable, Screen
/// Recording has not been granted, or the stream will not start. The meeting
/// keeps recording its microphone on every one of those, and says which sides it
/// hears.
pub fn start(shape: TapShape, sink: TapSink) -> Result<Box<dyn SystemAudioTap>, String> {
    let shape = shape.validated()?;
    platform::start(shape, sink)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{TapShape, TapSink, SystemAudioTap};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::Arc;
    use std::time::Duration;

    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::AnyClass;
    use objc2::{define_class, msg_send, AnyThread, DefinedClass, Message};
    use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
    use objc2_core_media::{CMBlockBuffer, CMSampleBuffer};
    use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
    use objc2_screen_capture_kit::{
        SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate,
        SCStreamOutput, SCStreamOutputType, SCWindow,
    };
    use std::ptr::NonNull;

    /// How long a start waits for ScreenCaptureKit to answer before it is called
    /// a refused tap: discovery and start both answer on Apple's queue, and a
    /// meeting must not hang on a queue that never replies.
    const REPLY_TIMEOUT: Duration = Duration::from_secs(10);

    /// The object ScreenCaptureKit calls for every audio sample buffer.
    ///
    /// It holds the sink and the stop flag and nothing else: the callback runs on
    /// a dispatch queue owned by the stream, and it must never block or panic
    /// there, so the block leaves through a `try_send` that drops on a full queue
    /// rather than waiting for the meeting to catch up.
    struct AudioSinkIvars {
        sink: TapSink,
        stopped: Arc<AtomicBool>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "RuoxiSystemAudioSink"]
        #[ivars = AudioSinkIvars]
        struct AudioSink;

        unsafe impl NSObjectProtocol for AudioSink {}

        unsafe impl SCStreamOutput for AudioSink {
            #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
            #[allow(non_snake_case)]
            fn stream_didOutputSampleBuffer_ofType(
                &self,
                _stream: &SCStream,
                sample_buffer: &CMSampleBuffer,
                of_type: SCStreamOutputType,
            ) {
                if of_type != SCStreamOutputType::Audio {
                    return;
                }
                if self.ivars().stopped.load(Ordering::Relaxed) {
                    return;
                }
                let samples = unsafe { audio_samples(sample_buffer) };
                if samples.is_empty() {
                    return;
                }
                // A full queue is audio the meeting is behind on; dropping it
                // keeps the callback off the meeting's lock and the timeline
                // moving instead of stalling the stream.
                let _ = self.ivars().sink.try_send(samples);
            }
        }

        unsafe impl SCStreamDelegate for AudioSink {}
    );

    impl AudioSink {
        fn new(sink: TapSink, stopped: Arc<AtomicBool>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(AudioSinkIvars { sink, stopped });
            unsafe { msg_send![super(this), init] }
        }
    }

    // SAFETY: SCStream is documented as usable from any thread — it delivers its
    // samples on the queue it was given — and every field here is an owned
    // reference whose release is the last use. The tap is moved to the meeting's
    // forwarder thread and stopped there, so the Send bound is what the meeting
    // needs and not a claim about Apple's internals.
    unsafe impl Send for SckTap {}

    pub struct SckTap {
        stream: Retained<SCStream>,
        stopped: Arc<AtomicBool>,
        // Kept alive for the life of the stream: ScreenCaptureKit does not
        // retain the output object or its queue, and a dropped queue silences
        // the stream without an error.
        _sink: Retained<AudioSink>,
        _queue: dispatch2::DispatchRetained<DispatchQueue>,
    }

    impl SystemAudioTap for SckTap {
        fn stop(self: Box<Self>) {
            self.stopped.store(true, Ordering::SeqCst);
            unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
        }
    }

    impl Drop for SckTap {
        fn drop(&mut self) {
            self.stopped.store(true, Ordering::SeqCst);
            unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
        }
    }

    pub fn start(shape: TapShape, sink: TapSink) -> Result<Box<dyn SystemAudioTap>, String> {
        if AnyClass::get(c"SCShareableContent").is_none() {
            return Err("ScreenCaptureKit needs macOS 12.3 or newer".to_string());
        }
        let content = shareable_content()?;
        let displays = unsafe { content.displays() };
        if displays.count() == 0 {
            return Err("no display to read system audio from".to_string());
        }
        let display = unsafe { displays.objectAtIndex_unchecked(0) }.retain();

        let excluded = NSArray::<SCWindow>::new();
        let filter = unsafe {
            SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                &display,
                &excluded,
            )
        };

        let config = unsafe { SCStreamConfiguration::new() };
        unsafe {
            config.setCapturesAudio(true);
            config.setExcludesCurrentProcessAudio(shape.excludes_own_output);
            config.setSampleRate(shape.sample_rate as isize);
            config.setChannelCount(shape.channels as isize);
            // Audio-only: the stream still wants a frame size, and two pixels is
            // the cheapest one a display will accept.
            config.setWidth(2);
            config.setHeight(2);
            config.setShowsCursor(false);
        }

        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &config,
                None,
            )
        };

        let stopped = Arc::new(AtomicBool::new(false));
        let handler = AudioSink::new(sink, Arc::clone(&stopped));
        let queue = DispatchQueue::new("com.ruoxi.system-audio", None);
        let added = unsafe {
            stream.addStreamOutput_type_sampleHandlerQueue_error(
                objc2::runtime::ProtocolObject::from_ref(&*handler),
                SCStreamOutputType::Audio,
                Some(&queue),
            )
        };
        if let Err(error) = added {
            return Err(format!(
                "system audio output refused: {}",
                error.localizedDescription()
            ));
        }

        let (tx, rx) = mpsc::channel::<Option<String>>();
        let on_started = RcBlock::new(move |error: *mut NSError| {
            let message = unsafe { Retained::retain(error) }
                .map(|error| error.localizedDescription().to_string());
            let _ = tx.send(message);
        });
        unsafe { stream.startCaptureWithCompletionHandler(Some(&on_started)) };
        match rx.recv_timeout(REPLY_TIMEOUT) {
            Ok(Some(message)) => return Err(format!("system audio refused: {message}")),
            Ok(None) => {}
            Err(_) => return Err("system audio did not answer in time".to_string()),
        }

        Ok(Box::new(SckTap {
            stream,
            stopped,
            _sink: handler,
            _queue: queue,
        }))
    }

    /// SCShareableContent's one-shot discovery, waited on by this thread.
    fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
        let (tx, rx): (_, Receiver<(Option<Retained<SCShareableContent>>, Option<String>)>) =
            mpsc::channel();
        let handler = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
            let content = unsafe { Retained::retain(content) };
            let error = unsafe { Retained::retain(error) }
                .map(|error| error.localizedDescription().to_string());
            let _ = tx.send((content, error));
        });
        unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&handler) };
        match rx.recv_timeout(REPLY_TIMEOUT) {
            Ok((Some(content), _)) => Ok(content),
            Ok((None, message)) => Err(format!(
                "system audio has nothing to share: {}",
                message.unwrap_or_else(|| "no reply".to_string())
            )),
            Err(_) => Err("shareable content did not answer in time".to_string()),
        }
    }

    /// Copy one audio sample buffer's samples out as mono f32.
    ///
    /// ScreenCaptureKit hands back an `AudioBufferList` inside the sample buffer,
    /// and the buffer that owns those bytes is retained by the same call, so the
    /// copy has to happen before it is released. The stream was asked for one
    /// channel, so the buffers are concatenated: if Apple ever answers with two,
    /// the caller's downmix still sees both.
    ///
    /// The list has to be the size CoreMedia asks for, **exactly**. Too small and
    /// it cannot be written; on this Mac too *large* is refused the same way —
    /// `-12737`, `kCMSampleBufferError_ArrayTooSmall`, for a 152-byte row against
    /// the 24 bytes the call needed. The refused call still reports that number,
    /// which is the whole point of the two calls below: ask with a row bigger
    /// than any answer, then copy in a row of exactly the size it asked for.
    /// Reading a fixed oversized row instead read nothing at all, forever, and
    /// said nothing about it: the tap opened, `hears_system_audio` answered yes,
    /// no block ever reached the timeline, and the meeting recorded 44 bytes of
    /// WAV header with an empty transcript (reproduced 2026-12-14 by
    /// `examples/meeting_probe.rs`).
    unsafe fn audio_samples(sample: &CMSampleBuffer) -> Vec<f32> {
        // One `AudioBufferList` already holds the header and its first buffer, so
        // this is the floor a usable answer sits at, not "room for one more".
        let header = std::mem::size_of::<AudioBufferList>();
        // A row with room for the header plus a handful of buffers: what a mono
        // or stereo answer needs, and enough to learn the exact size when it is
        // refused.
        let mut needed: usize = 0;
        let mut storage = vec![0u8; header + std::mem::size_of::<AudioBuffer>() * 8];
        let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
        let mut status = sample.audio_buffer_list_with_retained_block_buffer(
            &mut needed,
            storage.as_mut_ptr() as *mut AudioBufferList,
            storage.len(),
            None,
            None,
            0,
            &mut block,
        );
        // A refused call may still have retained the block buffer; hold it for
        // this scope so it is released rather than leaked.
        let mut held =
            NonNull::new(block).map(|block| unsafe { Retained::from_raw(block.as_ptr()) });
        if status != 0 {
            // The number the refusal carried is the size to copy into. Without
            // room for at least one buffer there is no audio to read.
            if needed < header {
                return Vec::new();
            }
            storage = vec![0u8; needed];
            let mut written: usize = 0;
            let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
            status = sample.audio_buffer_list_with_retained_block_buffer(
                &mut written,
                storage.as_mut_ptr() as *mut AudioBufferList,
                storage.len(),
                None,
                None,
                0,
                &mut block,
            );
            let block =
                NonNull::new(block).map(|block| unsafe { Retained::from_raw(block.as_ptr()) });
            held = block.or(held);
            if status != 0 {
                return Vec::new();
            }
        }
        // The call retained the block buffer that owns the samples: hold it for
        // the copy, and let it go the moment the samples are ours.
        let _block = held;

        let list = &*(storage.as_ptr() as *const AudioBufferList);
        let first = std::ptr::addr_of!(list.mBuffers) as *const AudioBuffer;
        let mut samples: Vec<f32> = Vec::new();
        for index in 0..list.mNumberBuffers as usize {
            let buffer = &*first.add(index);
            if buffer.mData.is_null() || buffer.mDataByteSize == 0 {
                continue;
            }
            let len = buffer.mDataByteSize as usize / std::mem::size_of::<f32>();
            let data = std::slice::from_raw_parts(buffer.mData as *const f32, len);
            if buffer.mNumberChannels <= 1 {
                samples.extend_from_slice(data);
            } else {
                samples.extend(crate::mixer::downmix(data, buffer.mNumberChannels as usize));
            }
        }
        samples
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::{TapShape, TapSink, SystemAudioTap};

    pub fn start(_shape: TapShape, _sink: TapSink) -> Result<Box<dyn SystemAudioTap>, String> {
        Err("system audio capture is macOS only".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_shape_is_mono_sixteen_kilohertz_and_excludes_us() {
        // R1: the shape a meeting asks for is the timeline's, and it is a value
        // rather than whatever the stream happened to do.
        let shape = TapShape::meeting();
        assert_eq!(shape.sample_rate, 16_000);
        assert_eq!(shape.sample_rate, TARGET_RATE);
        assert_eq!(shape.channels, 1);
        assert!(shape.excludes_own_output);
        assert_eq!(shape.validated(), Ok(shape));
        assert_eq!(shape.frames_per_block(100), 1_600);

        // A tap that would record this app's own voice is refused before any
        // stream is opened, so no macOS version can be talked into it.
        let self_recording = TapShape {
            excludes_own_output: false,
            ..shape
        };
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        let refused = start(self_recording, tx);
        assert!(
            refused.is_err(),
            "a shape that includes our own output must be refused"
        );
        assert!(self_recording.validated().is_err());

        // And so is a shape with no channels or no rate: a stream that asks for
        // silence is a meeting that records nothing.
        assert!(TapShape { channels: 0, ..shape }.validated().is_err());
        assert!(TapShape { sample_rate: 0, ..shape }.validated().is_err());
    }

    #[test]
    fn tap_refusal_names_the_reason() {
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        let refused = start(
            TapShape {
                channels: 0,
                ..TapShape::meeting()
            },
            tx,
        )
        .err()
        .unwrap_or_default();
        assert!(
            refused.contains("channel"),
            "the refusal must name what is wrong, saw {refused:?}"
        );
    }
}
