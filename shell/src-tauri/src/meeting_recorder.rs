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

use std::sync::Mutex;

use serde::Serialize;

use crate::meeting_session::{CloseReason, MeetingSession, Result, SessionRecord, TranscriptLine};
use crate::voice::TARGET_RATE;

/// Long enough for a sentence, short enough to append while the call runs.
pub const WINDOW_SECONDS: f32 = 10.0;
/// A word on a window boundary is heard twice rather than cut in half.
pub const OVERLAP_SECONDS: f32 = 2.0;
/// Int16 RMS below this is room tone, not speech: ~-42 dBFS.
pub const SILENCE_RMS: f32 = 240.0;
/// A trailing window shorter than this is a click, not something to transcribe.
pub const MIN_TAIL_SECONDS: f32 = 0.25;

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
            "Ruoxi — {} ({}) · {STOP_ACCELERATOR} stops",
            self.label(),
            clock(self.elapsed_seconds(now_ms))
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
}

/// One meeting being recorded, and the audio not yet in a window.
pub struct MeetingRecorder {
    session: MeetingSession,
    transcribe: Transcribe,
    /// Samples captured but not yet in a window, and where they start in the
    /// call (absolute sample index, so timestamps survive skipped windows).
    buffer: Vec<f32>,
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
        Ok(Self {
            session,
            transcribe,
            buffer: Vec::new(),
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

    /// Appends mixed timeline audio and returns every line it heard. A window
    /// the model hears nothing in is dropped; a window that is silence never
    /// reaches the model at all.
    pub fn push_audio(&mut self, samples: &[f32]) -> Result<Vec<TranscriptLine>> {
        self.session.append_audio(samples)?;
        self.buffer.extend_from_slice(samples);

        let mut heard = Vec::new();
        while self.buffer.len() >= window_samples() {
            let window: Vec<f32> = self.buffer[..window_samples()].to_vec();
            let start = self.window_start;
            let step = step_samples();
            self.buffer.drain(..step);
            self.window_start += step;
            if let Some(line) = self.hear(&window, start)? {
                heard.push(line);
            }
        }
        Ok(heard)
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
        self.flush_tail()?;
        let record = self.session.close(reason, ended_ms)?;
        self.indicator.active = false;
        self.indicator.ended_ms = Some(ended_ms);
        self.indicator.transcript_chunks = record.transcript_chunks;
        Ok(record)
    }

    /// Transcribes the trailing partial window, so the seconds after the last
    /// full window are kept. A tail shorter than a click is dropped.
    fn flush_tail(&mut self) -> Result<Option<TranscriptLine>> {
        if self.buffer.len() < min_tail_samples() {
            self.buffer.clear();
            return Ok(None);
        }
        let window = std::mem::take(&mut self.buffer);
        let start = self.window_start;
        self.window_start += window.len();
        self.hear(&window, start)
    }

    /// One window through the model, appended if it said anything.
    fn hear(&mut self, window: &[f32], start_sample: usize) -> Result<Option<TranscriptLine>> {
        let index = self.emitted;
        self.emitted += 1;
        if rms(window) < SILENCE_RMS {
            return Ok(None);
        }
        let text = (self.transcribe)(window).trim().to_string();
        if text.is_empty() {
            return Ok(None);
        }
        let rate = f64::from(TARGET_RATE);
        let line = TranscriptLine {
            index,
            start: start_sample as f64 / rate,
            end: (start_sample + window.len()) as f64 / rate,
            text,
        };
        self.session.append_transcript(&line)?;
        self.chunks += 1;
        self.indicator.transcript_chunks = self.chunks;
        Ok(Some(line))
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

/// Feeds the running meeting, if there is one, and answers the lines it heard.
pub fn push_audio(samples: &[f32]) -> Vec<TranscriptLine> {
    match active_slot().as_mut() {
        Some(recorder) => recorder.push_audio(samples).unwrap_or_default(),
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
        let heard = recorder.push_audio(&tone(10.0)).expect("audio");
        assert_eq!(heard.len(), 1, "the first window reached the model");
        assert_eq!(heard[0].index, 0);
        assert_eq!(heard[0].start, 0.0);
        assert_eq!(heard[0].end, 10.0);
        assert_eq!(recorder.indicator().transcript_chunks, 1);

        // Then four more seconds, and the user stops: the seconds since the
        // last window are transcribed instead of dropped.
        let tail = recorder.push_audio(&tone(4.0)).expect("audio");
        assert!(tail.is_empty(), "no window is full yet");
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

        recorder.push_audio(&tone(10.0)).expect("audio");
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
        let heard = recorder.push_audio(&tone(18.0)).expect("audio");
        assert_eq!(heard.len(), 2, "two full windows");
        assert_eq!((heard[0].start, heard[0].end), (0.0, 10.0));
        assert_eq!((heard[1].start, heard[1].end), (8.0, 18.0));
        assert_eq!(heard[1].index, 1);

        let lines = transcript(dir.path(), &id);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].start, 8.0, "the overlap is in the timestamps too");
    }

    #[test]
    fn silence_never_reaches_the_model_and_a_silent_tail_is_not_transcribed() {
        let (transcribe, windows) = counting_model();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recorder =
            MeetingRecorder::start(dir.path(), "Zoom Meeting", "Standup", 1, transcribe)
                .expect("start");

        let heard = recorder.push_audio(&silence(20.0)).expect("audio");
        assert!(heard.is_empty(), "room tone is not speech");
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

        let heard = recorder.push_audio(&tone(10.0)).expect("audio");
        assert!(heard.is_empty(), "an empty answer appends no line");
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
        assert!(
            json.get("indicator").is_none(),
            "the panel's fields are the indicator's, not a wrapper's: {json}"
        );
    }
}
