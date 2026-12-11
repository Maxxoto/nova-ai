//! Voice output identity (RFC-0014).
//!
//! The Kokoro voice ids the app can speak with are a closed vocabulary, not an
//! open string: `say` used to accept any macOS voice name, and a profile that
//! carried one reached the engine as `Voice not found: Tingting` on every
//! read-aloud. R2 needs the default and the id shape to migrate such a profile
//! on load; R7 is the catalogue and the language row — the ten voices the app
//! offers, each with the one line that says what it sounds like.

/// The default English voice, and the language default every migrated voice
/// becomes until a second language group ships (RFC-0014 §4.6).
pub const DEFAULT_VOICE: &str = "af_heart";

/// The languages the app can speak, as a closed set (RFC-0014 §4.6).
///
/// One variant until a group ships: the row exists so the next language has a
/// place to go, and so the settings file records the language the voice speaks
/// instead of leaving it implied by an id prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtsLanguage {
    /// English.
    En,
}

impl TtsLanguage {
    /// Reads the `tts.language` setting. Anything this build does not serve —
    /// a typo, a value from a newer build, an empty string — is English, the
    /// only language whose voices are in the pack today.
    pub fn from_setting(raw: &str) -> Self {
        match raw {
            "en" => TtsLanguage::En,
            _ => TtsLanguage::En,
        }
    }

    /// The spelling the setting stores and the picker sends.
    pub fn name(self) -> &'static str {
        match self {
            TtsLanguage::En => "en",
        }
    }

    /// The language as a row and a sentence name it, never as a parameter.
    pub fn label(self) -> &'static str {
        match self {
            TtsLanguage::En => "English",
        }
    }
}

/// The picker's two headings (RFC-0014 §4.6): five voices each, so a person
/// looking for a male narrator does not read ten names to find one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGroup {
    /// Female English voices.
    FemaleEnglish,
    /// Male English voices.
    MaleEnglish,
}

impl VoiceGroup {
    /// The heading, as the picker renders it (`Female English · 5`).
    pub fn label(self) -> &'static str {
        match self {
            VoiceGroup::FemaleEnglish => "Female English",
            VoiceGroup::MaleEnglish => "Male English",
        }
    }
}

/// One voice the app offers: the id the engine speaks, the name a person picks,
/// and the line that says what it sounds like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TtsVoice {
    /// The Kokoro id, exactly as the voicepack names it.
    pub id: &'static str,
    /// The name the picker shows.
    pub name: &'static str,
    /// Which heading it sits under.
    pub group: VoiceGroup,
    /// One line the app owns — not the model card's prose, so the wording can
    /// be edited without touching the engine.
    pub description: &'static str,
}

/// The ten voices this build offers (RFC-0014 §4.6). The only source of a
/// picker entry: `tts_kokoro_voices` intersects it with what the engine reports,
/// so a pack that lost an entry cannot become a dead option and an id this list
/// does not name cannot reach the picker.
pub const VOICES: [TtsVoice; 10] = [
    TtsVoice {
        id: "af_heart",
        name: "Heart",
        group: VoiceGroup::FemaleEnglish,
        description: "Warm and natural — the default narration voice.",
    },
    TtsVoice {
        id: "af_bella",
        name: "Bella",
        group: VoiceGroup::FemaleEnglish,
        description: "Energetic and expressive delivery.",
    },
    TtsVoice {
        id: "af_nova",
        name: "Nova",
        group: VoiceGroup::FemaleEnglish,
        description: "Crisp and clear, for product voiceovers.",
    },
    TtsVoice {
        id: "af_sky",
        name: "Sky",
        group: VoiceGroup::FemaleEnglish,
        description: "Bright and conversational.",
    },
    TtsVoice {
        id: "bf_emma",
        name: "Emma",
        group: VoiceGroup::FemaleEnglish,
        description: "Polished British narration.",
    },
    TtsVoice {
        id: "am_adam",
        name: "Adam",
        group: VoiceGroup::MaleEnglish,
        description: "Steady, general-purpose narration.",
    },
    TtsVoice {
        id: "am_michael",
        name: "Michael",
        group: VoiceGroup::MaleEnglish,
        description: "Clear and restrained delivery.",
    },
    TtsVoice {
        id: "am_onyx",
        name: "Onyx",
        group: VoiceGroup::MaleEnglish,
        description: "Deep vocal timbre.",
    },
    TtsVoice {
        id: "am_puck",
        name: "Puck",
        group: VoiceGroup::MaleEnglish,
        description: "Casual and lighter — vlog style.",
    },
    TtsVoice {
        id: "bm_fable",
        name: "Fable",
        group: VoiceGroup::MaleEnglish,
        description: "Storytelling and audiobook narration.",
    },
];

/// The voice a language speaks when nothing else is chosen.
pub fn default_voice(language: TtsLanguage) -> &'static str {
    match language {
        TtsLanguage::En => DEFAULT_VOICE,
    }
}

/// The catalogue narrowed to what the engine can actually speak: `VOICES`
/// intersected with the ids the voicepack reports, in catalogue order.
pub fn catalogue(engine_voices: &[String]) -> Vec<&'static TtsVoice> {
    VOICES
        .iter()
        .filter(|voice| engine_voices.iter().any(|id| id == voice.id))
        .collect()
}

/// Whether a stored voice is one this build offers. A single id must be in the
/// catalogue; a `+`-joined mix is not a catalogue entry but is a voice the
/// engine parses, so it stays a choice rather than being replaced (R2).
pub fn is_offered(id: &str) -> bool {
    if id.contains('+') {
        return is_kokoro_id(id);
    }
    VOICES.iter().any(|voice| voice.id == id)
}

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

    /// R7: ten voices, five per heading, so the picker's two groups are the
    /// RFC-0014 §4.6 table and not a list that grew by accident.
    #[test]
    fn catalogue_is_ten_voices_five_female_five_male() {
        assert_eq!(VOICES.len(), 10, "the catalogue is ten voices");
        let female = VOICES
            .iter()
            .filter(|voice| voice.group == VoiceGroup::FemaleEnglish)
            .count();
        let male = VOICES
            .iter()
            .filter(|voice| voice.group == VoiceGroup::MaleEnglish)
            .count();
        assert_eq!(female, 5, "five female English voices");
        assert_eq!(male, 5, "five male English voices");
        assert_eq!(
            VoiceGroup::FemaleEnglish.label(),
            "Female English",
            "the heading the picker draws"
        );
        for voice in VOICES {
            assert!(!voice.description.is_empty(), "{} needs a line", voice.id);
            assert!(voice.description.len() < 60, "{}'s line is one line", voice.id);
            assert!(voice.name.chars().next().is_some_and(|c| c.is_uppercase()));
        }
        assert_eq!(
            default_voice(TtsLanguage::En),
            DEFAULT_VOICE,
            "the language default is the catalogue's own default"
        );
        assert!(catalogue(&[]).is_empty(), "no pack, no options");
    }

    /// R7: every id the catalogue offers is really in the voicepack the app
    /// downloads. The pack is a 28 MB binary this test must not need, so the
    /// census RFC-0014 §4.6 measured (`voices.md`, all 54 entries) is the
    /// fixture: a catalogue entry the pack lost fails here, in CI, by name.
    #[test]
    fn every_catalogue_voice_exists_in_the_shipped_pack() {
        let census = include_str!(
            "../../../docs/evidence/2026-12-11/kokoro-one-voice/voices.md"
        );
        let mut pack: Vec<&str> = Vec::new();
        let mut rest = census;
        while let Some(start) = rest.find('\'') {
            rest = &rest[start + 1..];
            let Some(end) = rest.find('\'') else { break };
            pack.push(&rest[..end]);
            rest = &rest[end + 1..];
        }
        pack.sort_unstable();
        pack.dedup();
        let entries = pack
            .iter()
            .filter(|id| {
                id.split_once('_').is_some()
                    && id
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            })
            .count();
        assert_eq!(entries, 54, "the census lists all 54 pack entries");
        for voice in VOICES {
            assert!(
                pack.contains(&voice.id),
                "{} is in the catalogue but not in the shipped voicepack",
                voice.id
            );
        }
    }

    /// R7: the picker is the catalogue, not the pack. The pack holds 54 voices
    /// (28 English); the ten this build offers are what comes back, in
    /// catalogue order, and a voice the list does not name never appears.
    #[test]
    fn hidden_engine_voice_cannot_reach_the_picker() {
        let pack: Vec<String> = [
            "af_sarah",
            "af_heart",
            "zf_xiaoni",
            "am_adam",
            "bm_george",
            "af_bella",
        ]
        .iter()
        .map(|id| id.to_string())
        .collect();
        let offered: Vec<&str> = catalogue(&pack).iter().map(|voice| voice.id).collect();
        assert_eq!(
            offered,
            vec!["af_heart", "af_bella", "am_adam"],
            "only catalogue ids the pack still carries, in catalogue order"
        );
        assert!(
            !offered.contains(&"af_sarah") && !offered.contains(&"zf_xiaoni"),
            "a pack voice the catalogue does not name is not a picker entry"
        );
        assert!(is_offered("af_heart"), "a catalogue id is offered");
        assert!(
            !is_offered("af_sarah"),
            "a real pack voice outside the catalogue is not offered"
        );
        assert!(
            is_offered("af_bella.5+af_sky.5"),
            "a stored mix the engine parses stays a choice (R2)"
        );
    }

    /// R7: `tts.language` is the same closed set `stt_language` is — an
    /// unreadable value reads as the one language this build serves, and the
    /// store writes back the name, never the sentence.
    #[test]
    fn unknown_language_reads_as_english() {
        for raw in ["", "zh", "EN", "english", "en-US", "id"] {
            let language = TtsLanguage::from_setting(raw);
            assert_eq!(
                language,
                TtsLanguage::En,
                "{raw:?} is not a language this build serves, so it reads as English"
            );
            assert_eq!(language.name(), "en");
            assert_eq!(language.label(), "English");
        }
        assert_eq!(TtsLanguage::from_setting("en"), TtsLanguage::En);
    }
}
