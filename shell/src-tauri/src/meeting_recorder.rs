//! A meeting while it runs: one recording, in words the shell can show, with a
//! stop that keeps what was already heard.
//!
//! `meeting_session` puts a meeting on disk and `meeting::note` renders it once
//! it has ended; between those two there is a call in progress, and the shell
//! has to answer three questions about it: is one running, what does the user
//! see, and what happens when they stop it. This module is that answer — the
//! recorder owns the session, cuts the incoming timeline into the same windows
//! the transcriber reads (`app.infrastructure.meeting.chunker`: 10 s windows,
//! 2 s overlap, silence skipped), appends every line it hears as it hears it,
//! and closes the meeting as `user_stopped`.
//!
//! The model never runs on the capture's thread. A window is 10 s of audio and a
//! decode is 0.2 s warm and much longer cold, while a block arrives every 100 ms;
//! transcribing inline meant the seconds a decode took were seconds the capture
//! queue dropped, which on a cold model was most of the first minute of a call.
//! So the capture path cuts windows and hands them to a reader thread, and only
//! what that thread heard is appended — the audio on disk is the call, and the
//! transcript is what the model managed.
//!
//! Two rules make a stop safe. Nothing the transcriber already heard is held in
//! memory waiting for the end, so a stop keeps the partial transcript instead of
//! replacing it; and the audio captured since the last full window is handed to
//! the model on the way out, so the last seconds of a call are not the seconds a
//! person cannot read back. A tail shorter than a click is dropped rather than
//! sent.
//!
//! The indicator is the state the tray and the panel render, not a second copy
//! of it: `MeetingIndicator::label` and `::tooltip` are the exact words those
//! surfaces show, and `active` is false the moment a stop returns. The shell's
//! capture loop is not here — it starts a meeting when `meeting::meeting_active`
//! says one is on, which needs the audio tap that is still with the owner in
//! `NEEDS-INPUT.md`. R8 of `docs/prd/meeting-secretary.md`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::meeting_session::{
    CloseReason, MeetingSession, Result, SessionRecord, TranscriptLine, TranscriptSource,
};
use crate::mixer::MixedBlock;
use crate::voice::TARGET_RATE;

/// Long enough for a sentence, short enough to append while the call runs.
pub const WINDOW_SECONDS: f32 = 10.0;
/// A word on a window boundary is heard twice rather than cut in half.
pub const OVERLAP_SECONDS: f32 = 2.0;
/// Int16 RMS below this is room tone, not speech: ~-42 dBFS.
pub const SILENCE_RMS: f32 = 240.0;
/// A trailing window shorter than this is a click, not something to transcribe.
pub const MIN_TAIL_SECONDS: f32 = 0.25;

/// How many windows may wait for the model. At 10 s a window and a warm decode
/// of a fraction of a second the queue is empty in a healthy meeting; it exists
/// for the first window of a process (the model loads then) and for a slow one.
/// Eight windows is 80 s of audio: past that the oldest window is dropped and
/// said so, because the audio it came from is still on disk.
pub const PENDING_WINDOWS: usize = 8;

/// How long a stop waits for the reader before it closes the meeting without the
/// windows still queued.
///
/// The bound is on the whole queue, not on one window: a warm window finishes
/// well inside this, but every window still queued has to finish inside the same
/// two seconds, so a loaded machine can lose more than the tail of one window —
/// and a model that hangs — not panics, hangs, which `catch_unwind` cannot catch
/// — would otherwise hold the record forever (review, PR #136 finding 1, and
/// PR #137 review 11:25 UTC, finding 4 for the bound). What is left is the
/// audio, which is complete, and a log line counting the windows still being
/// read, which is what it prints (review 11:52 UTC, finding 3).
pub const STOP_WAIT: Duration = Duration::from_secs(2);

/// The key that stops a meeting: RFC-0011's dismiss shortcut, read as "stop
/// the call" while one is recording. Its word in the tray is what tells a
/// person the shortcut exists.
pub const STOP_ACCELERATOR: &str = crate::hotkeys::DISMISS_ACCELERATOR;

/// The model seam: one window of 16 kHz mono samples in, what it said out. A
/// stub in a test, whisper in the shell — the same shape as the Python
/// `MeetingTranscriber`.
pub type Transcribe = Box<dyn Fn(&[f32]) -> String + Send>;

/// Which sides of a call the running meeting actually hears.
///
/// A meeting opens the microphone and asks for the other side through
/// ScreenCaptureKit; that request can be refused (no Screen Recording grant, no
/// display, an older macOS). The difference is not cosmetic: a note written from
/// one side transcribes the questions and not the answers, so the state says
/// which it is instead of claiming both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingSources {
    MicrophoneAndCallAudio,
    MicrophoneOnly,
}

impl MeetingSources {
    /// The meeting's sources, from the one fact the capture can prove: did the
    /// system-audio tap open.
    pub fn from_hears_system_audio(hears_system_audio: bool) -> Self {
        if hears_system_audio {
            Self::MicrophoneAndCallAudio
        } else {
            Self::MicrophoneOnly
        }
    }

    /// The line the panel's recording band shows under the meeting's label.
    pub fn detail(self) -> &'static str {
        match self {
            Self::MicrophoneAndCallAudio => "Microphone + call audio",
            Self::MicrophoneOnly => "Microphone only — allow Screen Recording",
        }
    }
}

/// What the tray and the panel show about the meeting on this Mac.
///
/// One value, serialised straight to the panel, so the glyph in the menu bar
/// and the state in the panel cannot disagree. `ended_ms` is `None` while the
/// call runs, and the counts are the ones already on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeetingIndicator {
    pub active: bool,
    pub id: String,
    pub title: String,
    pub rule: String,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    pub transcript_chunks: u64,
    /// Which sides of the call this meeting hears; `MicrophoneOnly` until a tap
    /// opens, so a start that is still opening one does not claim the call.
    pub sources: MeetingSources,
}

impl MeetingIndicator {
    /// Nothing is being recorded: what both surfaces show before a meeting and
    /// after one has been stopped.
    pub fn idle() -> Self {
        Self {
            active: false,
            id: String::new(),
            title: String::new(),
            rule: String::new(),
            started_ms: 0,
            ended_ms: None,
            transcript_chunks: 0,
            sources: MeetingSources::MicrophoneOnly,
        }
    }

    /// The line the tray menu and the panel state both carry.
    pub fn label(&self) -> String {
        if self.active {
            format!("Recording — {}", self.title)
        } else if self.started_ms > 0 {
            format!(
                "Not recording — kept {}",
                plural(self.transcript_chunks, "line", "lines")
            )
        } else {
            "Not recording".to_string()
        }
    }

    /// The tray tooltip: the meeting, how long it has run, and how to end it.
    pub fn tooltip(&self, now_ms: u64) -> String {
        format!(
            "Ruoxi — {} ({}) · {} stops",
            self.label(),
            clock(self.elapsed_seconds(now_ms)),
            crate::hotkeys::active_dismiss_hotkey()
        )
    }

    /// How long the call has run, in whole seconds — from the end once it ended.
    pub fn elapsed_seconds(&self, now_ms: u64) -> u64 {
        let until = self.ended_ms.unwrap_or(now_ms);
        until.saturating_sub(self.started_ms) / 1000
    }
}

/// The panel's view of the meeting on this Mac (R9): the indicator's own fields,
/// flattened so the view reads one object, and the label it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeetingState {
    #[serde(flatten)]
    pub indicator: MeetingIndicator,
    pub label: String,
    /// Which sides of the call are being heard, in the words both surfaces show.
    pub sources: String,
    /// The dismiss/stop accelerator the shell registered this session, so the
    /// panel advertises the key that actually stops the meeting.
    pub shortcut: String,
}

/// One window the model has not read yet: where it sits in the call, and the
/// samples it was cut from. The place travels with the window because the reader
/// is not the capture: a window it reads seconds late is still timestamped where
/// it was said.
struct PendingWindow {
    index: u64,
    start: usize,
    samples: Vec<f32>,
    source: Option<TranscriptSource>,
}

/// Reads windows on a thread of its own until the meeting stops, and answers
/// every line it heard. The model seam moves here at the start, so nothing on
/// the capture's thread ever blocks on a decode.
///
/// A window it cannot finish is one window: the loop takes the next, and the
/// audio of the call is on disk either way.
fn read_windows(
    windows: Receiver<PendingWindow>,
    heard: Sender<TranscriptLine>,
    transcribe: Transcribe,
    reading: Arc<AtomicUsize>,
) {
    let rate = f64::from(TARGET_RATE);
    while let Ok(window) = windows.recv() {
        // A model that panics on one window is one window missing from the
        // transcript, not the end of the meeting's reader: the audio of the call
        // is on disk and the next window is not that window's fault.
        let answered =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (transcribe)(&window.samples)));
        let text = match answered {
            Ok(text) => text.trim().to_string(),
            Err(_) => {
                eprintln!(
                    "ruoxi: meeting transcription panicked — this window is missing from the \
                     transcript, its audio is still on disk"
                );
                String::new()
            }
        };
        if !text.is_empty() {
            let line = TranscriptLine {
                index: window.index,
                start: window.start as f64 / rate,
                end: (window.start + window.samples.len()) as f64 / rate,
                text,
                source: window.source,
                speaker: None,
            };
            // A meeting that stopped reading its lines is over: nothing left to
            // hand them to.
            let _ = heard.send(line);
        }
        // After the line is handed over, so a reader that has caught up is also
        // a reader whose last line is in the channel.
        reading.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One meeting being recorded, and the audio not yet in a window.
pub struct MeetingRecorder {
    session: MeetingSession,
    /// Where the windows go, and the thread reading them. `None` once the
    /// meeting stops handing windows over: the reader drains what it has and
    /// ends.
    windows: Option<SyncSender<PendingWindow>>,
    worker: Option<JoinHandle<()>>,
    /// The lines the reader has finished, in the order the call said them.
    heard: Receiver<TranscriptLine>,
    /// Windows handed to the reader and not read yet, so a stop — and a test —
    /// can tell when the model has finished with the call.
    reading: Arc<AtomicUsize>,
    /// Windows the reader fell so far behind that one was dropped. The audio of
    /// those seconds is still on disk; the transcript is not.
    dropped: u64,
    /// Samples captured but not yet in a window, and where they start in the
    /// call (absolute sample index, so timestamps survive skipped windows).
    buffer: Vec<f32>,
    /// The side of the call each buffered sample came from, aligned with
    /// `buffer` so an overlapping window keeps its own label.
    buffer_sources: Vec<TranscriptSource>,
    window_start: usize,
    /// Windows cut so far, silent ones included: a window's index, in the order
    /// the calls audio arrived.
    emitted: u64,
    chunks: u64,
    indicator: MeetingIndicator,
}

impl MeetingRecorder {
    /// Starts recording a meeting found by `rule`, with the title the user sees.
    pub fn start(
        root: &std::path::Path,
        rule: impl Into<String>,
        title: impl Into<String>,
        started_ms: u64,
        transcribe: Transcribe,
    ) -> Result<Self> {
        let rule = rule.into();
        let title = title.into().trim().to_string();
        if title.is_empty() {
            return Err("a meeting needs a title its surfaces can show".to_string());
        }
        let session = MeetingSession::start(root, rule.clone(), started_ms)?;
        let indicator = MeetingIndicator {
            active: true,
            id: session.id().to_string(),
            title,
            rule,
            started_ms,
            ended_ms: None,
            transcript_chunks: 0,
            // Until the tap answers: the honest default is the microphone it
            // opened, not the call it has not confirmed.
            sources: MeetingSources::MicrophoneOnly,
        };
        // The reader is the meeting's model thread. A thread that cannot be
        // spawned is a start that cannot transcribe, which is a meeting with no
        // transcript at all — refuse it rather than record one silently.
        let (window_tx, window_rx) = sync_channel::<PendingWindow>(PENDING_WINDOWS);
        let (heard_tx, heard_rx) = channel::<TranscriptLine>();
        let reading = Arc::new(AtomicUsize::new(0));
        let reading_for_thread = Arc::clone(&reading);
        let worker = std::thread::Builder::new()
            .name("meeting-transcriber".to_string())
            .spawn(move || read_windows(window_rx, heard_tx, transcribe, reading_for_thread))
            .map_err(|e| format!("meeting transcriber: {e}"))?;

        Ok(Self {
            session,
            windows: Some(window_tx),
            worker: Some(worker),
            heard: heard_rx,
            reading,
            dropped: 0,
            buffer: Vec::new(),
            buffer_sources: Vec::new(),
            window_start: 0,
            emitted: 0,
            chunks: 0,
            indicator,
        })
    }

    pub fn indicator(&self) -> &MeetingIndicator {
        &self.indicator
    }

    pub fn id(&self) -> &str {
        self.session.id()
    }

    /// Appends mixed timeline audio, hands every full window to the reader, and
    /// returns the lines the model has finished since the last push. A window
    /// the model hears nothing in is dropped; a window that is silence never
    /// reaches the model at all.
    ///
    /// The answer is what the reader has *finished*, not what this block said:
    /// with a decode at a fraction of a second the line for a window comes back
    /// a few pushes later, and the transcript file is as current as the model.
    pub fn push_audio(&mut self, samples: &[f32]) -> Result<Vec<TranscriptLine>> {
        self.push_sourced(samples, TranscriptSource::Microphone)
    }

    /// Appends audio from one side of the call and carries that source label
    /// into every window the block completes.
    pub fn push_sourced(
        &mut self,
        samples: &[f32],
        source: TranscriptSource,
    ) -> Result<Vec<TranscriptLine>> {
        self.session.append_audio(samples)?;
        self.buffer.extend_from_slice(samples);
        self.buffer_sources
            .extend(std::iter::repeat(source).take(samples.len()));

        while self.buffer.len() >= window_samples() {
            let window: Vec<f32> = self.buffer[..window_samples()].to_vec();
            let label = dominant_source(&self.buffer_sources[..window_samples()]);
            let start = self.window_start;
            let step = step_samples();
            self.buffer.drain(..step);
            self.buffer_sources.drain(..step);
            self.window_start += step;
            self.queue(&window, start, label);
        }
        self.collect()
    }

    /// Stops the meeting because the user asked: the audio captured since the
    /// last window is transcribed on the way out, every line already heard stays
    /// on disk, and the session closes as `user_stopped`. A second stop is
    /// refused rather than rewriting an ending.
    pub fn stop(&mut self, ended_ms: u64) -> Result<SessionRecord> {
        self.stop_with(CloseReason::UserStopped, ended_ms)
    }

    /// Closes the meeting with `reason`; `user_stopped` from the shortcut and
    /// the tray, `rule_ended` when the window stops being a meeting.
    pub fn stop_with(&mut self, reason: CloseReason, ended_ms: u64) -> Result<SessionRecord> {
        self.flush_tail();
        // The transcript is as long as the model, not as long as the call: the
        // stop waits for the windows it already handed over before it closes the
        // session, so a line the model heard is on disk and counted.
        self.finish_reading()?;
        let record = self.session.close(reason, ended_ms)?;
        self.indicator.active = false;
        self.indicator.ended_ms = Some(ended_ms);
        self.indicator.transcript_chunks = record.transcript_chunks;
        Ok(record)
    }

    /// Hands the trailing partial window over, so the seconds after the last
    /// full window are kept. A tail shorter than a click is dropped.
    fn flush_tail(&mut self) {
        if self.buffer.len() < min_tail_samples() {
            self.buffer.clear();
            self.buffer_sources.clear();
            return;
        }
        let window = std::mem::take(&mut self.buffer);
        let sources = std::mem::take(&mut self.buffer_sources);
        let label = dominant_source(&sources);
        let start = self.window_start;
        self.window_start += window.len();
        self.queue(&window, start, label);
    }

    /// Hands one window to the reader, or drops it because the reader is a full
    /// queue behind.
    ///
    /// The call's place in the timeline goes with the window, so the reader
    /// never has to know what the capture's counters are. Silence is dropped
    /// here rather than there: a room with nobody in it is not a window.
    fn queue(&mut self, window: &[f32], start_sample: usize, source: TranscriptSource) {
        let index = self.emitted;
        self.emitted += 1;
        if rms(window) < SILENCE_RMS {
            return;
        }
        let Some(sender) = self.windows.as_ref() else {
            return;
        };
        self.reading.fetch_add(1, Ordering::SeqCst);
        let pending = PendingWindow {
            index,
            start: start_sample,
            samples: window.to_vec(),
            source: Some(source),
        };
        match sender.try_send(pending) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.reading.fetch_sub(1, Ordering::SeqCst);
                self.dropped += 1;
                if self.dropped == 1 {
                    eprintln!(
                        "ruoxi: meeting transcription is {PENDING_WINDOWS} windows behind — \
                         this window is missing from the transcript, its audio is still on disk"
                    );
                }
            }
            Err(TrySendError::Disconnected(_)) => {
                self.reading.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    /// Takes every line the reader has finished, appends it, and answers it.
    fn collect(&mut self) -> Result<Vec<TranscriptLine>> {
        let mut heard = Vec::new();
        while let Ok(line) = self.heard.try_recv() {
            self.session.append_transcript(&line)?;
            self.chunks += 1;
            self.indicator.transcript_chunks = self.chunks;
            heard.push(line);
        }
        Ok(heard)
    }

    /// Waits until the reader has finished every window the meeting handed it,
    /// and answers the lines it has not answered yet.
    ///
    /// A test seam, not a product path: the model is a thread of its own, so a
    /// case that asserts what reached the transcript has to wait for it the way
    /// a stop does. The deadline names a case that hangs instead of letting the
    /// harness time it out with nothing to read.
    #[cfg(test)]
    pub fn settle(&mut self) -> Vec<TranscriptLine> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut heard = Vec::new();
        loop {
            heard.extend(self.collect().expect("transcript lines"));
            if self.reading.load(Ordering::SeqCst) == 0 {
                // A line is handed over *before* its window is counted as read,
                // so the last one is in the channel by the time this is zero —
                // and this collect is the one that takes it.
                heard.extend(self.collect().expect("transcript lines"));
                return heard;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the meeting's reader did not finish in 10 s"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Shuts the reader down and takes everything it heard, for at most
    /// [`STOP_WAIT`]: the last windows of a meeting are read before the session
    /// closes, never after it.
    ///
    /// The wait is bounded because the reader runs a model that can hang, and a
    /// meeting's record must not be held by a decode that never answers. A reader
    /// still working when the bound passes is left to finish on its own — it
    /// never touches the session, so a line it produces after the close is
    /// dropped with the channel instead of written into a closed meeting.
    fn finish_reading(&mut self) -> Result<()> {
        // Dropping the sender is the only stop signal the reader needs: it ends
        // when the channel is empty and closed.
        self.windows = None;
        let deadline = Instant::now() + STOP_WAIT;
        while self.reading.load(Ordering::SeqCst) > 0 {
            if Instant::now() >= deadline {
                let left = self.reading.load(Ordering::SeqCst);
                eprintln!(
                    "ruoxi: meeting stopped with {left} window(s) still being read — \
                     their audio is on disk, they are not in the transcript"
                );
                // Let the reader finish on its own; it owns nothing of the
                // session, so closing under it is safe.
                self.worker = None;
                return self.collect().map(|_| ());
            }
            self.collect()?;
            std::thread::sleep(Duration::from_millis(2));
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.collect().map(|_| ())
    }
}

impl Drop for MeetingRecorder {
    fn drop(&mut self) {
        // A recorder dropped without a stop (a start that was undone, a test)
        // lets its reader go rather than waiting for it: the thread owns nothing
        // of the session, and a drop is not the place to wait on a model.
        self.windows = None;
        self.worker = None;
    }
}

/// The recorder the shell's capture loop installs, and the one the tray, the
/// panel and the stop shortcut read. One meeting at a time: a second start is
/// refused while one is recording.
static ACTIVE: Mutex<Option<MeetingRecorder>> = Mutex::new(None);

fn active_slot() -> std::sync::MutexGuard<'static, Option<MeetingRecorder>> {
    // A poisoned lock still owns a usable slot; recover instead of panic.
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands the running meeting to the shell. `Err` when one is already recording,
/// because two recorders would write two transcripts of one call.
pub fn install(recorder: MeetingRecorder) -> Result<()> {
    let mut slot = active_slot();
    if slot.is_some() {
        return Err("a meeting is already recording".to_string());
    }
    *slot = Some(recorder);
    Ok(())
}

/// Whether a meeting is recording right now — the gate the stop shortcut and
/// the tray read before they do anything else.
pub fn is_recording() -> bool {
    active_slot().is_some()
}

/// What the tray and the panel show, whether or not a meeting is running.
pub fn indicator() -> MeetingIndicator {
    active_slot()
        .as_ref()
        .map(|recorder| recorder.indicator().clone())
        .unwrap_or_else(MeetingIndicator::idle)
}

/// The side of the call that contributed most samples to a window.
fn dominant_source(sources: &[TranscriptSource]) -> TranscriptSource {
    let call = sources
        .iter()
        .filter(|source| matches!(source, TranscriptSource::Call))
        .count();
    if call * 2 > sources.len() {
        TranscriptSource::Call
    } else {
        TranscriptSource::Microphone
    }
}

/// Feeds the running meeting, if there is one, and answers the lines it heard.
pub fn push_audio(samples: &[f32]) -> Vec<TranscriptLine> {
    match active_slot().as_mut() {
        Some(recorder) => recorder.push_audio(samples).unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Feeds one source-labelled block of the mixed timeline to the running
/// meeting, carrying which side of the call dominated that block.
pub fn push_block(block: &MixedBlock) -> Vec<TranscriptLine> {
    match active_slot().as_mut() {
        Some(recorder) => recorder
            .push_sourced(&block.samples, block.source())
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Stops the running meeting and returns its closed record; `None` when nothing
/// was recording, so the shortcut can fall through to its other meaning.
pub fn stop_active(ended_ms: u64) -> Option<Result<SessionRecord>> {
    let mut slot = active_slot();
    let mut recorder = slot.take()?;
    Some(recorder.stop(ended_ms))
}

/// Takes the recorder back out of the shell — for the tests, so one case cannot
/// leave a recording behind for the next.
#[cfg(test)]
pub fn take_active() -> Option<MeetingRecorder> {
    active_slot().take()
}

/// The recorder slot itself, for a test that asserts a decision opened nothing:
/// holding it makes another case's install wait instead of racing the assertion.
#[cfg(test)]
pub fn slot_for_test() -> std::sync::MutexGuard<'static, Option<MeetingRecorder>> {
    active_slot()
}

/// One case at a time may drive the shell's recorder slot.
///
/// The slot is one slot for the whole process, and a case that installs a
/// meeting and then stops it gives the slot back *while its own assertions
/// still read the shell*, so a second case would start from a state another
/// case is halfway through setting. This turn is taken before the slot, never
/// after it, so two cases cannot hold one and wait for the other.
#[cfg(test)]
pub fn exclusive_slot() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the panel draws: the indicator, flattened into one object, plus the
/// line the surfaces say it in. The words come from `MeetingIndicator::label`,
/// never from the view, so the tray and the panel cannot drift apart.
pub fn state_of(indicator: &MeetingIndicator) -> MeetingState {
    MeetingState {
        indicator: indicator.clone(),
        label: indicator.label(),
        sources: indicator.sources.detail().to_string(),
        shortcut: crate::hotkeys::active_dismiss_hotkey(),
    }
}

/// Records which sides the running meeting hears, called by the start once the
/// tap has answered. Nothing is recording: the state stays as it was, because a
/// meeting that has not started hears nothing.
pub fn set_sources(sources: MeetingSources) {
    if let Some(recorder) = active_slot().as_mut() {
        recorder.indicator.sources = sources;
    }
}

/// R9 of `docs/prd/meeting-secretary.md` — the panel asks this on show and
/// while a call runs. Nothing is invented here: an idle shell answers
/// `Not recording`.
#[tauri::command]
pub fn meeting_indicator() -> MeetingState {
    state_of(&indicator())
}

/// R9 — the panel's stop control, the same stop the ⌥⇧D shortcut performs. It
/// answers the state after the stop (an idle one when nothing was recording),
/// so the panel redraws from the shell instead of guessing.
pub fn meeting_stop(now_ms: Option<u64>) -> std::result::Result<MeetingState, String> {
    let ended_ms = now_ms.unwrap_or_else(epoch_ms);
    match stop_active(ended_ms) {
        Some(Err(reason)) => Err(reason),
        // A stop that closed the meeting and a stop with nothing running
        // both leave an idle shell; the panel redraws from the same answer.
        Some(Ok(_)) => Ok(state_of(&indicator())),
        None => Ok(state_of(&indicator())),
    }
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn window_samples() -> usize {
    round_seconds(WINDOW_SECONDS)
}

fn step_samples() -> usize {
    window_samples() - round_seconds(OVERLAP_SECONDS)
}

fn min_tail_samples() -> usize {
    round_seconds(MIN_TAIL_SECONDS).max(1)
}

fn round_seconds(seconds: f32) -> usize {
    (seconds * TARGET_RATE as f32).round() as usize
}

/// Root mean square in int16 units, the cheapest loudness test — the same
/// number the Python chunker compares against `SILENCE_RMS`.
fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|sample| {
            let value = f64::from((sample * 32767.0).round());
            value * value
        })
        .sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn plural(count: u64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A 440 Hz tone at half scale: loud enough to be speech.
    fn tone(seconds: f32) -> Vec<f32> {
        let count = (seconds * TARGET_RATE as f32) as usize;
        let phase = (0..count)
            .map(|i| (TAU * 440.0 * i as f32 / TARGET_RATE as f32).sin() * 0.5)
            .collect();
        phase
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * TARGET_RATE as f32) as usize]
    }

    /// A model seam that answers with what it was handed, so a test can see the
    /// windows that reached it and in which order.
    fn counting_model() -> (Transcribe, Arc<AtomicUsize>) {
        let windows = Arc::new(AtomicUsize::new(0));
        let seen = windows.clone();
        let transcribe: Transcribe = Box::new(move |window: &[f32]| {
            let index = seen.fetch_add(1, Ordering::SeqCst);
            format!("window {index} said {} samples", window.len())
        });
        (transcribe, windows)
    }

    fn transcript(root: &Path, id: &str) -> Vec<TranscriptLine> {
        let path = root
            .join(crate::meeting_session::MEETINGS_DIR)
            .join(id)
            .join(crate::meeting_session::TRANSCRIPT_FILE);
        fs::read_to_string(path)
            .expect("transcript.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a json line"))
            .collect()
    }

    fn started(root: &Path) -> MeetingRecorder {
        MeetingRecorder::start(
            root,
            "Zoom Meeting",
            "Meet with Andi",
            1_700_000_000_000,
            counting_model().0,
        )
        .expect("start")
    }

    #[test]
    fn stopping_a_meeting_keeps_the_partial_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let mut recorder = started(root);
        let id = recorder.id().to_string();

        // A full window is heard while the call runs, so the transcript grows
        // long before anybody stops it.
        let mut heard = recorder.push_audio(&tone(10.0)).expect("audio");
        heard.extend(recorder.settle());
        assert_eq!(heard.len(), 1, "the first window reached the model");
        assert_eq!(heard[0].index, 0);
        assert_eq!(heard[0].start, 0.0);
        assert_eq!(heard[0].end, 10.0);
        assert_eq!(recorder.indicator().transcript_chunks, 1);

        // Then four more seconds, and the user stops: the seconds since the
        // last window are transcribed instead of dropped.
        let tail = recorder.push_audio(&tone(4.0)).expect("audio");
        assert!(tail.is_empty(), "no window is full yet");
        assert!(recorder.settle().is_empty(), "nothing more was said");
        let record = recorder.stop(1_700_000_015_000).expect("stop");

        assert_eq!(
            record.status,
            crate::meeting_session::SessionStatus::Closed,
            "a stopped meeting is closed, not left recording"
        );
        assert_eq!(record.close_reason, Some(CloseReason::UserStopped));
        assert_eq!(record.transcript_chunks, 2, "the partial tail was kept");
        assert!(
            (record.duration_seconds - 14.0).abs() < 0.01,
            "the audio of the whole call is on disk, tail included: {}",
            record.duration_seconds
        );

        // The partial transcript is what a person reads back: both lines, in
        // the order they were said, each with where it was.
        let lines = transcript(root, &id);
        assert_eq!(lines.len(), 2, "nothing heard before the stop was lost");
        assert_eq!(lines[0].index, 0);
        assert_eq!(lines[1].index, 1);
        // The second window starts on the two seconds the first one already
        // held, so the boundary word is heard twice rather than cut in half.
        assert_eq!(lines[1].start, 8.0);
        assert_eq!(lines[1].end, 14.0);
        assert!(lines[1].text.contains("window 1"), "{:?}", lines[1].text);

        // And the surfaces know it ended, without losing the count.
        let indicator = recorder.indicator();
        assert!(!indicator.active);
        assert_eq!(indicator.ended_ms, Some(1_700_000_015_000));
        assert_eq!(indicator.transcript_chunks, 2);
        assert!(
            indicator.label().contains("2 lines"),
            "{}",
            indicator.label()
        );

        // A stop is an ending, not a toggle: stopping again is refused.
        assert!(recorder.stop(1_700_000_016_000).is_err());
    }

    #[test]
    fn a_running_meeting_names_itself_in_the_tray_and_the_panel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = started(dir.path());

        let indicator = recorder.indicator();
        assert!(indicator.active);
        assert_eq!(indicator.title, "Meet with Andi");
        assert_eq!(
            indicator.label(),
            "Recording — Meet with Andi",
            "the panel and the tray say the same words"
        );
        assert_eq!(indicator.elapsed_seconds(1_700_000_042_000), 42);
        let tooltip = indicator.tooltip(1_700_000_042_000);
        assert!(tooltip.contains("Recording — Meet with Andi"), "{tooltip}");
        assert!(tooltip.contains("0:42"), "{tooltip}");
        assert!(
            tooltip.contains(STOP_ACCELERATOR),
            "the tooltip says how to stop it: {tooltip}"
        );

        let mut heard = recorder.push_audio(&tone(10.0)).expect("audio");
        heard.extend(recorder.settle());
        assert_eq!(heard.len(), 1, "one window was said");
        assert_eq!(
            recorder.indicator().transcript_chunks,
            1,
            "the count a person sees is the transcript on disk"
        );
    }

    #[test]
    fn windows_reach_the_model_every_ten_seconds_with_a_two_second_overlap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = started(dir.path());
        let id = recorder.id().to_string();

        // 18 s of speech: windows at 0-10 s and 8-18 s.
        let mut heard = recorder.push_audio(&tone(18.0)).expect("audio");
        heard.extend(recorder.settle());
        assert_eq!(heard.len(), 2, "two full windows");
        assert_eq!((heard[0].start, heard[0].end), (0.0, 10.0));
        assert_eq!((heard[1].start, heard[1].end), (8.0, 18.0));
        assert_eq!(heard[1].index, 1);

        let lines = transcript(dir.path(), &id);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].start, 8.0, "the overlap is in the timestamps too");
    }

    #[test]
    fn meeting_transcript_lines_carry_source_label() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = started(dir.path());
        let id = recorder.id().to_string();
        let source = crate::meeting_session::TranscriptSource::Microphone;
        let call = crate::meeting_session::TranscriptSource::Call;

        // 20 s of speech: the first 10 s from the microphone, then the call.
        // With the 2 s overlap the windows are 0-10 (microphone), 8-18 (mostly
        // call) and the 16-20 tail (call).
        for _ in 0..100 {
            recorder
                .push_sourced(&tone(0.1), source)
                .expect("microphone audio");
        }
        for _ in 0..100 {
            recorder
                .push_sourced(&tone(0.1), call)
                .expect("call audio");
        }
        let record = recorder.stop(1_700_000_020_000).expect("stop");
        assert_eq!(record.transcript_chunks, 3, "three windows were heard");

        let lines = transcript(dir.path(), &id);
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0].source,
            Some(source),
            "the first window came from the microphone"
        );
        assert_eq!(
            lines[1].source,
            Some(call),
            "the overlap window is dominated by the call audio"
        );
        assert_eq!(
            lines[2].source,
            Some(call),
            "the tail came from the call audio"
        );
        let raw = fs::read_to_string(
            dir.path()
                .join(crate::meeting_session::MEETINGS_DIR)
                .join(&id)
                .join(crate::meeting_session::TRANSCRIPT_FILE),
        )
        .expect("transcript.jsonl");
        assert!(raw.contains("\"source\":\"microphone\""), "{raw}");
        assert!(raw.contains("\"source\":\"call\""), "{raw}");
    }

    #[test]
    fn the_call_is_captured_while_the_model_is_still_reading() {
        // The defect this removes: the model ran on the capture's thread, so a
        // 16 s decode of a 10 s window was 16 s of the call that never reached
        // the timeline — the audio file lost what the model was busy with. The
        // model here cannot answer until the test says so, so a capture path
        // that waits for it never comes back.
        let dir = tempfile::tempdir().expect("tempdir");
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = Mutex::new(held);
        let mut recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Standup",
            1_700_000_000_000,
            Box::new(move |window: &[f32]| {
                // One window, one wait: the reader is inside the model for the
                // whole of the capture below.
                let _ = held
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .recv();
                format!("heard {} samples", window.len())
            }),
        )
        .expect("start");
        let id = recorder.id().to_string();

        // 40 s of the call, in the blocks a meeting delivers: 100 ms each.
        let (back, captured) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            for _ in 0..400 {
                recorder.push_audio(&tone(0.1)).expect("audio");
            }
            let elapsed = started.elapsed();
            let _ = back.send((recorder, elapsed));
        });
        let (mut recorder, elapsed) = captured
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the whole call is captured while the model is still reading it");
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "40 s of call reached the recorder in {elapsed:?}"
        );

        // Let the model finish, then stop: the audio is the whole call and the
        // transcript holds every window, even though the reader was behind.
        drop(release);
        let record = recorder.stop(1_700_000_040_000).expect("stop");
        assert!(
            (record.duration_seconds - 40.0).abs() < 0.01,
            "the audio of the whole call is on disk: {}",
            record.duration_seconds
        );
        // Four windows while the call ran and the 8 s tail on the way out.
        assert_eq!(record.transcript_chunks, 5, "every window was heard");
        assert_eq!(transcript(dir.path(), &id).len(), 5);
    }

    #[test]
    fn a_model_that_panics_costs_one_window_not_the_meeting() {
        // The reader is the only thread that runs the model, so a panic there
        // used to be the end of the transcript with no error anywhere a person
        // would see it. The call keeps recording and the next window is read.
        let dir = tempfile::tempdir().expect("tempdir");
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let mut recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Standup",
            1_700_000_000_000,
            Box::new(move |window: &[f32]| {
                if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("the model died on this window");
                }
                format!("read {} samples", window.len())
            }),
        )
        .expect("start");
        let id = recorder.id().to_string();

        // Two windows: the first panics, the second is read.
        recorder.push_audio(&tone(18.0)).expect("audio");
        let heard = recorder.settle();
        assert_eq!(heard.len(), 1, "the window after the panic was still read");
        assert_eq!(heard[0].index, 1, "and it is the second window");

        let record = recorder.stop(1_700_000_018_000).expect("stop");
        assert!(
            (record.duration_seconds - 18.0).abs() < 0.01,
            "the call's audio is untouched: {}",
            record.duration_seconds
        );
        // The window after the panic and the 2 s tail the stop hands over.
        assert_eq!(record.transcript_chunks, 2, "the call kept being read");
        assert_eq!(transcript(dir.path(), &id).len(), 2);
    }

    #[test]
    fn a_stop_does_not_wait_for_a_model_that_never_answers() {
        // Review, PR #136 finding 1: the stop joined the reader with no bound, so
        // a decode that hangs — not panics — held the meeting's record forever,
        // and a slow model made every stop wait out the whole queue.
        let dir = tempfile::tempdir().expect("tempdir");
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = Mutex::new(held);
        let mut recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Standup",
            1_700_000_000_000,
            Box::new(move |_: &[f32]| {
                // Never answers until the test lets it.
                let _ = held.lock().unwrap_or_else(|e| e.into_inner()).recv();
                "read".to_string()
            }),
        )
        .expect("start");

        recorder.push_audio(&tone(10.0)).expect("audio");
        let started = Instant::now();
        let record = recorder.stop(1_700_000_010_000).expect("stop");
        let waited = started.elapsed();

        assert!(
            waited < STOP_WAIT + Duration::from_millis(500),
            "a stop waited {waited:?} for a model that never answers"
        );
        assert_eq!(
            record.status,
            crate::meeting_session::SessionStatus::Closed,
            "the meeting still closes"
        );
        assert_eq!(
            record.transcript_chunks, 0,
            "the window was still being read when the bound passed"
        );
        assert!(
            (record.duration_seconds - 10.0).abs() < 0.01,
            "and its audio is on disk: {}",
            record.duration_seconds
        );

        // Let the abandoned reader finish so it does not outlive the test.
        drop(release);
    }

    #[test]
    fn a_meeting_starts_microphone_only_until_a_tap_answers() {
        // Review, PR #137 review 11:25 UTC, finding 1: the capture no longer
        // calls `set_sources` for a meeting whose tap never opened — its first
        // report is the one it already holds — so the recorder's own start
        // value is what the panel says for the whole meeting. It has to be the
        // honest one.
        let dir = tempfile::tempdir().expect("tempdir");
        let recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Standup",
            1_700_000_000_000,
            Box::new(|_: &[f32]| String::new()),
        )
        .expect("start");

        assert_eq!(
            recorder.indicator().sources,
            MeetingSources::MicrophoneOnly,
            "a tap that never answered is not a call being heard"
        );
        assert_eq!(
            state_of(recorder.indicator()).sources,
            "Microphone only — allow Screen Recording",
            "and the panel says so from the first block, without a report"
        );
    }

    #[test]
    fn a_window_waiting_in_the_queue_counts_as_being_read() {
        // Review, PR #137 review 11:25 UTC, finding 2: `finish_reading`'s bound
        // rests on one invariant — a window is counted as being read *before*
        // it is handed over and given back only after its line is. If that ever
        // stops holding, the loop can see zero with windows still queued and
        // join the reader with no bound, which is the hang this pull request
        // removes.
        let dir = tempfile::tempdir().expect("tempdir");
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = Mutex::new(held);
        let mut recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Standup",
            1_700_000_000_000,
            Box::new(move |_: &[f32]| {
                // Never answers until the test lets it.
                let _ = held.lock().unwrap_or_else(|e| e.into_inner()).recv();
                "read".to_string()
            }),
        )
        .expect("start");

        // 26 s of the room: three windows, one with the model and two queued
        // behind it, and no trailing partial window.
        recorder.push_audio(&tone(26.0)).expect("audio");
        let queued = recorder.reading.load(Ordering::SeqCst);
        assert_eq!(
            queued, 3,
            "the window with the model and the two behind it all count as being read"
        );

        // And the count reaches zero only once every one of them has its line:
        // an empty count is an empty queue, so the join below cannot wait.
        drop(release);
        let heard = recorder.settle();
        assert_eq!(heard.len(), 3, "all three windows were read");
        assert_eq!(
            recorder.reading.load(Ordering::SeqCst),
            0,
            "zero means the queue is empty, which is what the join waits on"
        );
        let record = recorder.stop(1_700_000_026_000).expect("stop");
        assert!(
            record.transcript_chunks >= 3,
            "every queued window reached the transcript, saw {}",
            record.transcript_chunks
        );
    }

    #[test]
    fn silence_never_reaches_the_model_and_a_silent_tail_is_not_transcribed() {
        let (transcribe, windows) = counting_model();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder =
            MeetingRecorder::start(dir.path(), "Zoom Meeting", "Standup", 1, transcribe)
                .expect("start");

        recorder.push_audio(&silence(20.0)).expect("audio");
        assert!(recorder.settle().is_empty(), "room tone is not speech");
        assert_eq!(
            windows.load(Ordering::SeqCst),
            0,
            "a silent window never reaches the model"
        );

        let record = recorder.stop(21_000).expect("stop");
        assert_eq!(record.close_reason, Some(CloseReason::UserStopped));
        assert_eq!(record.transcript_chunks, 0);
        assert_eq!(windows.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_empty_answer_appends_no_line() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder = MeetingRecorder::start(
            dir.path(),
            "Zoom Meeting",
            "Meet with Andi",
            1,
            Box::new(|_window: &[f32]| "   ".to_string()),
        )
        .expect("start");

        recorder.push_audio(&tone(10.0)).expect("audio");
        assert!(
            recorder.settle().is_empty(),
            "an empty answer appends no line"
        );
        assert_eq!(recorder.indicator().transcript_chunks, 0);
    }

    #[test]
    fn a_call_shorter_than_a_click_is_not_transcribed() {
        let (transcribe, windows) = counting_model();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder =
            MeetingRecorder::start(dir.path(), "Zoom Meeting", "Standup", 1, transcribe)
                .expect("start");

        // 0.1 s is a click, not a word: the model is not asked about it.
        recorder.push_audio(&tone(0.1)).expect("audio");
        let record = recorder.stop(1_000).expect("stop");
        assert_eq!(record.transcript_chunks, 0);
        assert_eq!(
            windows.load(Ordering::SeqCst),
            0,
            "a click of tail is dropped rather than sent to the model"
        );
    }

    #[test]
    fn a_second_meeting_is_refused_while_one_is_recording() {
        let _slot = exclusive_slot();
        let first = tempfile::tempdir().expect("tempdir");
        let second = tempfile::tempdir().expect("tempdir");
        install(started(first.path())).expect("install");
        assert!(is_recording());
        assert_eq!(indicator().title, "Meet with Andi");
        assert!(
            install(started(second.path())).is_err(),
            "one meeting at a time"
        );

        let stopped = stop_active(1_700_000_015_000).expect("a meeting was running");
        assert_eq!(
            stopped.expect("stop").close_reason,
            Some(CloseReason::UserStopped)
        );
        assert!(!is_recording());
        assert_eq!(indicator(), MeetingIndicator::idle());
        assert!(
            stop_active(1_700_000_016_000).is_none(),
            "the shortcut falls through when nothing was recording"
        );
        assert!(take_active().is_none());
    }

    #[test]
    fn the_panel_reads_the_meeting_as_one_flat_object() {
        let idle = state_of(&MeetingIndicator::idle());
        assert!(!idle.indicator.active);
        assert_eq!(idle.label, "Not recording");

        let running = MeetingIndicator {
            active: true,
            id: "01J0MEETING".to_string(),
            title: "Meet with Andi".to_string(),
            rule: "Zoom Meeting".to_string(),
            started_ms: 1_700_000_000_000,
            ended_ms: None,
            transcript_chunks: 0,
            sources: MeetingSources::MicrophoneAndCallAudio,
        };

        // What the panel draws is what the tray says: one label, from the value
        // both surfaces read.
        let state = state_of(&running);
        assert_eq!(state.label, "Recording — Meet with Andi");
        assert_eq!(state.label, running.label());

        // Flattened, because the view reads one object, not a nested one.
        let json = serde_json::to_value(&state).expect("json");
        assert_eq!(json["active"], true);
        assert_eq!(json["title"], "Meet with Andi");
        assert_eq!(json["started_ms"], 1_700_000_000_000_u64);
        assert_eq!(json["label"], "Recording — Meet with Andi");
        assert_eq!(json["rule"], "Zoom Meeting");
        assert_eq!(json["sources"], "Microphone + call audio");
        assert_eq!(json["shortcut"], crate::hotkeys::DISMISS_ACCELERATOR);
        assert!(
            json.get("indicator").is_none(),
            "the panel's fields are the indicator's, not a wrapper's: {json}"
        );
    }
}
