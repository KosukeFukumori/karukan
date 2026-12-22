//! Where the user dictionary's words go in the model's answer.
//!
//! The model converts a reading without knowing the user dictionary, so a
//! registered word comes out as whatever the model makes of its reading
//! (らすと as ラスト). This puts the registered word back: the answer is
//! lined up with the reading, and the stretch of it that reads as a
//! registered word is replaced by that word — unless that would cut one of
//! the answer's own words in two.
//!
//! A word of the answer is one of two things:
//!
//! - a dictionary word written with more than hiragana (kanji, katakana,
//!   alphanumerics), where the dictionary reads it the way the reading
//!   does;
//! - a run of katakana or alphanumerics, whether the dictionary has it or
//!   not.
//!
//! Hiragana alone is no word here, and the answer can be cut anywhere
//! inside it. The dictionary has nearly every short run of hiragana as a
//! word (はは, とも, あと), so holding those together would leave no
//! place to cut: これははあとも could never give up はあと.
//!
//! So らすと is not put into イラスト (it would cut イラスト) nor はあと
//! into は跡地 (it would cut 跡地), while 今日はラストを学ぶ and
//! ありがとうはあと take their registered word. What this cannot tell
//! apart is a registered reading that starts with a particle: は後 reads
//! はあと in 宿題は後でやる too.
//!
//! Pure functions of the two strings and the lookups, engine-free.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

/// Longest reading/text lined up; beyond it the answer is left as it is.
const MAX_CHARS: usize = 500;

/// Words starting at the head of a reading: for each, how many reading
/// chars it takes and its surface.
pub(super) type WordLookup<'a> = &'a dyn Fn(&str) -> Vec<(usize, String)>;

/// The readings a kanji has on its own, in hiragana; none for a character
/// that is not listed.
pub(super) type KanjiReadings<'a> = &'a dyn Fn(char) -> &'static [String];

/// What the answer is lined up with the reading by, and what goes into it.
#[derive(Clone, Copy)]
pub(super) struct Lexicon<'a> {
    /// The dictionaries' words.
    pub words: WordLookup<'a>,
    /// What a kanji reads as on its own, for the ones no word covers.
    pub readings: KanjiReadings<'a>,
    /// The user dictionary's words: the ones put into the answer.
    pub registered: WordLookup<'a>,
}

/// A stretch of the answer once the registered words are in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    /// The model's own text.
    Model(String),
    /// A registered word, where the model wrote `was`.
    Word { word: String, was: String },
}

impl Piece {
    /// Whether this is a registered word that took the place of something
    /// else: not the same word the model wrote, widths aside.
    pub(super) fn replaces_other_text(&self) -> bool {
        match self {
            Self::Model(_) => false,
            Self::Word { word, was } => !word.chars().map(fold).eq(was.chars().map(fold)),
        }
    }
}

/// `c` as the reading would spell it, for comparing: katakana as hiragana,
/// a full-width ASCII form as its half-width one.
fn fold(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

fn is_hiragana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309F}')
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々' | '〆')
}

/// Whether `c` makes a word with its like beside it: katakana (`ー`
/// included) and alphanumerics of either width.
fn is_run_char(c: char) -> bool {
    matches!(c, '\u{30A1}'..='\u{30FA}' | '\u{30FC}'..='\u{30FF}')
        || (c.is_alphanumeric() && !is_hiragana(c) && !is_kanji(c))
}

/// A place the text and the reading are lined up at: this many chars of
/// the text read as this many chars of the reading.
type Point = (usize, usize);

/// The dictionary's words starting at one place in the reading: for each,
/// how many reading chars it takes and its surface as it compares
/// ([`fold`]).
type Words = Vec<(usize, Vec<char>)>;

/// One step of lining up, from a point to a later one.
#[derive(Debug, Clone, Copy)]
struct Step {
    to: Point,
    /// It is a dictionary word, written with more than hiragana.
    word: bool,
}

/// The text lined up with its reading, as far as that goes.
struct Alignment {
    /// The points on some way from the start to `end`, and the steps
    /// leaving each.
    steps: BTreeMap<Point, Vec<Step>>,
    /// Per text position, whether the text can be cut there: it is inside
    /// no word.
    cuttable: Vec<bool>,
    /// How far the lining up got: the whole text and reading, or the last
    /// point reached when the tail does not line up. While a word is still
    /// being typed the model answers ahead of it (まな as 学ぶ), and the
    /// part before that is none the worse for it.
    end: Point,
    /// It got to the end of both.
    whole: bool,
}

impl Alignment {
    /// Line `text` up with `reading`: every text char is a char of the
    /// reading as it is, part of a dictionary word read as the dictionary
    /// reads it, or a kanji read by one of its own readings. `None` when
    /// not even the first char lines up.
    fn new(reading: &[char], text: &[char], lexicon: Lexicon) -> Option<Self> {
        let (n, m) = (text.len(), reading.len());
        let folded: Vec<char> = text.iter().map(|&c| fold(c)).collect();
        let reading: Vec<char> = reading.iter().map(|&c| fold(c)).collect();
        // The dictionary's words starting at each reading position, looked
        // up when the lining up first gets there.
        let mut words_at: Vec<Option<Words>> = vec![None; m];

        // Forward: every point that can be reached, in order. A step only
        // leads to a later point, so each is complete when it is visited.
        let mut steps: BTreeMap<Point, Vec<Step>> = BTreeMap::new();
        steps.insert((0, 0), Vec::new());
        let mut next = Some((0, 0));
        while let Some((a, i)) = next {
            if a < n && i < m {
                let words = words_at[i].get_or_insert_with(|| {
                    let rest: String = reading[i..].iter().collect();
                    (lexicon.words)(&rest)
                        .into_iter()
                        .filter(|(taken, surface)| {
                            *taken > 0 && !surface.is_empty() && !surface.chars().all(is_hiragana)
                        })
                        .map(|(taken, surface)| (taken, surface.chars().map(fold).collect()))
                        .collect()
                });
                let mut found = Vec::new();
                // The reading's own char: kana, a mark, a digit typed as one.
                if folded[a] == reading[i] {
                    found.push(Step {
                        to: (a + 1, i + 1),
                        word: false,
                    });
                }
                // A dictionary word.
                for (taken, surface) in words.iter() {
                    if folded[a..].starts_with(surface) {
                        found.push(Step {
                            to: (a + surface.len(), i + taken),
                            word: true,
                        });
                    }
                }
                // A kanji no word covers, read on its own.
                if is_kanji(text[a]) {
                    for own in (lexicon.readings)(text[a]) {
                        let own: Vec<char> = own.chars().collect();
                        if !own.is_empty() && reading[i..].starts_with(&own) {
                            found.push(Step {
                                to: (a + 1, i + own.len()),
                                word: false,
                            });
                        }
                    }
                }
                for step in &found {
                    steps.entry(step.to).or_default();
                }
                steps.insert((a, i), found);
            }
            next = steps
                .range((Bound::Excluded((a, i)), Bound::Unbounded))
                .next()
                .map(|(&point, _)| point);
        }
        let end = *steps.keys().next_back()?;
        if end.0 == 0 {
            return None;
        }

        // Backward: keep the points that lead to `end`.
        let mut on_way: BTreeSet<Point> = BTreeSet::new();
        for (&point, found) in steps.iter().rev() {
            if point == end || found.iter().any(|step| on_way.contains(&step.to)) {
                on_way.insert(point);
            }
        }
        steps.retain(|point, _| on_way.contains(point));
        for found in steps.values_mut() {
            found.retain(|step| on_way.contains(&step.to));
        }

        // Inside a word the text cannot be cut.
        let mut cuttable = vec![true; n + 1];
        for (&(a, _), found) in &steps {
            for step in found.iter().filter(|step| step.word) {
                cuttable[a + 1..step.to.0].fill(false);
            }
        }
        for a in 1..n {
            if is_run_char(text[a - 1]) && is_run_char(text[a]) {
                cuttable[a] = false;
            }
        }
        Some(Self {
            steps,
            cuttable,
            end,
            whole: end == (n, m),
        })
    }

    /// Whether the steps lead from `from` to `to`.
    fn leads(&self, from: Point, to: Point) -> bool {
        let mut stack = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(point) = stack.pop() {
            if point == to {
                return true;
            }
            if point.0 >= to.0 || point.1 >= to.1 || !seen.insert(point) {
                continue;
            }
            if let Some(found) = self.steps.get(&point) {
                stack.extend(found.iter().map(|step| step.to));
            }
        }
        false
    }

    /// The stretch of the text that reads as `reading[i..j]`, when the
    /// text can be cut at both its ends. Its end has to be behind where
    /// the lining up stopped: at that very place nothing says the word
    /// does not go on (は跡 of は跡地, with あと typed so far).
    fn span(&self, i: usize, j: usize) -> Option<(usize, usize)> {
        let starts = self
            .steps
            .keys()
            .filter(|&&(a, at)| at == i && self.cuttable[a]);
        for &(a, _) in starts {
            let ends = self.steps.keys().filter(|&&(b, at)| {
                at == j && b > a && self.cuttable[b] && (self.whole || b < self.end.0)
            });
            for &(b, _) in ends {
                if self.leads((a, i), (b, j)) {
                    return Some((a, b));
                }
            }
        }
        None
    }
}

/// `text`, the model's conversion of `reading`, with the registered words
/// whose reading takes `min_chars` chars or more put in: each takes the
/// place of the stretch that reads as it, where that cuts no word of the
/// text. The longest registered word at a place goes first, and the
/// leftmost place.
///
/// A reading that is a registered word and nothing more gives that word,
/// whatever the text is: there is nothing to line up.
///
/// One [`Piece::Model`] holding `text` when nothing is put in.
pub(super) fn splice(reading: &str, text: &str, lexicon: Lexicon, min_chars: usize) -> Vec<Piece> {
    let unchanged = || vec![Piece::Model(text.to_string())];
    let r: Vec<char> = reading.chars().collect();
    let t: Vec<char> = text.chars().collect();
    if min_chars == 0 || r.is_empty() || t.is_empty() || r.len().max(t.len()) > MAX_CHARS {
        return unchanged();
    }

    // The registered words starting at each reading position, longest
    // first. Most readings hold none, and then nothing is lined up.
    let registered: Vec<Vec<(usize, String)>> = (0..r.len())
        .map(|i| {
            let rest: String = r[i..].iter().collect();
            let mut hits = (lexicon.registered)(&rest);
            hits.retain(|(taken, word)| *taken >= min_chars && !word.is_empty());
            hits.sort_by_key(|&(taken, _)| std::cmp::Reverse(taken));
            hits
        })
        .collect();
    if registered.iter().all(Vec::is_empty) {
        return unchanged();
    }
    if let Some((_, word)) = registered[0].iter().find(|(taken, _)| *taken == r.len()) {
        return vec![Piece::Word {
            word: word.clone(),
            was: text.to_string(),
        }];
    }
    let Some(alignment) = Alignment::new(&r, &t, lexicon) else {
        return unchanged();
    };

    // Left to right over the reading: `done` is how much of the text is
    // already in `pieces`.
    let mut pieces = Vec::new();
    let (mut done, mut i) = (0, 0);
    while i < r.len() {
        let placed = registered[i].iter().find_map(|(taken, word)| {
            let (a, b) = alignment.span(i, i + taken)?;
            (a >= done).then_some((*taken, a, b, word))
        });
        let Some((taken, a, b, word)) = placed else {
            i += 1;
            continue;
        };
        if a > done {
            pieces.push(Piece::Model(t[done..a].iter().collect()));
        }
        pieces.push(Piece::Word {
            word: word.clone(),
            was: t[a..b].iter().collect(),
        });
        done = b;
        i += taken;
    }
    if pieces.is_empty() {
        return unchanged();
    }
    if done < t.len() {
        pieces.push(Piece::Model(t[done..].iter().collect()));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lookup over `(reading, surface)` pairs.
    fn lookup<'a>(entries: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Vec<(usize, String)> + 'a {
        move |rest: &str| {
            entries
                .iter()
                .filter(|(reading, _)| rest.starts_with(reading))
                .map(|(reading, surface)| (reading.chars().count(), surface.to_string()))
                .collect()
        }
    }

    /// What the tests register.
    const REGISTERED: [(&str, &str); 4] = [
        ("らすと", "Rust"),
        ("はあと", "♥"),
        ("こめ", "※"),
        ("ぜんたいかい", "全体会"),
    ];

    /// `text` with the words of `registered` put in, `words` being the
    /// dictionary, for readings of `min_chars` chars or more.
    fn spliced_with(
        reading: &str,
        text: &str,
        words: &[(&str, &str)],
        registered: &[(&str, &str)],
        min_chars: usize,
    ) -> String {
        let lexicon = Lexicon {
            words: &lookup(words),
            readings: &|c| karukan_engine::single_kanji_readings(c),
            registered: &lookup(registered),
        };
        splice(reading, text, lexicon, min_chars)
            .into_iter()
            .map(|piece| match piece {
                Piece::Model(text) => text,
                Piece::Word { word, .. } => word,
            })
            .collect()
    }

    /// [`spliced_with`] the tests' registered words, three chars or more.
    fn spliced(reading: &str, text: &str, words: &[(&str, &str)]) -> String {
        spliced_with(reading, text, words, &REGISTERED, 3)
    }

    #[test]
    fn a_registered_word_takes_the_place_of_what_reads_as_it() {
        let words = [("きょう", "今日"), ("らすと", "ラスト"), ("まなぶ", "学ぶ")];
        assert_eq!(
            spliced("きょうはらすとをまなぶ", "今日はラストを学ぶ", &words),
            "今日はRustを学ぶ"
        );
        // At the start and at the end of a sentence too.
        let words = [("らすと", "ラスト"), ("つかう", "使う")];
        assert_eq!(
            spliced("らすとをつかう", "ラストを使う", &words),
            "Rustを使う"
        );
        let words = [("らすと", "ラスト")];
        assert_eq!(
            spliced("これがらすと", "これがラスト", &words),
            "これがRust"
        );
    }

    #[test]
    fn a_registered_reading_that_starts_like_a_particle_is_not_told_apart() {
        // は後 reads はあと, and neither は nor 後 is cut: which was meant
        // cannot be told from the text.
        let words = [("しゅくだい", "宿題"), ("あと", "後")];
        assert_eq!(
            spliced("しゅくだいはあとでやる", "宿題は後でやる", &words),
            "宿題♥でやる"
        );
    }

    #[test]
    fn a_reading_that_is_a_registered_word_gives_it_whatever_the_text() {
        // Nothing to line up: no dictionary is needed.
        assert_eq!(spliced("らすと", "ラスト", &[]), "Rust");
        assert_eq!(spliced("らすと", "XYZ", &[]), "Rust");
    }

    #[test]
    fn a_word_of_the_answer_is_not_cut() {
        // らすと would cut イラスト, a dictionary word.
        let words = [("いらすと", "イラスト"), ("かく", "書く")];
        assert_eq!(
            spliced("いらすとをかく", "イラストを書く", &words),
            "イラストを書く"
        );
        // はあと would cut 跡地, though 跡 alone is a word too.
        let words = [("あとち", "跡地"), ("あと", "跡")];
        assert_eq!(
            spliced("ここはあとちだ", "ここは跡地だ", &words),
            "ここは跡地だ"
        );
        // ぜんたいかい would cut 会議.
        let words = [("ぜんたい", "全体"), ("かいぎ", "会議"), ("でる", "出る")];
        assert_eq!(
            spliced("ぜんたいかいぎにでる", "全体会議に出る", &words),
            "全体会議に出る"
        );
        // A word with okurigana is one word: べるの would cut 食べる.
        let words = [("たべる", "食べる"), ("すき", "好き")];
        let registered = [("べるの", "ベルノ")];
        assert_eq!(
            spliced_with("たべるのがすき", "食べるのが好き", &words, &registered, 3),
            "食べるのが好き"
        );
    }

    #[test]
    fn a_run_of_katakana_or_alphanumerics_is_a_word_without_the_dictionary() {
        // No イラスト in the dictionary here: the run holds all the same.
        assert_eq!(
            spliced("いらすとをかく", "イラストを書く", &[("かく", "書く")]),
            "イラストを書く"
        );
        // Nor ラストチャンス: the run goes on past the registered reading.
        assert_eq!(
            spliced("らすとちゃんす", "ラストチャンス", &[]),
            "ラストチャンス"
        );
        let registered = [("めあど", "a@example.com")];
        assert_eq!(
            spliced_with("だめあどばいす", "ダメアドバイス", &[], &registered, 3),
            "ダメアドバイス"
        );
        // At the edges of a run the text is cut.
        let words = [("きょう", "今日"), ("まなぶ", "学ぶ")];
        assert_eq!(
            spliced("きょうはらすとをまなぶ", "今日はラストを学ぶ", &words),
            "今日はRustを学ぶ"
        );
    }

    #[test]
    fn hiragana_is_cut_anywhere_even_where_the_dictionary_has_it_as_a_word() {
        // はは, とも and ありがとう are words in the dictionary; none of
        // them holds the text together.
        let words = [
            ("これ", "これ"),
            ("はは", "はは"),
            ("とも", "とも"),
            ("つける", "付ける"),
        ];
        assert_eq!(
            spliced("これははあともつける", "これははあとも付ける", &words),
            "これは♥も付ける"
        );
        let words = [("ありがとう", "ありがとう")];
        assert_eq!(
            spliced("ありがとうはあと", "ありがとうはあと", &words),
            "ありがとう♥"
        );
        let words = [("あと", "あと"), ("おくる", "送る")];
        assert_eq!(spliced("はあとをおくる", "はあとを送る", &words), "♥を送る");
    }

    #[test]
    fn a_kanji_the_dictionary_lacks_is_read_on_its_own() {
        // No dictionary at all: 高 reads たか by the single-kanji data.
        let registered = [("たかめ", "高目")];
        assert_eq!(
            spliced_with("たかめにうる", "高めにうる", &[], &registered, 3),
            "高目にうる"
        );
    }

    #[test]
    fn several_registered_words_go_in() {
        let words = [("らすと", "ラスト"), ("すき", "好き")];
        assert_eq!(
            spliced("らすとがすきはあと", "ラストが好きはあと", &words),
            "Rustが好き♥"
        );
    }

    #[test]
    fn the_longest_registered_word_at_a_place_goes_first() {
        let words = [("ぜんたい", "全体"), ("かい", "回"), ("はなす", "話す")];
        let registered = [("ぜんたい", "ALL"), ("ぜんたいかい", "全体会")];
        assert_eq!(
            spliced_with(
                "ぜんたいかいではなす",
                "全体回で話す",
                &words,
                &registered,
                3
            ),
            "全体会で話す"
        );
    }

    #[test]
    fn a_reading_shorter_than_the_minimum_is_left() {
        let words = [("こめ", "米"), ("たべる", "食べる")];
        assert_eq!(spliced("こめをたべる", "米を食べる", &words), "米を食べる");
        assert_eq!(spliced("こめ", "米", &words), "米");
        assert_eq!(
            spliced_with("こめをたべる", "米を食べる", &words, &REGISTERED, 2),
            "※を食べる"
        );
        // Zero turns it off altogether.
        assert_eq!(
            spliced_with("らすと", "ラスト", &[], &REGISTERED, 0),
            "ラスト"
        );
    }

    #[test]
    fn a_tail_that_does_not_line_up_leaves_what_is_before_it() {
        // まな so far, and the model already answers 学ぶ.
        let words = [("きょう", "今日"), ("まなぶ", "学ぶ")];
        assert_eq!(
            spliced("きょうはらすとをまな", "今日はラストを学ぶ", &words),
            "今日はRustを学ぶ"
        );
        // But a word that ends where the lining up stops may go on: あと
        // so far, 跡地 in the answer.
        let words = [("あとち", "跡地"), ("あと", "跡")];
        assert_eq!(spliced("ここはあと", "ここは跡地", &words), "ここは跡地");
    }

    #[test]
    fn text_that_does_not_line_up_at_all_is_left() {
        assert_eq!(spliced("らすとでかく", "XYZ", &[]), "XYZ");
        assert_eq!(spliced("", "", &[]), "");
    }

    #[test]
    fn a_registered_word_already_there_replaces_nothing() {
        let words = [("ぜんたいかい", "全体会"), ("はなす", "話す")];
        let lexicon = Lexicon {
            words: &lookup(&words),
            readings: &|c| karukan_engine::single_kanji_readings(c),
            registered: &lookup(&REGISTERED),
        };
        let pieces = splice("ぜんたいかいではなす", "全体会で話す", lexicon, 3);
        assert_eq!(
            pieces,
            vec![
                Piece::Word {
                    word: "全体会".to_string(),
                    was: "全体会".to_string()
                },
                Piece::Model("で話す".to_string()),
            ]
        );
        assert!(!pieces.iter().any(Piece::replaces_other_text));
        // The same word at another width is the same word.
        let registered = [("わいふぁい", "Wi-Fi")];
        let words = [("わいふぁい", "Wi-Fi"), ("つかう", "使う")];
        let lexicon = Lexicon {
            words: &lookup(&words),
            readings: &|c| karukan_engine::single_kanji_readings(c),
            registered: &lookup(&registered),
        };
        let pieces = splice("わいふぁいをつかう", "Wi－Fiを使う", lexicon, 3);
        assert_eq!(
            pieces[0],
            Piece::Word {
                word: "Wi-Fi".to_string(),
                was: "Wi－Fi".to_string()
            }
        );
        assert!(!pieces[0].replaces_other_text());
    }
}
