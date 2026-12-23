use std::collections::HashMap;
use std::io::Read;

use flate2::read::GzDecoder;

const COMMON_WORDS_GZ: &[u8] = include_bytes!("../../assets/en_common_words.txt.gz");

/// Frequency-ranked table of ~28K common English words (derived from wordfreq small-en, CC-BY-SA 4.0).
/// Lower rank = more common in natural English (`0` = "the").
pub struct CommonWordList {
    ranks: HashMap<String, u32>,
}

impl CommonWordList {
    pub fn load() -> Self {
        let mut decoder = GzDecoder::new(COMMON_WORDS_GZ);
        let mut text = String::with_capacity(260_000);
        let _ = decoder.read_to_string(&mut text);

        let mut ranks = HashMap::with_capacity(30_000);
        for (idx, line) in text.lines().enumerate() {
            let word = line.trim();
            if !word.is_empty() {
                ranks.insert(word.to_string(), idx as u32);
            }
        }
        Self { ranks }
    }

    /// Return the frequency rank (`0` = most frequent) if `word` is a recognized common English word.
    pub fn rank(&self, word: &str) -> Option<u32> {
        self.ranks.get(word).copied()
    }
}
