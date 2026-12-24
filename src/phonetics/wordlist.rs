use std::collections::{HashMap, HashSet};
use std::io::Read;

use flate2::read::GzDecoder;

const COMMON_WORDS_GZ: &[u8] = include_bytes!("../../assets/en_common_words.txt.gz");
const EXPANDED_WORDS_GZ: &[u8] = include_bytes!("../../assets/en_expanded_words.txt.gz");

/// Standard English contractions (excluded from Scrabble `enable1`) + lyrical colloquialisms.
const LYRICAL_EXTRAS: &[&str] = &[
    "don't",
    "can't",
    "won't",
    "didn't",
    "doesn't",
    "isn't",
    "aren't",
    "wasn't",
    "weren't",
    "haven't",
    "hasn't",
    "hadn't",
    "couldn't",
    "wouldn't",
    "shouldn't",
    "mustn't",
    "needn't",
    "i'm",
    "you're",
    "we're",
    "they're",
    "he's",
    "she's",
    "it's",
    "that's",
    "what's",
    "there's",
    "here's",
    "who's",
    "let's",
    "i've",
    "you've",
    "we've",
    "they've",
    "i'll",
    "you'll",
    "he'll",
    "she'll",
    "we'll",
    "they'll",
    "i'd",
    "you'd",
    "he'd",
    "she'd",
    "we'd",
    "they'd",
    "ain't",
    "gonna",
    "wanna",
    "gotta",
    "kinda",
    "sorta",
    "outta",
    "tryna",
    "y'all",
    "nothin'",
    "somethin'",
    "everythin'",
    "feelin'",
    "livin'",
    "runnin'",
    "fallin'",
    "burnin'",
    "drippin'",
    "slippin'",
    "dreamin'",
    "chillin'",
    "grindin'",
    "shinin'",
    "cryin'",
    "flyin'",
    "tryin'",
    "dyin'",
];

/// Frequency-ranked table of ~22.8K common English words (derived from wordfreq small-en ∩ enable1),
/// with optional lazy loading of the ~150K additional verified `enable1` literary dictionary.
/// Lower rank = more common in natural English (`0` = "the").
pub struct CommonWordList {
    ranks: HashMap<String, u32>,
    ordered_common: Vec<String>,
    expanded: Option<HashSet<String>>,
}

impl CommonWordList {
    pub fn load() -> Self {
        let mut decoder = GzDecoder::new(COMMON_WORDS_GZ);
        let mut text = String::with_capacity(240_000);
        let _ = decoder.read_to_string(&mut text);

        let mut ranks = HashMap::with_capacity(25_000);
        let mut ordered_common = Vec::with_capacity(24_000);
        for line in text.lines() {
            let word = line.trim();
            if !word.is_empty() {
                let rank = ordered_common.len() as u32;
                ranks.insert(word.to_string(), rank);
                ordered_common.push(word.to_string());
            }
        }
        // Include lyrical contractions right after common vocabulary.
        for &extra in LYRICAL_EXTRAS {
            if !ranks.contains_key(extra) {
                let rank = ordered_common.len() as u32;
                ranks.insert(extra.to_string(), rank);
                ordered_common.push(extra.to_string());
            }
        }
        Self {
            ranks,
            ordered_common,
            expanded: None,
        }
    }

    /// Lazily unpack the ~150K expanded verified English dictionary when Expanded mode is selected.
    pub fn ensure_expanded_loaded(&mut self) {
        if self.expanded.is_some() {
            return;
        }
        let mut decoder = GzDecoder::new(EXPANDED_WORDS_GZ);
        let mut text = String::with_capacity(1_500_000);
        let _ = decoder.read_to_string(&mut text);

        let mut set = HashSet::with_capacity(155_000);
        for line in text.lines() {
            let word = line.trim();
            if !word.is_empty() {
                set.insert(word.to_string());
            }
        }
        self.expanded = Some(set);
    }

    /// Return the frequency rank (`0` = most frequent) if `word` is in the common English list.
    pub fn rank(&self, word: &str) -> Option<u32> {
        self.ranks.get(word).copied()
    }

    /// Return rank in common list, or a lower-priority rank (`100_000`) if `expanded_vocab` is
    /// enabled and `word` is in the verified ~173K English dictionary.
    pub fn rank_with_mode(&self, word: &str, expanded_vocab: bool) -> Option<u32> {
        if let Some(r) = self.ranks.get(word) {
            return Some(*r);
        }
        if expanded_vocab
            && self
                .expanded
                .as_ref()
                .is_some_and(|set| set.contains(word))
        {
            return Some(100_000);
        }
        None
    }

    /// Top `n` most frequent common English words (used for fast offline mosaic phrase indexing).
    pub fn top_common_words(&self, n: usize) -> &[String] {
        let len = n.min(self.ordered_common.len());
        &self.ordered_common[..len]
    }
}
