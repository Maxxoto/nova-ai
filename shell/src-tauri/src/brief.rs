//! The daily brief card (F-12, J6): what the app already knows about
//! yesterday, handed over on the first tray click.
//!
//! The card's shape is fixed by `DESIGN.md:513` — one greeting line, one brief
//! line, at most three memory highlights — because it is read in one glance.
//! The brain returns text, and text arrives with whatever the model felt like
//! producing: paragraphs, a fourth highlight, nothing at all on a thin day.
//! Shaping it here, at the boundary, means every surface that renders a card
//! gets the designed one and no renderer has to defend against a model: each
//! of the three fields is reduced to one line, and a highlight with nothing
//! readable in it is not drawn at all.

use serde::{Deserialize, Serialize};

/// The most memory highlights the design gives the card (`DESIGN.md:513`).
pub const MAX_HIGHLIGHTS: usize = 3;

/// What the one line says when yesterday left nothing in the digest. A thin
/// day is the normal case for a new user, not a failure: the card is still
/// shown, so this line has to be a sentence rather than an empty string. It
/// reports on yesterday, because that is the day the card is about.
const QUIET_DAY: &str = "Nothing in memory from yesterday — a quiet day.";

/// The greeting when the model sent none. The card never opens on a blank
/// line, and the design's companion voice is one word, not an explainer.
const DEFAULT_GREETING: &str = "Hello.";

/// One thing worth remembering from yesterday, as the card shows it. `id` is
/// the memory entry's own id, so a highlight can always be traced back to the
/// store it came from (RFC-0006:130-135, the false-grounding guard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefHighlight {
    pub id: String,
    pub text: String,
}

/// One day's brief, in the shape the design draws: greeting, line, highlights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefCard {
    pub greeting: String,
    pub line: String,
    pub highlights: Vec<BriefHighlight>,
}

impl BriefCard {
    /// Shapes the brain's answer into the designed card.
    ///
    /// A greeting, a line, or a highlight that arrived as paragraphs keeps
    /// its first non-empty line, so a wrapped answer cannot push the card past
    /// one glance. A highlight with no readable text is dropped instead of
    /// drawn as a blank row, and only then is the list capped at three, so an
    /// unreadable highlight does not cost the card one it could have shown.
    /// An answer with nothing in it still produces the card, on the day's
    /// quiet line, because "nothing happened" is information the user came to
    /// the tray for.
    pub fn from_answer(greeting: &str, line: &str, highlights: Vec<BriefHighlight>) -> Self {
        Self {
            greeting: one_line(greeting).unwrap_or_else(|| DEFAULT_GREETING.to_string()),
            line: one_line(line).unwrap_or_else(|| QUIET_DAY.to_string()),
            highlights: highlights
                .into_iter()
                .filter_map(|highlight| {
                    one_line(&highlight.text).map(|text| BriefHighlight {
                        id: highlight.id,
                        text,
                    })
                })
                .take(MAX_HIGHLIGHTS)
                .collect(),
        }
    }
}

/// The first non-empty line of `raw`, trimmed — or nothing when it has none.
fn one_line(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight(id: &str) -> BriefHighlight {
        BriefHighlight {
            id: id.to_string(),
            text: format!("memory {id}"),
        }
    }

    #[test]
    fn card_keeps_the_designed_shape() {
        // An ordinary day: one greeting, one line, three highlights, and the
        // model's fourth one does not reach the card.
        let card = BriefCard::from_answer(
            "Morning, Maxxoto.",
            "Yesterday you shipped the tray brief.",
            vec![
                highlight("m1"),
                highlight("m2"),
                highlight("m3"),
                highlight("m4"),
            ],
        );
        assert_eq!(card.greeting, "Morning, Maxxoto.");
        assert_eq!(card.line, "Yesterday you shipped the tray brief.");
        assert_eq!(card.highlights.len(), MAX_HIGHLIGHTS);
        assert_eq!(
            card.highlights[2].id, "m3",
            "the fourth highlight is dropped"
        );

        // A thin day is the normal case, not the edge: an answer with nothing
        // in it at all still produces a card, on the two fallbacks, never a
        // blank surface.
        let thin = BriefCard::from_answer("", "", Vec::new());
        assert_eq!(thin.greeting, DEFAULT_GREETING, "a card always greets");
        assert_eq!(thin.line, QUIET_DAY, "a card always has its one line");
        assert!(thin.highlights.is_empty());

        // The model answers in paragraphs: each field is one line, not many.
        let wrapped = BriefCard::from_answer(
            "Morning.\n\nMaxxoto",
            "You finished the brief.\nThen you slept.",
            vec![
                BriefHighlight {
                    id: "m1".to_string(),
                    text: "wrote brief.rs\n\nand watched it pass".to_string(),
                },
                BriefHighlight {
                    id: "m2".to_string(),
                    text: "   ".to_string(),
                },
            ],
        );
        assert!(
            !wrapped.greeting.contains('\n'),
            "the greeting is one line: {wrapped:?}"
        );
        assert!(
            !wrapped.line.contains('\n'),
            "the brief is one line: {wrapped:?}"
        );
        assert_eq!(
            wrapped.highlights.len(),
            1,
            "an empty highlight is not drawn: {wrapped:?}"
        );
        assert_eq!(
            wrapped.highlights[0].text, "wrote brief.rs",
            "a highlight is one line: {wrapped:?}"
        );
    }
}
