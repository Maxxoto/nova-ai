//! The note a finished meeting owes the vault: one day's file, one section.
//!
//! `meeting_session` leaves a closed meeting on disk and `meeting_recorder`
//! knows it ended, but nothing writes the part a person reads. This module is
//! that step, and it is deterministic on purpose: the transcript is rendered as
//! it was heard — one bullet per line, in order, carrying the `[mm:ss]` the line
//! started at — instead of asking a model for a summary while the shell holds
//! the call's audio. The transcript stays the note's provenance, so a reader can
//! check a line against the meeting rather than trusting a paraphrase of it.
//!
//! Where it lands is the Python writer's rule
//! (`app/infrastructure/meeting/writer.py`): Obsidian keeps one note per day, so
//! the meeting becomes a `## <title>` section of `<vault>/<YYYY-MM-DD>.md`
//! instead of a file nobody opens beside it. Two safeguards come with that rule,
//! because the write runs unattended seconds after a call nobody is watching:
//! the day's note is never truncated (the new text is assembled in full, written
//! to a temp file in the same directory, and renamed over the target), and a
//! path that resolves out of the configured vault is refused rather than
//! followed. R7 of `docs/prd/meeting-secretary.md`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::meeting_session::{self, MeetingSessionStore, SessionRecord, TranscriptLine};

/// One note per day, the file name Obsidian's daily notes default to — the same
/// pattern `meeting.writer.DAILY_NOTE_FORMAT` expands.
pub const DAILY_NOTE_FORMAT: &str = "{date}.md";

/// The title a meeting has when the person did not name one. The section always
/// needs a heading to be found under, so the fallback is here rather than left
/// to a caller that might forget it.
pub const DEFAULT_TITLE: &str = "Meeting";

/// Where the rendered document's front matter opens and closes.
const FRONT_MATTER_FENCE: &str = "\n---\n";

/// The note for one meeting, ready to be appended: YAML front matter that names
/// the day, the length, the rule and the session, then the meeting's own section
/// with one cited bullet per transcript line.
///
/// `day` is an argument rather than a clock read, so the note and the file it is
/// appended to cannot disagree about which day the meeting was on.
pub fn render(
    record: &SessionRecord,
    day: &str,
    title: &str,
    lines: &[TranscriptLine],
) -> String {
    let heading = match title.trim() {
        "" => DEFAULT_TITLE,
        heading => heading,
    };
    let mut document = String::new();
    document.push_str("---\n");
    document.push_str(&format!("date: {day}\n"));
    document.push_str(&format!(
        "duration: {}\n",
        human_duration(record.duration_seconds)
    ));
    document.push_str(&format!("rule: {}\n", record.rule));
    document.push_str(&format!("meeting: {}\n", record.id));
    document.push_str("---\n\n");
    document.push_str(&format!("## {heading}\n\n"));
    for line in lines {
        let text = line.text.trim();
        // A line the model answered with nothing is not said again as an empty
        // bullet: the transcript already records that a window was heard.
        if text.is_empty() {
            continue;
        }
        document.push_str(&format!("- {text} [{}]\n", clock(line.start)));
    }
    document
}

/// One cited line the brain returned for a structured note section.
#[derive(Debug, Deserialize)]
struct DigestLine {
    text: String,
    #[serde(default)]
    chunks: Vec<u64>,
    #[serde(default)]
    chunk: Option<u64>,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    deadline: String,
}

impl DigestLine {
    fn cited_chunks(&self) -> Vec<u64> {
        let mut seen = Vec::new();
        let mut push = |index: u64| {
            if !seen.contains(&index) {
                seen.push(index);
            }
        };
        if self.chunks.is_empty() {
            if let Some(index) = self.chunk {
                push(index);
            }
        } else {
            for index in &self.chunks {
                push(*index);
            }
        }
        seen
    }

    fn commitment(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let owner = self.owner.trim();
        let deadline = self.deadline.trim();
        if !owner.is_empty() {
            parts.push(format!("owner: {owner}"));
        }
        if !deadline.is_empty() {
            parts.push(format!("deadline: {deadline}"));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", parts.join("; "))
        }
    }
}

/// The structured digest the brain returns for a finished meeting (RFC-0019).
#[derive(Debug, Deserialize, Default)]
struct StructuredDigest {
    #[serde(default)]
    summary: Vec<DigestLine>,
    #[serde(default)]
    decisions: Vec<DigestLine>,
    #[serde(default)]
    action_items: Vec<DigestLine>,
    #[serde(default)]
    language: String,
}

/// The params the shell sends to the brain's `meeting.summarize` RPC.
pub fn summary_request(
    root: &Path,
    title: &str,
    record: &SessionRecord,
) -> Result<Value, String> {
    let lines = transcript(root, &record.id)?;
    let mut sources: Vec<String> = Vec::new();
    for line in &lines {
        if let Some(source) = line.source {
            let label = match source {
                crate::meeting_session::TranscriptSource::Microphone => "microphone",
                crate::meeting_session::TranscriptSource::Call => "call",
            };
            if !sources.iter().any(|existing| existing == label) {
                sources.push(label.to_string());
            }
        }
    }
    let chunks = serde_json::to_value(&lines)
        .map_err(|e| format!("encode meeting transcript for summary: {e}"))?;
    Ok(json!({
        "title": title,
        "rule": record.rule,
        "started_ms": record.started_ms,
        "duration_seconds": record.duration_seconds,
        "language": "",
        "sources": sources,
        "keyterms": [],
        "chunks": chunks,
    }))
}

/// Renders a structured note (front matter, then Summary, Decisions and Action
/// items, every line citing a real transcript chunk) for `record`.
pub fn render_structured(
    record: &SessionRecord,
    day: &str,
    title: &str,
    lines: &[TranscriptLine],
    digest: &Value,
) -> Result<String, String> {
    let digest: StructuredDigest = serde_json::from_value(digest.clone())
        .map_err(|e| format!("parse meeting digest: {e}"))?;
    let heading = match title.trim() {
        "" => DEFAULT_TITLE,
        heading => heading,
    };
    let heard: HashMap<u64, &TranscriptLine> =
        lines.iter().map(|line| (line.index, line)).collect();
    let language = match digest.language.trim() {
        "" => "unknown",
        language => language,
    };
    let mut document = String::new();
    document.push_str("---\n");
    document.push_str(&format!("date: {day}\n"));
    document.push_str(&format!(
        "duration: {}\n",
        human_duration(record.duration_seconds)
    ));
    document.push_str(&format!("rule: {}\n", record.rule));
    document.push_str(&format!("meeting: {}\n", record.id));
    document.push_str(&format!("language: {language}\n"));
    document.push_str("---\n\n");
    document.push_str(&format!("## {heading}\n\n"));

    let sections: [(&str, &[DigestLine]); 3] = [
        ("Summary", &digest.summary),
        ("Decisions", &digest.decisions),
        ("Action items", &digest.action_items),
    ];
    for (section, items) in sections {
        document.push_str(&format!("## {section}\n\n"));
        if items.is_empty() {
            document.push_str("_None noted._\n\n");
            continue;
        }
        for item in items {
            let text = item.text.trim();
            if text.is_empty() {
                continue;
            }
            let indexes = item.cited_chunks();
            if indexes.is_empty() {
                return Err(format!(
                    "the {section} line {text:?} cites no transcript chunk"
                ));
            }
            let mut citations = Vec::new();
            for index in indexes {
                let chunk = heard.get(&index).ok_or_else(|| {
                    format!(
                        "the note cites transcript line {index}, which this meeting does not have"
                    )
                })?;
                citations.push(format!("[chunk {index} · {}]", clock(chunk.start)));
            }
            document.push_str(&format!(
                "- {text}{} {}\n",
                item.commitment(),
                citations.join(" ")
            ));
        }
        document.push('\n');
    }
    Ok(document.trim_end().to_string() + "\n")
}

/// Writes the structured note the brain returned into the day's vault note,
/// keeping the same append-only and atomic-replace rules as the flat note.
pub fn write_structured(
    root: &Path,
    vault: &Path,
    title: &str,
    record: &SessionRecord,
    digest: &Value,
) -> Result<PathBuf, String> {
    let lines = transcript(root, &record.id)?;
    let day = day_of(record.started_ms);
    let document = render_structured(record, &day, title, &lines, digest)?;
    append(vault, &day, &document)
}

/// Renders the meeting `record` from the transcript its session kept and appends
/// it into the day's note in `vault`; returns the file that was written.
///
/// `root` is the store the session lives under (the shell's app data dir), so
/// the transcript is read through the same `meeting_session` helpers that wrote
/// it — a note cannot quote a line the meeting does not have.
pub fn write(
    root: &Path,
    vault: &Path,
    title: &str,
    record: &SessionRecord,
) -> Result<PathBuf, String> {
    let lines = transcript(root, &record.id)?;
    let day = day_of(record.started_ms);
    append(vault, &day, &render(record, &day, title, &lines))
}

/// Appends one rendered meeting into `<vault>/<day>.md`, under the section the
/// document already carries.
///
/// A day's note that exists keeps every byte of it — its own front matter too,
/// which is why the meeting's is only used when the file is new — and the
/// meeting goes after it, separated by a blank line. The write is a temp file
/// and a rename in the same directory, so a crash mid-write leaves the old note
/// or the new one, never half of one.
pub fn append(vault: &Path, day: &str, document: &str) -> Result<PathBuf, String> {
    let target = daily_note(vault, day)?;
    let (front_matter, body) = split_front_matter(document);

    let current = if target.exists() {
        fs::read_to_string(&target)
            .map_err(|e| format!("read the day's note {}: {e}", target.display()))?
    } else {
        String::new()
    };
    let text = if current.trim().is_empty() {
        match front_matter {
            "" => body.to_string(),
            front_matter => format!("{front_matter}\n{body}"),
        }
    } else {
        format!("{}\n\n{body}", current.trim_end_matches('\n'))
    };

    replace(&target, &text)?;
    Ok(target)
}

/// The transcript a closed session kept, read back through the store's own
/// directory and file name (`transcript.jsonl`, one `TranscriptLine` per line).
pub fn transcript(root: &Path, id: &str) -> Result<Vec<TranscriptLine>, String> {
    let path = MeetingSessionStore::open(root)
        .dir(id)
        .join(meeting_session::TRANSCRIPT_FILE);
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("read transcript {}: {e}", path.display()))?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|e| format!("parse transcript line of {id}: {e}"))
        })
        .collect()
}

/// The local day a meeting started on, in the `YYYY-MM-DD` the daily note's name
/// carries. The capture store already maps an instant to a local day, so the
/// note and the timeline name a day the same way.
pub fn day_of(started_ms: u64) -> String {
    crate::capture_store::local_day(
        started_ms,
        crate::capture_store::local_utc_offset_secs(),
    )
    .day
}

/// The file name the meeting's day is kept in, from the same pattern the Python
/// writer expands.
pub fn daily_note_name(day: &str) -> String {
    DAILY_NOTE_FORMAT.replace("{date}", day)
}

/// A position in the call as `mm:ss`, or `h:mm:ss` past the first hour — the
/// citation `note.py` writes beside a line, so both sides read the same clock.
pub fn clock(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    let (hours, rest) = (total / 3600, total % 3600);
    let (minutes, secs) = (rest / 60, rest % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// How long the meeting ran, the way a person would say it out loud — the front
/// matter's `duration`, in the words `note.human_duration` uses.
pub fn human_duration(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    let (hours, rest) = (total / 3600, total % 3600);
    let (minutes, secs) = (rest / 60, rest % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m {secs:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

/// The day's note, refused when the path it lands on resolves out of the vault.
///
/// A day is a date, but the name is joined onto a path, so the check is on the
/// path that results: a note that exists is resolved through any symlink, and a
/// note that does not is resolved through its directory. A vault whose
/// `<day>.md` points into `~/Documents` would otherwise write outside the vault
/// the person configured.
pub(crate) fn daily_note(vault: &Path, day: &str) -> Result<PathBuf, String> {
    let root = vault.canonicalize().map_err(|e| {
        format!(
            "the vault {} is not a directory that exists: {e}",
            vault.display()
        )
    })?;
    if !root.is_dir() {
        return Err(format!("the vault {} is not a directory", vault.display()));
    }

    let name = daily_note_name(day);
    let target = root.join(&name);
    let resolved = match target.canonicalize() {
        Ok(resolved) => resolved,
        Err(_) => {
            let parent = target
                .parent()
                .ok_or_else(|| format!("{} has no parent directory", target.display()))?;
            parent
                .canonicalize()
                .map_err(|e| format!("resolve {}: {e}", parent.display()))?
                .join(&name)
        }
    };
    if !resolved.starts_with(&root) {
        return Err(format!(
            "{} resolves outside the vault {}; refusing to access it",
            target.display(),
            root.display()
        ));
    }
    Ok(target)
}

/// The document's front matter and the body it introduces.
///
/// A daily note has one front matter block at most and it is the note's own, so
/// an appended meeting contributes its body only. A document with no front
/// matter is all body.
fn split_front_matter(document: &str) -> (&str, &str) {
    let opening = "---\n";
    if !document.starts_with(opening) {
        return ("", document.trim_start_matches('\n'));
    }
    match document[opening.len()..].find(FRONT_MATTER_FENCE) {
        Some(offset) => {
            let end = opening.len() + offset + FRONT_MATTER_FENCE.len();
            (&document[..end], document[end..].trim_start_matches('\n'))
        }
        // A fence that never closes is not front matter; writing it as a body
        // keeps every byte the renderer produced.
        None => ("", document),
    }
}

/// Writes `text` to `target` through a temp file in the same directory, so the
/// rename is atomic and a half-written note is never installed over a whole one.
fn replace(target: &Path, text: &str) -> Result<(), String> {
    let dir = target
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", target.display()))?;
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("note");
    let temp = dir.join(format!(".{name}.tmp-{}", std::process::id()));

    fs::write(&temp, text).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("write {}: {e}", temp.display())
    })?;
    fs::rename(&temp, target).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("install {} at {}: {e}", temp.display(), target.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_session::{CloseReason, SessionStatus};
    use crate::voice::TARGET_RATE;
    use std::fs;

    fn line(index: u64, start: f64, end: f64, text: &str) -> TranscriptLine {
        TranscriptLine {
            index,
            start,
            end,
            text: text.to_string(),
            source: None,
            speaker: None,
        }
    }

    fn record(duration_seconds: f64) -> SessionRecord {
        SessionRecord {
            id: "01J0MEETING".to_string(),
            status: SessionStatus::Closed,
            rule: "manual".to_string(),
            started_ms: 1_766_000_000_000,
            ended_ms: Some(1_766_000_090_000),
            close_reason: Some(CloseReason::UserStopped),
            duration_seconds,
            sample_rate: TARGET_RATE,
            channels: 1,
            format: "pcm_s16le".to_string(),
            audio_bytes: 0,
            transcript_chunks: 2,
        }
    }

    #[test]
    fn renders_front_matter_duration_and_citations() {
        let lines = [
            line(0, 0.0, 2.5, "let's ship it"),
            line(1, 65.0, 70.0, "i'll write it down"),
            // A window the model answered with nothing is not an empty bullet.
            line(2, 80.0, 90.0, "   "),
        ];
        let document = render(&record(90.0), "2026-12-10", "Meet with Andi", &lines);

        assert!(
            document.starts_with(
                "---\ndate: 2026-12-10\nduration: 1m 30s\nrule: manual\nmeeting: 01J0MEETING\n---\n"
            ),
            "front matter names the day, the length, the rule and the session: {document}"
        );
        assert!(
            document.contains("## Meet with Andi"),
            "the meeting is a section a person can find: {document}"
        );
        // Where a line was said, as the citation the note carries.
        assert!(document.contains("- let's ship it [00:00]"), "{document}");
        assert!(
            document.contains("- i'll write it down [01:05]"),
            "a line past the first minute is cited in mm:ss: {document}"
        );
        assert_eq!(
            document.matches("- ").count(),
            2,
            "only the lines that said something become bullets: {document}"
        );

        // A meeting the person did not name still has a heading to be found
        // under, and past the first hour the clock carries the hour.
        let unnamed = render(&record(3_725.0), "2026-12-10", "  ", &lines[..1]);
        assert!(unnamed.contains("## Meeting"), "{unnamed}");
        assert!(unnamed.contains("duration: 1h 02m 05s"), "{unnamed}");
        assert_eq!(clock(3_725.0), "1:02:05");
    }

    #[test]
    fn appends_to_the_days_note_instead_of_replacing_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path();
        let target = vault.join(daily_note_name("2026-12-10"));
        fs::write(
            &target,
            "---\ndate: 2026-12-10\ntags: [daily]\n---\n\nWhat I did this morning.\n",
        )
        .expect("the person's own note for the day");

        let lines = [line(0, 0.0, 2.5, "let's ship it")];
        let document = render(&record(90.0), "2026-12-10", "Meet with Andi", &lines);
        let written = append(vault, "2026-12-10", &document).expect("append");

        assert_eq!(
            fs::canonicalize(&written).expect("canonical write"),
            fs::canonicalize(&target).expect("canonical target"),
            "the meeting joins the day's own note"
        );
        let text = fs::read_to_string(&written).expect("read the day back");
        assert!(
            text.contains("What I did this morning."),
            "the person's words are still there: {text}"
        );
        assert!(
            text.contains("tags: [daily]"),
            "the day's own front matter is kept: {text}"
        );
        assert_eq!(
            text.matches("date:").count(),
            1,
            "the meeting adds no second front matter: {text}"
        );
        assert!(text.contains("## Meet with Andi"), "{text}");
        assert!(text.contains("- let's ship it [00:00]"), "{text}");
        // Appended, not prepended: the day as it was reads first.
        assert!(
            text.find("What I did this morning.").expect("old text")
                < text.find("## Meet with Andi").expect("meeting heading"),
            "{text}"
        );

        // A second meeting the same day appends again, under its own heading.
        let later = render(&record(60.0), "2026-12-10", "Standup", &lines);
        append(vault, "2026-12-10", &later).expect("append the second");
        let text = fs::read_to_string(&written).expect("read the day back");
        assert!(text.contains("## Meet with Andi"), "{text}");
        assert!(text.contains("## Standup"), "{text}");
    }

    #[test]
    fn refuses_a_note_path_outside_the_vault() {
        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).expect("the vault");
        let document = render(&record(60.0), "2026-12-10", "Meet with Andi", &[]);

        // A "day" that walks out of the vault would put the note beside it. The
        // day normally comes from `day_of`; the guard is here because the name
        // is joined onto a path either way.
        let error = append(&vault, "../outside", &document).expect_err("refused");
        assert!(
            error.contains("outside the vault"),
            "the refusal names what it refused: {error}"
        );
        assert!(
            !dir.path().join("outside.md").exists(),
            "nothing was written outside the vault"
        );

        // A vault that is not a directory is refused before anything is joined.
        let file = dir.path().join("not-a-vault.md");
        fs::write(&file, "notes, not a vault").expect("a file");
        let error = daily_note(&file, "2026-12-10").expect_err("a file is not a vault");
        assert!(error.contains("not a directory"), "{error}");
    }

    #[test]
    fn writes_the_transcript_the_session_kept() {
        let store = tempfile::tempdir().expect("store");
        let vault = tempfile::tempdir().expect("vault");
        let mut session = crate::meeting_session::MeetingSession::start(
            store.path(),
            "manual",
            1_766_000_000_000,
        )
        .expect("start");
        let id = session.id().to_string();
        session
            .append_transcript(&line(0, 1.5, 4.0, "let's ship it"))
            .expect("first line");
        session
            .append_transcript(&line(1, 66.0, 70.0, "i'll write it down"))
            .expect("second line");
        let record = session
            .close(CloseReason::UserStopped, 1_766_000_070_000)
            .expect("close");

        let path = write(store.path(), vault.path(), "Meet with Andi", &record).expect("note");
        let text = fs::read_to_string(&path).expect("read the note");

        assert!(
            text.contains(&format!("meeting: {id}")),
            "the note names the session it came from: {text}"
        );
        assert_eq!(
            text.matches("date: ").count(),
            1,
            "a new day's note carries one front matter block: {text}"
        );
        assert!(text.contains("## Meet with Andi"), "{text}");
        assert!(
            text.contains("- let's ship it [00:02]"),
            "the bullets are the session's own lines: {text}"
        );
        assert!(text.contains("- i'll write it down [01:06]"), "{text}");
    }
}
