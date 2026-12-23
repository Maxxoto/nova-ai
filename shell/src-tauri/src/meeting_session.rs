//! One meeting, on disk: its audio and its transcript, closed with an ending.
//!
//! A meeting is the one recording that outlives the window the user was looking
//! at, so it cannot live in memory the way an ask does. While the call runs the
//! mixed timeline (`mixer::TimelineMixer`) and the chunks the transcriber heard
//! are appended to files under the capture store's own root; when the rule
//! stops matching or the user stops the meeting, the session is closed with the
//! reason it ended and the counts it holds.
//!
//! The disk is the whole truth. The manifest is rewritten atomically (temp file
//! then rename, the pattern the thumbnail cache uses), the files are appended
//! rather than buffered, and a reader takes a session's length from the bytes
//! actually on disk — so a meeting the app died in the middle of reads back as
//! `recording` with everything it heard, and a later run can still write the
//! note it owes.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::voice::TARGET_RATE;

/// Where meetings live, under the capture store's root (`CaptureStore::open`).
pub const MEETINGS_DIR: &str = "meetings";
pub const MANIFEST_FILE: &str = "session.json";
pub const AUDIO_FILE: &str = "audio.wav";
pub const TRANSCRIPT_FILE: &str = "transcript.jsonl";

const CHANNELS: u16 = 1;
const BYTES_PER_SAMPLE: u64 = 2;
const WAV_HEADER_BYTES: u64 = 44;

pub type Result<T> = std::result::Result<T, String>;

/// Whether a meeting is still being recorded or has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Recording,
    Closed,
}

/// Why a meeting ended: the window stopped being a meeting, or the user
/// stopped it. Both keep what was already heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    RuleEnded,
    UserStopped,
}

/// Which side of the call a transcript line was heard on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptSource {
    Microphone,
    Call,
}

/// One chunk the transcriber heard, at the place in the call it was said.
///
/// The field names match the Python `TranscriptChunk`
/// (`app.infrastructure.meeting.chunker`) so both sides read the same line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptLine {
    pub index: u64,
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// The side of the call the window was heard on; `None` for transcripts
    /// written before the shell recorded source labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TranscriptSource>,
    /// Optional speaker cluster when one is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// What the manifest holds: enough to find a meeting, read it, and know whether
/// it is finished — no index to rebuild and no state to lose on restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub status: SessionStatus,
    /// The window rule that made this a meeting.
    pub rule: String,
    pub started_ms: u64,
    #[serde(default)]
    pub ended_ms: Option<u64>,
    #[serde(default)]
    pub close_reason: Option<CloseReason>,
    pub duration_seconds: f64,
    pub sample_rate: u32,
    pub channels: u16,
    /// The audio file's sample encoding: the chunker's own int16-le PCM.
    pub format: String,
    pub audio_bytes: u64,
    pub transcript_chunks: u64,
}

/// A meeting being recorded: two files appended as the call runs, one manifest
/// that says where it stands.
pub struct MeetingSession {
    id: String,
    dir: PathBuf,
    record: SessionRecord,
    audio: File,
    transcript: File,
}

impl MeetingSession {
    /// Begins a meeting found by `rule`, rooted under the capture store.
    pub fn start(root: &Path, rule: impl Into<String>, started_ms: u64) -> Result<Self> {
        let id = Ulid::generate().to_string();
        let dir = root.join(MEETINGS_DIR).join(&id);
        fs::create_dir_all(&dir).map_err(|e| format!("meeting dir: {e}"))?;

        let mut audio = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(dir.join(AUDIO_FILE))
            .map_err(|e| format!("open meeting audio: {e}"))?;
        write_wav_header(&mut audio)?;

        let transcript = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(dir.join(TRANSCRIPT_FILE))
            .map_err(|e| format!("open meeting transcript: {e}"))?;

        let record = SessionRecord {
            id: id.clone(),
            status: SessionStatus::Recording,
            rule: rule.into(),
            started_ms,
            ended_ms: None,
            close_reason: None,
            duration_seconds: 0.0,
            sample_rate: TARGET_RATE,
            channels: CHANNELS,
            format: "pcm_s16le".to_string(),
            audio_bytes: 0,
            transcript_chunks: 0,
        };
        write_manifest(&dir, &record)?;
        Ok(Self {
            id,
            dir,
            record,
            audio,
            transcript,
        })
    }

    /// Reopens a meeting that has not ended — the call the app died in the
    /// middle of, so its note can still be written.
    pub fn resume(root: &Path, id: &str) -> Result<Self> {
        let dir = root.join(MEETINGS_DIR).join(id);
        let record = read_manifest(&dir)?;
        if record.status == SessionStatus::Closed {
            return Err(format!("meeting {id} already ended"));
        }
        let audio = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(AUDIO_FILE))
            .map_err(|e| format!("open meeting audio: {e}"))?;
        let transcript = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(TRANSCRIPT_FILE))
            .map_err(|e| format!("open meeting transcript: {e}"))?;
        Ok(Self {
            id: id.to_string(),
            dir,
            record,
            audio,
            transcript,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn record(&self) -> &SessionRecord {
        &self.record
    }

    /// Appends mixed 16 kHz mono samples to the meeting's audio.
    pub fn append_audio(&mut self, samples: &[f32]) -> Result<()> {
        if self.record.status == SessionStatus::Closed {
            return Err(format!("meeting {} already ended", self.id));
        }
        let mut pcm = Vec::with_capacity(samples.len() * BYTES_PER_SAMPLE as usize);
        for sample in samples {
            pcm.extend_from_slice(&to_i16(*sample).to_le_bytes());
        }
        self.audio
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("seek meeting audio: {e}"))?;
        self.audio
            .write_all(&pcm)
            .map_err(|e| format!("append meeting audio: {e}"))
    }

    /// Appends one heard chunk to `transcript.jsonl`.
    pub fn append_transcript(&mut self, chunk: &TranscriptLine) -> Result<()> {
        if self.record.status == SessionStatus::Closed {
            return Err(format!("meeting {} already ended", self.id));
        }
        let line = serde_json::to_string(chunk).map_err(|e| format!("encode chunk: {e}"))?;
        self.transcript
            .write_all(format!("{line}\n").as_bytes())
            .map_err(|e| format!("append meeting transcript: {e}"))
    }

    /// Ends the meeting: the WAV header is finished against the bytes that were
    /// actually written, and the manifest records the ending. A session ends
    /// once; a second close is refused rather than rewriting history.
    pub fn close(&mut self, reason: CloseReason, ended_ms: u64) -> Result<SessionRecord> {
        if self.record.status == SessionStatus::Closed {
            return Err(format!("meeting {} already ended", self.id));
        }
        let written = self
            .audio
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("seek meeting audio: {e}"))?;
        let data_bytes = written.saturating_sub(WAV_HEADER_BYTES);
        finish_wav_header(&mut self.audio, data_bytes)?;
        self.audio
            .sync_all()
            .map_err(|e| format!("sync meeting audio: {e}"))?;
        self.transcript
            .sync_all()
            .map_err(|e| format!("sync meeting transcript: {e}"))?;

        self.record.status = SessionStatus::Closed;
        self.record.ended_ms = Some(ended_ms);
        self.record.close_reason = Some(reason);
        self.record.audio_bytes = data_bytes;
        self.record.duration_seconds = duration_seconds(data_bytes, TARGET_RATE);
        self.record.transcript_chunks = count_chunks(&self.dir.join(TRANSCRIPT_FILE));
        write_manifest(&self.dir, &self.record)?;
        Ok(self.record.clone())
    }
}

/// Reads meetings back from the capture store's root, with no state of its own.
pub struct MeetingSessionStore {
    root: PathBuf,
}

impl MeetingSessionStore {
    pub fn open(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.root.join(MEETINGS_DIR).join(id)
    }

    /// Every meeting on disk, oldest first. A directory whose manifest cannot
    /// be read is skipped rather than poisoning the list; a manifest that says
    /// `recording` is reported with the bytes that are actually there.
    pub fn sessions(&self) -> Vec<SessionRecord> {
        let dir = self.root.join(MEETINGS_DIR);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => return Vec::new(),
        };
        let mut records: Vec<SessionRecord> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|entry| read_manifest(&entry.path()).ok())
            .map(|record| refresh_counts(self.root.join(MEETINGS_DIR).join(&record.id), record))
            .collect();
        records.sort_by_key(|record| record.started_ms);
        records
    }

    /// One meeting by id, from the disk as it is now.
    pub fn record(&self, id: &str) -> Option<SessionRecord> {
        let dir = self.dir(id);
        read_manifest(&dir)
            .ok()
            .map(|record| refresh_counts(dir.clone(), record))
    }
}

/// The second half of the WAV header, written once the audio has stopped.
fn finish_wav_header(audio: &mut File, data_bytes: u64) -> Result<()> {
    let data = u32::try_from(data_bytes).map_err(|_| "meeting audio exceeds 4 GiB".to_string())?;
    audio
        .seek(SeekFrom::Start(4))
        .map_err(|e| format!("seek wav header: {e}"))?;
    audio
        .write_all(&(36 + data).to_le_bytes())
        .map_err(|e| format!("finish wav header: {e}"))?;
    audio
        .seek(SeekFrom::Start(40))
        .map_err(|e| format!("seek wav header: {e}"))?;
    audio
        .write_all(&data.to_le_bytes())
        .map_err(|e| format!("finish wav header: {e}"))?;
    Ok(())
}

/// A canonical 16-bit PCM WAV header for an empty 16 kHz mono file; the two
/// size fields are patched when the meeting ends.
fn write_wav_header(audio: &mut File) -> Result<()> {
    let mut header = Vec::with_capacity(WAV_HEADER_BYTES as usize);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&CHANNELS.to_le_bytes());
    header.extend_from_slice(&TARGET_RATE.to_le_bytes());
    header.extend_from_slice(
        &(TARGET_RATE * CHANNELS as u32 * BYTES_PER_SAMPLE as u32).to_le_bytes(),
    );
    header.extend_from_slice(&(CHANNELS * BYTES_PER_SAMPLE as u16).to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&0u32.to_le_bytes());
    audio
        .write_all(&header)
        .map_err(|e| format!("write wav header: {e}"))
}

/// The manifest, replaced atomically: a killed process leaves either the old
/// manifest or the new one, never half a JSON document.
fn write_manifest(dir: &Path, record: &SessionRecord) -> Result<()> {
    let path = dir.join(MANIFEST_FILE);
    let tmp = dir.join(format!(".{MANIFEST_FILE}.tmp-{}", std::process::id()));
    let text = serde_json::to_string_pretty(record).map_err(|e| format!("encode manifest: {e}"))?;
    let mut file = File::create(&tmp).map_err(|e| format!("write manifest: {e}"))?;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("write manifest: {e}"))?;
    file.sync_all().map_err(|e| format!("sync manifest: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("install manifest: {e}"))
}

fn read_manifest(dir: &Path) -> Result<SessionRecord> {
    let text = fs::read_to_string(dir.join(MANIFEST_FILE))
        .map_err(|e| format!("read manifest {}: {e}", dir.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("parse manifest {}: {e}", dir.display()))
}

/// Takes a record's length from the bytes on disk, so a session whose process
/// died mid-call still reports everything it heard.
fn refresh_counts(dir: PathBuf, mut record: SessionRecord) -> SessionRecord {
    record.audio_bytes = fs::metadata(dir.join(AUDIO_FILE))
        .map(|meta| meta.len().saturating_sub(WAV_HEADER_BYTES))
        .unwrap_or(record.audio_bytes);
    record.duration_seconds = duration_seconds(record.audio_bytes, record.sample_rate);
    record.transcript_chunks = count_chunks(&dir.join(TRANSCRIPT_FILE));
    record
}

fn count_chunks(path: &Path) -> u64 {
    fs::read_to_string(path)
        .map(|text| text.lines().filter(|line| !line.trim().is_empty()).count() as u64)
        .unwrap_or(0)
}

fn duration_seconds(data_bytes: u64, sample_rate: u32) -> f64 {
    let bytes_per_second = sample_rate as f64 * CHANNELS as f64 * BYTES_PER_SAMPLE as f64;
    if bytes_per_second <= 0.0 {
        return 0.0;
    }
    data_bytes as f64 / bytes_per_second
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

impl fmt::Debug for MeetingSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MeetingSession")
            .field("id", &self.id)
            .field("status", &self.record.status)
            .field("rule", &self.record.rule)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::fs;

    /// A 440 Hz tone at half scale: loud enough to be speech, and small enough
    /// that the int16 round trip lands back on the same value.
    fn tone(seconds: f32) -> Vec<f32> {
        let count = (seconds * TARGET_RATE as f32) as usize;
        (0..count)
            .map(|i| (TAU * 440.0 * i as f32 / TARGET_RATE as f32).sin() * 0.5)
            .collect()
    }

    fn chunk(index: u64, text: &str) -> TranscriptLine {
        TranscriptLine {
            index,
            start: index as f64 * 8.0,
            end: index as f64 * 8.0 + 10.0,
            text: text.to_string(),
            source: None,
            speaker: None,
        }
    }

    #[test]
    fn meeting_session_writes_audio_and_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let samples = tone(1.0);

        let mut session =
            MeetingSession::start(root, "Zoom Meeting", 1_700_000_000_000).expect("start");
        let id = session.id().to_string();
        session.append_audio(&samples).expect("audio");
        session
            .append_transcript(&chunk(0, "we ship on friday"))
            .expect("transcript");
        session
            .close(CloseReason::RuleEnded, 1_700_000_061_000)
            .expect("close");

        // Under the capture store's own root, in a directory its id names.
        let session_dir = root.join(MEETINGS_DIR).join(&id);
        assert!(
            session_dir.is_dir(),
            "the meeting lives under the capture store root"
        );

        // The audio is a playable 16 kHz mono WAV holding every sample.
        let wav = fs::read(session_dir.join(AUDIO_FILE)).expect("audio.wav");
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1, "PCM");
        assert_eq!(
            u16::from_le_bytes([wav[22], wav[23]]),
            1,
            "one channel: the timeline is already mixed"
        );
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            TARGET_RATE,
            "the rate the mixer emits"
        );
        let data = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(data, samples.len() * 2, "every sample was written");
        assert_eq!(
            wav.len(),
            WAV_HEADER_BYTES as usize + data,
            "the header describes the file it sits in"
        );
        let stored: Vec<i16> = wav[WAV_HEADER_BYTES as usize..]
            .chunks_exact(2)
            .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
            .collect();
        let expected: Vec<i16> = samples.iter().map(|sample| to_i16(*sample)).collect();
        assert_eq!(
            stored, expected,
            "the audio is the timeline that was mixed, sample for sample"
        );

        // The transcript is JSON lines: one chunk, and where in the call it was.
        let transcript =
            fs::read_to_string(session_dir.join(TRANSCRIPT_FILE)).expect("transcript.jsonl");
        let lines: Vec<&str> = transcript.lines().collect();
        assert_eq!(lines.len(), 1);
        let line: serde_json::Value = serde_json::from_str(lines[0]).expect("json line");
        assert_eq!(line["index"], 0);
        assert_eq!(line["start"], 0.0);
        assert_eq!(line["end"], 10.0);
        assert_eq!(line["text"], "we ship on friday");

        // The manifest says the meeting ended, why, and what it kept.
        let manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(session_dir.join(MANIFEST_FILE)).expect("session.json"),
        )
        .expect("manifest json");
        assert_eq!(manifest["status"], "closed");
        assert_eq!(manifest["close_reason"], "rule_ended");
        assert_eq!(manifest["rule"], "Zoom Meeting");
        assert_eq!(manifest["started_ms"], 1_700_000_000_000u64);
        assert_eq!(manifest["ended_ms"], 1_700_000_061_000u64);
        assert_eq!(manifest["transcript_chunks"], 1);
        assert_eq!(manifest["duration_seconds"], 1.0);

        // A restart carries no in-memory state: the disk is the whole truth.
        let recovered = MeetingSessionStore::open(root).sessions();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].id, id);
        assert_eq!(recovered[0].status, SessionStatus::Closed);
        assert_eq!(recovered[0].close_reason, Some(CloseReason::RuleEnded));
        assert_eq!(recovered[0].duration_seconds, 1.0);
    }

    #[test]
    fn a_meeting_that_never_closed_is_still_there_after_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();

        // The app was killed mid-call: no close(), so nothing wrote an ending.
        let mut session =
            MeetingSession::start(root, "Meet - abc-defg-hij", 1_700_000_000_000).expect("start");
        let id = session.id().to_string();
        session.append_audio(&tone(0.5)).expect("audio");
        session
            .append_transcript(&chunk(0, "the first decision"))
            .expect("transcript");
        drop(session);

        let recovered = MeetingSessionStore::open(root).sessions();
        assert_eq!(recovered.len(), 1);
        assert_eq!(
            recovered[0].status,
            SessionStatus::Recording,
            "a meeting with no ending reads as still recording, not as lost"
        );
        assert!(
            recovered[0].duration_seconds > 0.0,
            "the half-written audio is counted, not assumed away"
        );

        // A half-noted meeting can still be written: resume appends, and the
        // chunk from before the restart is not lost to the reopen.
        let mut resumed = MeetingSession::resume(root, &id).expect("resume");
        resumed
            .append_transcript(&chunk(1, "and the second one"))
            .expect("transcript");
        resumed
            .close(CloseReason::UserStopped, 1_700_000_030_000)
            .expect("close");

        let transcript = fs::read_to_string(root.join(MEETINGS_DIR).join(&id).join(TRANSCRIPT_FILE))
            .expect("transcript.jsonl");
        assert_eq!(
            transcript.lines().count(),
            2,
            "the chunk written before the restart survives it"
        );
        let recovered = MeetingSessionStore::open(root).sessions();
        assert_eq!(recovered[0].status, SessionStatus::Closed);
        assert_eq!(recovered[0].close_reason, Some(CloseReason::UserStopped));
        assert_eq!(recovered[0].transcript_chunks, 2);
    }

    #[test]
    fn both_endings_are_written_to_the_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (reason, expected) in [
            (CloseReason::RuleEnded, "rule_ended"),
            (CloseReason::UserStopped, "user_stopped"),
        ] {
            let root = dir.path().join(expected);
            let mut session =
                MeetingSession::start(&root, "Zoom Meeting", 1_700_000_000_000).expect("start");
            let id = session.id().to_string();
            session.close(reason, 1_700_000_001_000).expect("close");
            let manifest: serde_json::Value = serde_json::from_str(
                &fs::read_to_string(root.join(MEETINGS_DIR).join(&id).join(MANIFEST_FILE))
                    .expect("session.json"),
            )
            .expect("manifest json");
            assert_eq!(manifest["close_reason"], expected);
        }
    }

    #[test]
    fn a_closed_session_is_not_reopened_or_reclosed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let mut session =
            MeetingSession::start(root, "Zoom Meeting", 1_700_000_000_000).expect("start");
        let id = session.id().to_string();
        session
            .close(CloseReason::RuleEnded, 1_700_000_061_000)
            .expect("close");
        assert!(
            session.close(CloseReason::UserStopped, 1_700_000_062_000).is_err(),
            "an ended meeting keeps the ending it already has"
        );
        assert!(
            MeetingSession::resume(root, &id).is_err(),
            "a closed meeting is not reopened for writing"
        );
    }
}
