//! Voice output identity (RFC-0014).
//!
//! The Kokoro voice ids the app can speak with are a closed vocabulary, not an
//! open string: `say` used to accept any macOS voice name, and a profile that
//! carried one reached the engine as `Voice not found: Tingting` on every
//! read-aloud. R2 needs the default and the id shape to migrate such a profile
//! on load; the ten-voice catalogue and the language row arrive with R7.

/// The default English voice, and the language default every migrated voice
/// becomes until a second language group ships (RFC-0014 §4.6).
pub const DEFAULT_VOICE: &str = "af_heart";

/// Whether `id` is a voice string the engine can parse: one Kokoro voice id,
/// or a `+`-joined mix of them (`af_bella.5+af_sky.5`), each part optionally
/// followed by a `.` and a weight.
///
/// A part is a two-letter language+gender prefix (`af`, `bm`, `zf`), an
/// underscore, and a lowercase name. Every language in the shipped pack
/// counts, so a real-but-not-yet-offered voice (`zf_xiaoni`) survives the R2
/// migration — R7's catalogue is what narrows the picker, not this check.
///
/// The mix syntax is accepted because `TtsEngine::parse_voice_style` speaks it:
/// a stored mix that was rejected here would be replaced by the default voice
/// by a check that claims the string is not a Kokoro id, when the engine would
/// have parsed it.
pub fn is_kokoro_id(id: &str) -> bool {
    !id.is_empty() && id.split('+').all(is_kokoro_part)
}

/// One `+`-separated part of a voice string: `af_sky`, or `af_sky.4`.
fn is_kokoro_part(part: &str) -> bool {
    // The engine splits a part on `.` and rejects anything but two pieces, so
    // `af_sky.4` is a part and `af_sky..4` is not. The weight itself it hands
    // to `str::parse::<f32>`, which is why the check is the same parse, and
    // finite too: `nan` parses, and a NaN style vector speaks nothing.
    let mut pieces = part.split('.');
    let name = pieces.next().unwrap_or_default();
    let weight = pieces.next();
    if pieces.next().is_some() {
        return false;
    }
    if let Some(weight) = weight {
        match weight.parse::<f32>() {
            Ok(value) if value.is_finite() => {}
            _ => return false,
        }
    }

    let Some((prefix, voice)) = name.split_once('_') else {
        return false;
    };
    let mut chars = prefix.chars();
    let language = chars.next();
    let gender = chars.next();
    chars.next().is_none()
        && matches!(language, Some('a' | 'b' | 'e' | 'f' | 'h' | 'i' | 'j' | 'p' | 'z'))
        && matches!(gender, Some('f' | 'm'))
        && !voice.is_empty()
        && voice
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kokoro_ids_are_accepted_and_macos_names_are_not() {
        for id in ["af_heart", "am_adam", "bf_emma", "bm_fable", "zf_xiaoni", "jf_alpha"] {
            assert!(is_kokoro_id(id), "{id} is a kokoro voice id");
        }
        for other in [
            "Tingting",
            "Samantha",
            "",
            "af",
            "af_",
            "_heart",
            "af_Heart",
            "system:af_heart",
            "af-heart",
            "af_heart+",
            "+af_heart",
            "af_heart..5",
            "af_heart.",
            "af_heart.x",
            "af_heart.5.5",
            "af_heart.nan",
        ] {
            assert!(!is_kokoro_id(other), "{other:?} is not a kokoro voice id");
        }
    }

    /// The engine mixes voices with `+` and weights a part with a `.`
    /// (`parse_voice_style`), so a stored mix is a voice the app can speak,
    /// not a macOS name to migrate away from.
    #[test]
    fn a_mixed_voice_is_a_kokoro_voice() {
        for id in ["af_bella.5+af_sky.5", "af_sky.4+af_nicole.5", "zf_xiaoni+af_heart"] {
            assert!(is_kokoro_id(id), "{id} is a mix the engine parses");
        }
    }
}
