pub mod rhymes;
pub mod syllables;
pub mod tokenizer;
pub mod wordlist;

use std::collections::HashMap;

use phonetik::Phonetik;

use self::rhymes::{
    RhymeGroup, RhymeScope, RhymeStrength, RhymeSuggestion, detect_rhyme_groups, suggest_rhymes,
};
use self::syllables::{ResolvedWord, resolve_word};
use self::tokenizer::{LineSpan, WordToken, normalize_word, tokenize_document};
use self::wordlist::CommonWordList;

/// Analyzed metadata for a single word occurrence in the document.
#[derive(Debug, Clone)]
pub struct AnalyzedWord {
    pub token: WordToken,
    pub syllables: usize,
    pub estimated: bool,
    pub stress_display: Option<String>,
    pub rhyme_group: Option<usize>,
    pub rhyme_strength: Option<RhymeStrength>,
}

/// Analyzed metadata for a logical line.
#[derive(Debug, Clone)]
pub struct AnalyzedLine {
    pub span: LineSpan,
    pub syllable_total: usize,
}

/// Complete phonetic analysis snapshot of the current document buffer.
#[derive(Debug, Clone, Default)]
pub struct DocumentAnalysis {
    pub lines: Vec<AnalyzedLine>,
    pub words: Vec<AnalyzedWord>,
    pub rhyme_groups: Vec<RhymeGroup>,
    pub total_syllables: usize,
}

impl DocumentAnalysis {
    /// Find the word index containing or immediately touching a given char index.
    pub fn word_at_char(&self, char_idx: usize) -> Option<usize> {
        // Binary search or linear scan; documents are typically hundreds to a few thousand words.
        let pos = self
            .words
            .partition_point(|w| w.token.char_end < char_idx);
        // Prefer strictly inside a word, then touching end of a word.
        for candidate in [pos, pos.saturating_sub(1)] {
            if let Some(w) = self.words.get(candidate)
                && char_idx >= w.token.char_start && char_idx <= w.token.char_end {
                    return Some(candidate);
                }
        }
        None
    }

    /// Find the last word on the nearest non-blank line *before* the line containing `char_idx`.
    pub fn previous_line_end_word(&self, char_idx: usize) -> Option<usize> {
        let current_line = self
            .lines
            .iter()
            .position(|l| char_idx >= l.span.char_start && char_idx <= l.span.char_end)
            .unwrap_or_else(|| self.lines.len().saturating_sub(1));

        for line_i in (0..current_line).rev() {
            let range = &self.lines[line_i].span.word_range;
            if !range.is_empty() {
                return Some(range.end - 1);
            }
        }
        None
    }
}

/// Main offline phonetic & rhyme engine with per-word lookup caching.
pub struct PhoneticEngine {
    inner: Phonetik,
    common_words: CommonWordList,
    word_cache: HashMap<String, ResolvedWord>,
}

impl PhoneticEngine {
    pub fn new() -> Self {
        Self {
            inner: Phonetik::new(),
            common_words: CommonWordList::load(),
            word_cache: HashMap::with_capacity(2048),
        }
    }

    pub fn resolve(&mut self, normalized: &str) -> ResolvedWord {
        if let Some(cached) = self.word_cache.get(normalized) {
            return cached.clone();
        }
        let resolved = resolve_word(&self.inner, normalized);
        self.word_cache.insert(normalized.to_string(), resolved.clone());
        resolved
    }

    pub fn analyze_document(
        &mut self,
        text: &str,
        scope: RhymeScope,
        include_slant: bool,
    ) -> DocumentAnalysis {
        let doc = tokenize_document(text);
        let mut resolved_words = Vec::with_capacity(doc.words.len());
        for tok in &doc.words {
            resolved_words.push(self.resolve(&tok.normalized));
        }

        let (rhyme_groups, assignments) =
            detect_rhyme_groups(&doc.words, &resolved_words, scope, include_slant);

        let mut analyzed_words = Vec::with_capacity(doc.words.len());
        for ((tok, res), assign) in doc
            .words
            .into_iter()
            .zip(resolved_words)
            .zip(assignments)
        {
            let (rhyme_group, rhyme_strength) = match assign {
                Some((g, s)) => (Some(g), Some(s)),
                None => (None, None),
            };
            analyzed_words.push(AnalyzedWord {
                token: tok,
                syllables: res.syllables,
                estimated: res.estimated,
                stress_display: res.stress_display,
                rhyme_group,
                rhyme_strength,
            });
        }

        let mut total_syllables = 0usize;
        let analyzed_lines: Vec<AnalyzedLine> = doc
            .lines
            .into_iter()
            .map(|span| {
                let line_total: usize = analyzed_words[span.word_range.clone()]
                    .iter()
                    .map(|w| w.syllables)
                    .sum();
                total_syllables += line_total;
                AnalyzedLine {
                    span,
                    syllable_total: line_total,
                }
            })
            .collect();

        DocumentAnalysis {
            lines: analyzed_lines,
            words: analyzed_words,
            rhyme_groups,
            total_syllables,
        }
    }

    pub fn suggest_rhymes_for_word(
        &mut self,
        word: &str,
        include_slant: bool,
        limit: usize,
    ) -> (ResolvedWord, Vec<RhymeSuggestion>) {
        let norm = normalize_word(word);
        let resolved = self.resolve(&norm);
        let suggestions = suggest_rhymes(
            &self.inner,
            &self.common_words,
            resolved.phonemes.as_deref(),
            &resolved.lookup_key,
            &norm,
            include_slant,
            limit,
        );
        (resolved, suggestions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_human_plan_example_poem() {
        let mut engine = PhoneticEngine::new();
        let poem = "\
Blood dripping on my face
I got one man down
Now slipping on my pace
I see the light inbound";

        let analysis = engine.analyze_document(poem, RhymeScope::Stanza, true);

        // Verify exact line syllable totals:
        // "Blood(1) dripping(2) on(1) my(1) face(1)" = 6
        // "I(1) got(1) one(1) man(1) down(1)" = 5
        // "Now(1) slipping(2) on(1) my(1) pace(1)" = 6
        // "I(1) see(1) the(1) light(1) inbound(2)" = 6
        assert_eq!(analysis.lines.len(), 4);
        assert_eq!(analysis.lines[0].syllable_total, 6);
        assert_eq!(analysis.lines[1].syllable_total, 5);
        assert_eq!(analysis.lines[2].syllable_total, 6);
        assert_eq!(analysis.lines[3].syllable_total, 6);

        let group_of = |w: &str| {
            analysis
                .words
                .iter()
                .find(|aw| aw.token.normalized == w)
                .expect("word exists")
                .rhyme_group
        };
        let strength_of = |w: &str| {
            analysis
                .words
                .iter()
                .find(|aw| aw.token.normalized == w)
                .expect("word exists")
                .rhyme_strength
        };

        // dripping <-> slipping (internal perfect rhyme!)
        assert!(group_of("dripping").is_some());
        assert_eq!(group_of("dripping"), group_of("slipping"));
        assert_eq!(strength_of("dripping"), Some(RhymeStrength::Perfect));

        // face <-> pace (end perfect rhyme!)
        assert!(group_of("face").is_some());
        assert_eq!(group_of("face"), group_of("pace"));
        assert_eq!(strength_of("face"), Some(RhymeStrength::Perfect));

        // down <-> inbound (end slant/near rhyme!)
        assert!(group_of("down").is_some());
        assert_eq!(group_of("down"), group_of("inbound"));
        assert_eq!(strength_of("down"), Some(RhymeStrength::Slant));

        // Three distinct rhyme groups, and stop/repeated words ("on", "my", "i") are NOT highlighted
        assert_ne!(group_of("dripping"), group_of("face"));
        assert_ne!(group_of("face"), group_of("down"));
        assert_eq!(group_of("on"), None);
        assert_eq!(group_of("my"), None);
        assert_eq!(group_of("i"), None);
    }

    #[test]
    fn stanza_scope_isolates_separate_stanzas() {
        let mut engine = PhoneticEngine::new();
        let text = "Bright light\n\nDark night";

        let stanza = engine.analyze_document(text, RhymeScope::Stanza, true);
        let doc = engine.analyze_document(text, RhymeScope::Document, true);

        assert!(stanza.rhyme_groups.is_empty());
        assert_eq!(doc.rhyme_groups.len(), 1);
    }

    #[test]
    fn suggests_rhymes_for_down_best_to_worst() {
        let mut engine = PhoneticEngine::new();
        let (info, suggestions) = engine.suggest_rhymes_for_word("down", true, 30);
        assert_eq!(info.syllables, 1);
        assert!(!suggestions.is_empty());
        assert_eq!(suggestions[0].strength, RhymeStrength::Perfect);
        assert!(
            suggestions
                .iter()
                .any(|s| matches!(s.word.as_str(), "crown" | "town" | "brown" | "drown"))
        );
    }

    #[test]
    fn handles_oov_and_colloquial_words() {
        let mut engine = PhoneticEngine::new();
        assert_eq!(engine.resolve("drippin'").syllables, 2);
        assert_eq!(engine.resolve("mid-air").syllables, 2);
        assert!(engine.resolve("zlorpification").syllables >= 4);
    }

    #[test]
    fn ignores_bracketed_section_tags_and_inline_notes() {
        let mut engine = PhoneticEngine::new();
        let lyrics = "\
[Verse 1]
Bright light [whisper]
[Chorus]
Dark night";

        let analysis = engine.analyze_document(lyrics, RhymeScope::Stanza, true);

        // `[Verse 1]` and `[Chorus]` produce 0 syllables and act as blank stanza dividers.
        assert_eq!(analysis.lines[0].syllable_total, 0);
        assert!(analysis.lines[0].span.is_blank);
        assert_eq!(analysis.lines[1].syllable_total, 2); // Bright(1) light(1), ignoring [whisper]
        assert_eq!(analysis.lines[2].syllable_total, 0);
        assert!(analysis.lines[2].span.is_blank);
        assert_eq!(analysis.lines[3].syllable_total, 2); // Dark(1) night(1)

        // Ensure no bracketed words were tokenized.
        let words: Vec<&str> = analysis
            .words
            .iter()
            .map(|w| w.token.normalized.as_str())
            .collect();
        assert_eq!(words, vec!["bright", "light", "dark", "night"]);

        // `[Chorus]` separates Verse 1 and Chorus into distinct stanzas in Stanza scope.
        assert!(analysis.rhyme_groups.is_empty());

        // In Document scope, light & night still rhyme cleanly.
        let doc_analysis = engine.analyze_document(lyrics, RhymeScope::Document, true);
        assert_eq!(doc_analysis.rhyme_groups.len(), 1);
    }

    #[test]
    fn been_rhymes_filter_out_obscure_nonsense_and_rank_real_words() {
        let mut engine = PhoneticEngine::new();
        let (_, suggestions) = engine.suggest_rhymes_for_word("been", true, 50);

        let top_20: Vec<&str> = suggestions.iter().take(20).map(|s| s.word.as_str()).collect();

        // Real common rhymes appear near the top!
        assert!(top_20.contains(&"win"));
        assert!(top_20.contains(&"skin"));
        assert!(top_20.contains(&"begin"));
        assert!(top_20.contains(&"within"));
        assert!(top_20.contains(&"spin"));
        assert!(top_20.contains(&"thin"));

        // Obscure CMUdict surname junk & bogus near rhymes are completely gone!
        let all_words: Vec<&str> = suggestions.iter().map(|s| s.word.as_str()).collect();
        for junk in [
            "bihn", "binn", "gyn", "hinn", "kihn", "kinn", "lwin", "mihn", "pinn", "rhin",
            "rihn", "sinn", "quinn", "lynn", "finn", "abridge",
        ] {
            assert!(!all_words.contains(&junk), "unexpected junk rhyme: {junk}");
        }
    }
}
