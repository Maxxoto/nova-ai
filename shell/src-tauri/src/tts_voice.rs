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

/// Whether `id` is shaped like a Kokoro voice id: a two-letter language+gender
/// prefix (`af`, `bm`, `zf`), an underscore, and a lowercase name. Every
/// language in the shipped pack counts, so a real-but-not-yet-offered voice
/// (`zf_xiaoni`) survives the R2 migration — R7's catalogue is what narrows
/// the picker, not this check.
pub fn is_kokoro_id(id: &str) -> bool {
    let Some((prefix, name)) = id.split_once('_') else {
        return false;
    };
    let mut chars = prefix.chars();
    let language = chars.next();
    let gender = chars.next();
    chars.next().is_none()
        && matches!(language, Some('a' | 'b' | 'e' | 'f' | 'h' | 'i' | 'j' | 'p' | 'z'))
        && matches!(gender, Some('f' | 'm'))
        && !name.is_empty()
        && name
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
        ] {
            assert!(!is_kokoro_id(other), "{other:?} is not a kokoro voice id");
        }
    }
}
