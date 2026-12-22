//! The user dictionary's words in the model's answers.
//!
//! The model is never told what the user dictionary holds, so on its own a
//! registered word reaches the screen only as a row of the candidate list,
//! and only when the whole reading is that word. With `[conversion]
//! user_word_min_chars` set, the model's answer is shown with the
//! registered words in place ([`splice`]): in live conversion, and at the
//! head of the model's rows in a candidate list.
//!
//! Nothing here reaches the model. What it is asked, what it answers and
//! what the conversion cache keeps are the same with the setting on or
//! off; the words go in where an answer becomes text to show, which is
//! where it settles at the configured width as well.
mod splice;

use splice::{Lexicon, Piece, splice};

use super::*;

impl InputMethodEngine {
    /// `text`, the model's conversion of `reading`, as it is shown: settled
    /// at the configured width ([`Self::settle_text`]) with the registered
    /// words in place, each spelled as it is registered.
    pub(super) fn settle_model_text(&self, reading: &str, text: &str) -> String {
        self.model_text_shown(reading, text).0
    }

    /// [`Self::settle_model_text`], and whether a registered word took the
    /// place of something the model wrote otherwise — when it did, the
    /// model's own answer is another candidate.
    pub(super) fn model_text_shown(&self, reading: &str, text: &str) -> (String, bool) {
        let pieces = self.with_user_words(reading, text);
        let replaced = pieces.iter().any(Piece::replaces_other_text);
        // The width setting is the model's artifact to fix, not a
        // registered word's: that one is spelled the way its author
        // spelled it (`Wi-Fi` with a half-width hyphen).
        let shown = pieces
            .into_iter()
            .map(|piece| match piece {
                Piece::Model(text) => self.settle_text(&text),
                Piece::Word { word, .. } => word,
            })
            .collect();
        (shown, replaced)
    }

    /// `text` cut where the registered words go ([`splice`]); one piece of
    /// the model's own text when the setting is off or there is no user
    /// dictionary.
    fn with_user_words(&self, reading: &str, text: &str) -> Vec<Piece> {
        let min_chars = self.config.user_word_min_chars;
        let Some(user) = self.dicts.user.as_ref().filter(|_| min_chars > 0) else {
            return vec![Piece::Model(text.to_string())];
        };
        let words = self.word_lookup(text);
        // A reading's first surface is the one the candidate list puts
        // first.
        let registered = |rest: &str| -> Vec<(usize, String)> {
            user.common_prefix_search(rest)
                .into_iter()
                .filter_map(|hit| {
                    let word = hit.candidates.first()?.surface.clone();
                    Some((hit.reading.chars().count(), word))
                })
                .collect()
        };
        splice(
            reading,
            text,
            Lexicon {
                words: &words,
                readings: &karukan_engine::single_kanji_readings,
                registered: &registered,
            },
            min_chars,
        )
    }
}
