//! The language a transcript is taken in (PRD `transcribe-my-language` R1).
//!
//! `stt_language` is a closed set — `auto`, `en`, `id` — because it ends up in
//! a speech engine's parameter, and an engine handed a string it does not
//! understand has no way to say so: it transcribes anyway. So an unknown value
//! becomes `auto` here, at the one place the setting is read, instead of
//! travelling on as text. `auto` is not a language of its own: it asks the
//! model to detect one, which is the right default for a multilingual Whisper
//! model and no help for a model that only speaks English (R3).

/// A language the app can pin. Deliberately not an open string: every variant
/// is one the engine below it can actually serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SttLanguage {
    /// Let the model detect the language, once per window it transcribes.
    Auto,
    /// English.
    En,
    /// Indonesian.
    Id,
}

impl SttLanguage {
    /// Reads the `stt_language` setting. Unrecognised input — a typo, a value
    /// from a newer build, an empty string — is `auto`: a settings file must
    /// not be able to crash a recording, and it must not be able to pick a
    /// language nobody asked for.
    pub fn from_setting(raw: &str) -> Self {
        Self::parse(raw).unwrap_or(SttLanguage::Auto)
    }

    /// Reads a spelling a caller writes. Unlike a profile load, a write path
    /// can tell the caller its value is unrecognised, so a command refuses an
    /// unknown language instead of silently storing `auto` (review, PR #231
    /// finding 3).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "auto" => Some(SttLanguage::Auto),
            "en" => Some(SttLanguage::En),
            "id" => Some(SttLanguage::Id),
            _ => None,
        }
    }

    /// The spelling the setting and the engine both use, so a row in Settings
    /// and a parameter handed to the engine name one thing.
    pub fn name(self) -> &'static str {
        match self {
            SttLanguage::Auto => "auto",
            SttLanguage::En => "en",
            SttLanguage::Id => "id",
        }
    }

    /// The language as a sentence names it, for a message a person reads
    /// (`English only, cannot transcribe Indonesian`), never for a parameter.
    pub fn label(self) -> &'static str {
        match self {
            SttLanguage::Auto => "detection",
            SttLanguage::En => "English",
            SttLanguage::Id => "Indonesian",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_listed_names_are_languages() {
        assert_eq!(SttLanguage::from_setting("auto"), SttLanguage::Auto);
        assert_eq!(SttLanguage::from_setting("en"), SttLanguage::En);
        assert_eq!(SttLanguage::from_setting("id"), SttLanguage::Id);
        assert_eq!(SttLanguage::parse("auto"), Some(SttLanguage::Auto));
        assert_eq!(SttLanguage::parse("en"), Some(SttLanguage::En));
        assert_eq!(SttLanguage::parse("id"), Some(SttLanguage::Id));
        assert_eq!(SttLanguage::parse("id-ID"), None);
        for unknown in ["", "EN", "id-ID", "english", "japanese"] {
            assert_eq!(
                SttLanguage::from_setting(unknown),
                SttLanguage::Auto,
                "{unknown:?} is not a language this build serves"
            );
        }
        assert_eq!(SttLanguage::Id.name(), "id");
    }
}
