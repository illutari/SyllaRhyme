pub mod overrides;
pub mod phrases;
pub mod rhymes;
pub mod syllables;
pub mod tokenizer;
pub mod wordlist;

use std::collections::HashMap;

use phonetik::Phonetik;

use crate::config::RhymeProfile;

use self::overrides::{CustomRhymeKind, RhymeOverrides};
use self::phrases::{
    MosaicIndex, RhymePhraseSpan, detect_phrase_and_mosaic_rhymes, suggest_phrase_rhymes,
};
use self::rhymes::{
    FeminineVocabEntry, RhymeGroup, RhymeScope, RhymeStrength, RhymeSuggestion,
    build_feminine_vocab, classify_active_rhyme_pair, detect_rhyme_groups,
    estimate_custom_rhyme_kind, raw_final_tail_key, suggest_rhymes,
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
    pub phrase_spans: Vec<RhymePhraseSpan>,
    pub total_syllables: usize,
}

impl DocumentAnalysis {
    /// Count the exact number of rhymes underlined by the active engine profile:
    /// each continuous phrase span counts as 1 rhyme underline, plus each standalone
    /// underlined word not already covered by a phrase span.
    pub fn underlined_rhyme_count(&self) -> usize {
        let mut covered = vec![false; self.words.len()];
        for span in &self.phrase_spans {
            for widx in span.first_word_idx..=span.last_word_idx {
                if widx < covered.len() {
                    covered[widx] = true;
                }
            }
        }
        let standalone = self
            .words
            .iter()
            .enumerate()
            .filter(|(idx, w)| !covered[*idx] && w.rhyme_group.is_some())
            .count();
        self.phrase_spans.len() + standalone
    }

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
    tail_bridges: Option<HashMap<String, String>>,
    feminine_vocab: Option<Vec<FeminineVocabEntry>>,
    mosaic_index: Option<MosaicIndex>,
    word_cache: HashMap<String, ResolvedWord>,
}

impl PhoneticEngine {
    pub fn new() -> Self {
        Self {
            inner: Phonetik::new(),
            common_words: CommonWordList::load(),
            tail_bridges: None,
            feminine_vocab: None,
            mosaic_index: None,
            word_cache: HashMap::with_capacity(2048),
        }
    }

    /// Lazily build a `tail_key -> canonical_bridge_word` table from common English words
    /// (preferring 1-syllable primary-stressed words that `phonetik` indexes richly) so compound
    /// `0`-stressed finals (`rewind` -> `AY N D` -> `"find"`) and pre-liquid schwa pairs
    /// (`cruel` `UW AH L` <-> `tool` `UW L`) always return full rhyme lists.
    fn ensure_tail_bridges(&mut self) {
        if self.tail_bridges.is_some() {
            return;
        }
        let mut map: HashMap<String, String> = HashMap::with_capacity(4096);
        for word in self.common_words.top_common_words(16_000) {
            if word.len() < 2 || word.contains('\'') || word.contains('-') {
                continue;
            }
            let Some(info) = self.inner.lookup(word) else {
                continue;
            };
            // Prefer words where `phonetik` itself actually has a rhyme group (primary stress on final tail).
            let Some(key) = raw_final_tail_key(&info.phonemes) else {
                continue;
            };
            if map.contains_key(&key) {
                continue;
            }
            if !self.inner.perfect_rhymes(word).is_empty() {
                map.insert(key, word.clone());
            }
        }
        self.tail_bridges = Some(map);
    }

    fn ensure_feminine_vocab(&mut self) {
        if self.feminine_vocab.is_none() {
            self.feminine_vocab = Some(build_feminine_vocab(&self.inner, &self.common_words));
        }
    }

    fn ensure_mosaic_index(&mut self) {
        if self.mosaic_index.is_none() {
            self.mosaic_index = Some(MosaicIndex::build(&self.inner, &self.common_words));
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

    #[allow(clippy::too_many_arguments)]
    pub fn analyze_document(
        &mut self,
        text: &str,
        overrides: &RhymeOverrides,
        scope: RhymeScope,
        include_slant: bool,
        allow_same_word: bool,
        profile: RhymeProfile,
    ) -> DocumentAnalysis {
        let doc = tokenize_document(text);
        let mut resolved_words = Vec::with_capacity(doc.words.len());
        for tok in &doc.words {
            resolved_words.push(self.resolve(&tok.normalized));
        }

        let (mut rhyme_groups, mut assignments) = detect_rhyme_groups(
            &self.inner,
            &doc.words,
            &resolved_words,
            overrides,
            scope,
            include_slant,
            allow_same_word,
        );

        let phrase_spans = if profile.uses_phrases() {
            detect_phrase_and_mosaic_rhymes(
                &doc.lines,
                &doc.words,
                &resolved_words,
                overrides,
                scope,
                allow_same_word,
                &mut rhyme_groups,
                &mut assignments,
            )
        } else {
            Vec::new()
        };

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
            phrase_spans,
            total_syllables,
        }
    }

    pub fn classify_rhyme_pair(
        &mut self,
        word_a: &str,
        word_b: &str,
        overrides: &RhymeOverrides,
        include_slant: bool,
    ) -> Option<RhymeStrength> {
        let norm_a = normalize_word(word_a);
        let norm_b = normalize_word(word_b);
        let res_a = self.resolve(&norm_a);
        let res_b = self.resolve(&norm_b);
        classify_active_rhyme_pair(
            &self.inner,
            &norm_a,
            &res_a,
            &norm_b,
            &res_b,
            overrides,
            include_slant,
        )
    }

    pub fn estimate_rhyme_kind(&mut self, word_a: &str, word_b: &str) -> CustomRhymeKind {
        let norm_a = normalize_word(word_a);
        let norm_b = normalize_word(word_b);
        let res_a = self.resolve(&norm_a);
        let res_b = self.resolve(&norm_b);
        estimate_custom_rhyme_kind(&self.inner, &res_a, &res_b)
    }

    pub fn suggest_rhymes_for_word(
        &mut self,
        word: &str,
        overrides: &RhymeOverrides,
        include_slant: bool,
        expanded_dictionary: bool,
        limit: usize,
    ) -> (ResolvedWord, Vec<RhymeSuggestion>) {
        if expanded_dictionary {
            self.common_words.ensure_expanded_loaded();
        }
        self.ensure_tail_bridges();
        self.ensure_feminine_vocab();
        let norm = normalize_word(word);
        let resolved = self.resolve(&norm);
        let tail_bridges = self.tail_bridges.as_ref().unwrap();
        let feminine_vocab = self.feminine_vocab.as_deref().unwrap();
        let suggestions = suggest_rhymes(
            &self.inner,
            &self.common_words,
            tail_bridges,
            feminine_vocab,
            overrides,
            resolved.phonemes.as_deref(),
            &resolved.lookup_key,
            &norm,
            include_slant,
            expanded_dictionary,
            limit,
        );
        (resolved, suggestions)
    }

    pub fn suggest_rhymes_for_phrase(
        &mut self,
        phrase: &str,
        overrides: &RhymeOverrides,
        include_slant: bool,
        expanded_dictionary: bool,
        limit: usize,
    ) -> (usize, Vec<RhymeSuggestion>) {
        if expanded_dictionary {
            self.common_words.ensure_expanded_loaded();
        }
        self.ensure_tail_bridges();
        self.ensure_feminine_vocab();
        self.ensure_mosaic_index();
        let tail_bridges = self.tail_bridges.as_ref().unwrap();
        let feminine_vocab = self.feminine_vocab.as_deref().unwrap();
        let mosaic_index = self.mosaic_index.as_ref().unwrap();
        suggest_phrase_rhymes(
            &self.inner,
            &self.common_words,
            tail_bridges,
            feminine_vocab,
            mosaic_index,
            overrides,
            phrase,
            include_slant,
            expanded_dictionary,
            limit,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_human_plan_example_poem() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let poem = "\
Blood dripping on my face
I got one man down
Now slipping on my pace
I see the light inbound";

        let analysis = engine.analyze_document(
            poem,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );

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
        let overrides = RhymeOverrides::default();
        let text = "Bright light\n\nDark night";

        let stanza = engine.analyze_document(
            text,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        let doc = engine.analyze_document(
            text,
            &overrides,
            RhymeScope::Document,
            true,
            false,
            RhymeProfile::ClassicWord,
        );

        // Bright/light share a stanza (line 1 internal rhyme); Dark/night do not rhyme with each other,
        // and light/night do NOT merge across stanzas in Stanza scope.
        let light_stanza = stanza
            .words
            .iter()
            .find(|w| w.token.normalized == "light")
            .unwrap()
            .rhyme_group;
        let night_stanza = stanza
            .words
            .iter()
            .find(|w| w.token.normalized == "night")
            .unwrap()
            .rhyme_group;
        assert!(light_stanza.is_some());
        assert_eq!(night_stanza, None);

        // In Document scope, bright, light, and night all share the same rhyme group!
        let light_doc = doc
            .words
            .iter()
            .find(|w| w.token.normalized == "light")
            .unwrap()
            .rhyme_group;
        let night_doc = doc
            .words
            .iter()
            .find(|w| w.token.normalized == "night")
            .unwrap()
            .rhyme_group;
        assert!(light_doc.is_some());
        assert_eq!(light_doc, night_doc);
    }

    #[test]
    fn suggests_rhymes_for_down_best_to_worst() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let (info, suggestions) =
            engine.suggest_rhymes_for_word("down", &overrides, true, false, 30);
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
        let overrides = RhymeOverrides::default();
        let lyrics = "\
[Verse 1]
Soft light [whisper]
[Chorus]
Dark night";

        let analysis = engine.analyze_document(
            lyrics,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );

        // `[Verse 1]` and `[Chorus]` produce 0 syllables and act as blank stanza dividers.
        assert_eq!(analysis.lines[0].syllable_total, 0);
        assert!(analysis.lines[0].span.is_blank);
        assert_eq!(analysis.lines[1].syllable_total, 2); // Soft(1) light(1), ignoring [whisper]
        assert_eq!(analysis.lines[2].syllable_total, 0);
        assert!(analysis.lines[2].span.is_blank);
        assert_eq!(analysis.lines[3].syllable_total, 2); // Dark(1) night(1)

        // Ensure no bracketed words were tokenized.
        let words: Vec<&str> = analysis
            .words
            .iter()
            .map(|w| w.token.normalized.as_str())
            .collect();
        assert_eq!(words, vec!["soft", "light", "dark", "night"]);

        // `[Chorus]` separates Verse 1 and Chorus into distinct stanzas in Stanza scope.
        assert!(analysis.rhyme_groups.is_empty());

        // In Document scope, light & night still rhyme cleanly.
        let doc_analysis = engine.analyze_document(
            lyrics,
            &overrides,
            RhymeScope::Document,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        assert_eq!(doc_analysis.rhyme_groups.len(), 1);
    }

    #[test]
    fn been_rhymes_filter_out_obscure_nonsense_and_rank_real_words() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let (_, suggestions) =
            engine.suggest_rhymes_for_word("been", &overrides, true, false, 50);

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

    #[test]
    fn line_slant_rhymes_exclude_distant_vowels_like_japan() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let (_, suggestions) =
            engine.suggest_rhymes_for_word("line", &overrides, true, false, 80);

        let words: Vec<&str> = suggestions.iter().map(|s| s.word.as_str()).collect();
        assert!(!words.contains(&"japan"), "japan should not slant-rhyme with line");
        assert!(!words.contains(&"one"), "one should not slant-rhyme with line");
        assert!(words.contains(&"mine"));
        assert!(words.contains(&"shine"));
        assert!(words.contains(&"crime"));
    }

    #[test]
    fn user_overrides_boost_demote_and_remove_rhymes() {
        let mut engine = PhoneticEngine::new();
        let mut overrides = RhymeOverrides::default();

        // Promote a near rhyme ("crime") to the very top of "line" rhymes, and remove "fine".
        overrides.adjust_rank("line", "crime", 2);
        overrides.block_for_target("line", "fine");

        let (_, suggestions) =
            engine.suggest_rhymes_for_word("line", &overrides, true, false, 50);
        assert_eq!(suggestions[0].word, "crime");
        assert_eq!(suggestions[0].user_boost, 2);
        assert!(!suggestions.iter().any(|s| s.word == "fine"));

        // Blocking "fine" for "line" does NOT block "fine" for "mine".
        let (_, mine_sugs) =
            engine.suggest_rhymes_for_word("mine", &overrides, true, false, 50);
        assert!(mine_sugs.iter().any(|s| s.word == "fine"));

        // Global block removes a word from every target.
        overrides.block_globally("fine");
        let (_, mine_after) =
            engine.suggest_rhymes_for_word("mine", &overrides, true, false, 50);
        assert!(!mine_after.iter().any(|s| s.word == "fine"));
    }

    #[test]
    fn every_suggested_rhyme_registers_as_rhyming_when_inserted() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        for target in ["face", "down", "been", "line", "dripping"] {
            let (_, suggestions) = engine.suggest_rhymes_for_word(
                target,
                &overrides,
                true,
                false,
                40,
            );
            assert!(!suggestions.is_empty());
            for sug in &suggestions {
                let text = format!("Start {target}\nNext {}", sug.word);
                let analysis = engine.analyze_document(
                    &text,
                    &overrides,
                    RhymeScope::Stanza,
                    true,
                    false,
                    RhymeProfile::ClassicWord,
                );
                let g_target = analysis
                    .words
                    .iter()
                    .find(|w| w.token.normalized == target)
                    .and_then(|w| w.rhyme_group);
                let g_sug = analysis
                    .words
                    .iter()
                    .find(|w| w.token.normalized == sug.word)
                    .and_then(|w| w.rhyme_group);
                assert!(
                    g_target.is_some() && g_target == g_sug,
                    "suggested rhyme '{}' ({}) for '{}' did not highlight as rhyming in document!",
                    sug.word,
                    sug.kind_label,
                    target
                );
            }
        }
    }

    #[test]
    fn custom_add_and_remove_rhyme_pairs_classify_and_highlight() {
        let mut engine = PhoneticEngine::new();
        let mut overrides = RhymeOverrides::default();

        // "light" (AY T) and "life" (AY F) share stressed vowel -> auto-classified as Near.
        assert_eq!(
            engine.classify_rhyme_pair("light", "life", &overrides, true),
            None
        );
        let kind = engine.estimate_rhyme_kind("light", "life");
        assert_eq!(kind, CustomRhymeKind::Near);

        // Adding the pair makes them register in pair check, document highlight, and popup suggestions!
        overrides.add_custom_rhyme("light", "life", kind);
        assert_eq!(
            engine.classify_rhyme_pair("light", "life", &overrides, true),
            Some(RhymeStrength::Slant)
        );
        let doc = engine.analyze_document(
            "Hold the light\nKeep your life",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        let g_light = doc
            .words
            .iter()
            .find(|w| w.token.normalized == "light")
            .unwrap()
            .rhyme_group;
        let g_life = doc
            .words
            .iter()
            .find(|w| w.token.normalized == "life")
            .unwrap()
            .rhyme_group;
        assert!(g_light.is_some() && g_light == g_life);

        let (_, sugs) =
            engine.suggest_rhymes_for_word("light", &overrides, true, false, 40);
        assert!(sugs.iter().any(|s| s.word == "life" && s.kind_label == "near"));

        // Removing the pair immediately stops highlighting and excludes it from suggestions.
        overrides.remove_rhyme_pair("light", "life");
        assert_eq!(
            engine.classify_rhyme_pair("light", "life", &overrides, true),
            None
        );
        let doc_after = engine.analyze_document(
            "Hold the light\nKeep your life",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        assert!(doc_after.rhyme_groups.is_empty());

        // Distant pair -> Slant; exact phonetic rhyme -> Perfect.
        assert_eq!(
            engine.estimate_rhyme_kind("face", "cloud"),
            CustomRhymeKind::Slant
        );
        assert_eq!(
            engine.estimate_rhyme_kind("face", "pace"),
            CustomRhymeKind::Perfect
        );
    }

    #[test]
    fn same_word_toggle_controls_editor_highlighting_while_suggestions_stay_distinct() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let text = "Never let you down\nWon't let you down";

        // When toggled ON, repeated words highlight together.
        let on = engine.analyze_document(
            text,
            &overrides,
            RhymeScope::Stanza,
            true,
            true,
            RhymeProfile::ClassicWord,
        );
        let downs_on: Vec<Option<usize>> = on
            .words
            .iter()
            .filter(|w| w.token.normalized == "down")
            .map(|w| w.rhyme_group)
            .collect();
        assert_eq!(downs_on.len(), 2);
        assert!(downs_on[0].is_some() && downs_on[0] == downs_on[1]);

        // When toggled OFF, repeated identical words alone do NOT highlight.
        let off = engine.analyze_document(
            text,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        assert!(off.rhyme_groups.is_empty());

        let (_, sugs) = engine.suggest_rhymes_for_word(
            "down",
            &overrides,
            true,
            false,
            40,
        );
        assert!(!sugs.iter().any(|s| s.word == "down"));
    }

    #[test]
    fn unstressed_endings_never_falsely_match_stressed_pronouns_and_feminine_flaps_merge() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        // Synthetic test (no copyrighted text): stressed "me"/"he" must NOT match unstressed "-y" words.
        let no_false = engine.analyze_document(
            "Carry the mercy\nHe feels heavy\nShow me gravity",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        let g_he = no_false
            .words
            .iter()
            .find(|w| w.token.normalized == "he")
            .unwrap()
            .rhyme_group;
        let g_heavy = no_false
            .words
            .iter()
            .find(|w| w.token.normalized == "heavy")
            .unwrap()
            .rhyme_group;
        assert_eq!(g_he, None);
        assert_ne!(g_he, g_heavy.or(Some(999)));

        // Feminine flap/assonance family (T/D/V medial consonant with shared EH-IY vowel chain) merges cleanly.
        let fem = engine.analyze_document(
            "Steady and ready\nPetty and heavy",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        let group_of = |word: &str| {
            fem.words
                .iter()
                .find(|w| w.token.normalized == word)
                .unwrap()
                .rhyme_group
        };
        assert!(group_of("steady").is_some());
        assert_eq!(group_of("steady"), group_of("ready"));
        assert_eq!(group_of("steady"), group_of("petty"));
        assert_eq!(group_of("steady"), group_of("heavy"));
    }

    #[test]
    fn detects_multi_word_phrases_and_mosaic_rhymes() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();
        let poem = "\
Blood dripping on my face
I got one man down
Now slipping on my pace
I see the light inbound";

        let analysis = engine.analyze_document(
            poem,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        // Should link "dripping on my face" and "slipping on my pace" as continuous phrase spans!
        assert!(analysis.phrase_spans.len() >= 2);
        let span0 = &analysis.phrase_spans[0];
        let span1 = &analysis.phrase_spans[1];
        assert_eq!(span0.group_id, span1.group_id);
        assert_eq!(analysis.words[span0.first_word_idx].token.normalized, "dripping");
        assert_eq!(analysis.words[span0.last_word_idx].token.normalized, "face");
        assert_eq!(analysis.words[span1.first_word_idx].token.normalized, "slipping");
        assert_eq!(analysis.words[span1.last_word_idx].token.normalized, "pace");

        // Mosaic: "got one" <-> "shotgun"
        let mosaic_text = "I got one\nWith a shotgun";
        let m_analysis = engine.analyze_document(
            mosaic_text,
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        let g_got = m_analysis
            .words
            .iter()
            .find(|w| w.token.normalized == "got")
            .unwrap()
            .rhyme_group;
        let g_shotgun = m_analysis
            .words
            .iter()
            .find(|w| w.token.normalized == "shotgun")
            .unwrap()
            .rhyme_group;
        assert!(g_got.is_some() && g_got == g_shotgun);

        // Verify underlined_rhyme_count reflects active profile (Classic words vs Phrase spans + standalone words).
        let classic_count = engine
            .analyze_document(
                poem,
                &overrides,
                RhymeScope::Stanza,
                true,
                false,
                RhymeProfile::ClassicWord,
            )
            .underlined_rhyme_count();
        assert_eq!(classic_count, 6); // dripping, face, down, slipping, pace, inbound
        assert_eq!(analysis.underlined_rhyme_count(), 4); // 2 phrase spans + down + inbound
        let off_count = engine
            .analyze_document(
                poem,
                &overrides,
                RhymeScope::Off,
                true,
                false,
                RhymeProfile::PhraseMosaic,
            )
            .underlined_rhyme_count();
        assert_eq!(off_count, 0);
    }

    #[test]
    fn suggests_mosaic_and_phrase_rhymes_for_selected_phrase() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        let (syls, sugs) = engine.suggest_rhymes_for_phrase(
            "got one",
            &overrides,
            true,
            false,
            40,
        );
        assert_eq!(syls, 2);
        assert!(sugs.iter().any(|s| s.word == "shotgun" && s.kind_label == "mosaic"));
        assert!(sugs.iter().any(|s| s.kind_label == "phrase"));
    }

    #[test]
    fn refined_phonetic_rules_and_repeated_refrain_phrases() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        // 1. Prefix-stem OOV resolution: reload / retold rhyme cleanly.
        let pref = engine.analyze_document(
            "Time to reload\nStories retold",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        let g_reload = pref.words.iter().find(|w| w.token.normalized == "reload").unwrap().rhyme_group;
        let g_retold = pref.words.iter().find(|w| w.token.normalized == "retold").unwrap().rhyme_group;
        assert!(g_reload.is_some() && g_reload == g_retold);

        // 2. Same-vowel near rhyme (`sick`/`twenty-six`) takes priority over loose consonance (`makes`/`twenty-six`).
        let near_prio = engine.analyze_document(
            "That makes me sick\nAt twenty-six",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::PhraseMosaic,
        );
        let g_sick = near_prio.words.iter().find(|w| w.token.normalized == "sick").unwrap().rhyme_group;
        let g_26 = near_prio.words.iter().find(|w| w.token.normalized == "twenty-six").unwrap().rhyme_group;
        assert!(g_sick.is_some() && g_sick == g_26);

        // 3. Reduced-schwa CMUdict variants never falsely pair `sun` with `been`.
        let no_schwa = engine.analyze_document(
            "Bright sun\nWhere I've been",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        assert!(no_schwa.rhyme_groups.is_empty());

        // 4. Contraction refrain phrases (`She's got` / `She's got`) highlight when Same-Word is ON.
        let refrain = engine.analyze_document(
            "She's got fire\nShe's got style",
            &overrides,
            RhymeScope::Stanza,
            true,
            true,
            RhymeProfile::PhraseMosaic,
        );
        assert!(refrain.phrase_spans.len() >= 2);
        assert_eq!(refrain.words[refrain.phrase_spans[0].first_word_idx].token.normalized, "she's");
        assert_eq!(refrain.words[refrain.phrase_spans[0].last_word_idx].token.normalized, "got");

        // 5. American English r-colored feminine match (`worry` / `bury`) & line-end `-IY0` (`secretly` / `me`).
        let fem = engine.analyze_document(
            "No need to worry\nSecrets we bury",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        let g_worry = fem.words.iter().find(|w| w.token.normalized == "worry").unwrap().rhyme_group;
        let g_bury = fem.words.iter().find(|w| w.token.normalized == "bury").unwrap().rhyme_group;
        assert!(g_worry.is_some() && g_worry == g_bury);

        let end_iy = engine.analyze_document(
            "Stand by me\nMove secretly",
            &overrides,
            RhymeScope::Stanza,
            true,
            false,
            RhymeProfile::ClassicWord,
        );
        let g_me = end_iy.words.iter().find(|w| w.token.normalized == "me").unwrap().rhyme_group;
        let g_sec = end_iy.words.iter().find(|w| w.token.normalized == "secretly").unwrap().rhyme_group;
        assert!(g_me.is_some() && g_me == g_sec);

        // 6. Post-vocalic R coloring: `got`/`heart` should NOT slant-rhyme, while `spark`/`heart` DOES.
        assert_eq!(
            engine.classify_rhyme_pair("got", "heart", &overrides, true),
            None
        );
        assert_eq!(
            engine.classify_rhyme_pair("spark", "heart", &overrides, true),
            Some(RhymeStrength::Slant)
        );
    }

    #[test]
    fn phrase_absorption_merges_remaining_end_rhyme_partners_instead_of_orphaning() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        // Synthetic test: repeated phrase "around you" absorbs `you`, which rhymes with `blue`!
        let text = "Spinning around you\nWalking around you in blue";
        let analysis = engine.analyze_document(
            text,
            &overrides,
            RhymeScope::Stanza,
            true,
            true,
            RhymeProfile::PhraseMosaic,
        );
        let g_around = analysis
            .words
            .iter()
            .find(|w| w.token.normalized == "around")
            .unwrap()
            .rhyme_group;
        let g_you = analysis
            .words
            .iter()
            .find(|w| w.token.normalized == "you")
            .unwrap()
            .rhyme_group;
        let g_blue = analysis
            .words
            .iter()
            .find(|w| w.token.normalized == "blue")
            .unwrap()
            .rhyme_group;
        assert!(g_around.is_some());
        assert_eq!(g_around, g_you);
        assert_eq!(g_you, g_blue);
    }

    #[test]
    fn cruel_tool_and_rewind_match_and_suggest_richly() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        // 1. Pre-liquid schwa equivalence: cruel (UW AH L) <-> tool (UW L), trial <-> mile, royal <-> oil.
        assert_eq!(
            engine.classify_rhyme_pair("cruel", "tool", &overrides, true),
            Some(RhymeStrength::Perfect)
        );
        assert_eq!(
            engine.classify_rhyme_pair("trial", "mile", &overrides, true),
            Some(RhymeStrength::Perfect)
        );
        assert_eq!(
            engine.classify_rhyme_pair("royal", "oil", &overrides, true),
            Some(RhymeStrength::Perfect)
        );

        let (_, cruel_sugs) = engine.suggest_rhymes_for_word(
            "cruel",
            &overrides,
            true,
            false,
            30,
        );
        assert!(cruel_sugs.iter().any(|s| s.word == "tool" && s.kind_label == "perfect"));
        assert!(cruel_sugs.iter().any(|s| s.word == "cool" && s.kind_label == "perfect"));
        assert!(cruel_sugs.iter().any(|s| s.word == "jewel" && s.kind_label == "perfect"));

        let (_, tool_sugs) = engine.suggest_rhymes_for_word(
            "tool",
            &overrides,
            true,
            false,
            30,
        );
        assert!(tool_sugs.iter().any(|s| s.word == "cruel" && s.kind_label == "perfect"));

        // 2. Full-vowel compound final (`rewind` = R IY1 W AY0 N D): matches find/mind/blind and suggests richly!
        assert_eq!(
            engine.classify_rhyme_pair("rewind", "find", &overrides, true),
            Some(RhymeStrength::Perfect)
        );
        assert_eq!(
            engine.classify_rhyme_pair("rewind", "mind", &overrides, true),
            Some(RhymeStrength::Perfect)
        );

        let (_, rewind_sugs) = engine.suggest_rhymes_for_word(
            "rewind",
            &overrides,
            true,
            false,
            30,
        );
        assert!(rewind_sugs.iter().any(|s| s.word == "find" && s.kind_label == "perfect"));
        assert!(rewind_sugs.iter().any(|s| s.word == "mind" && s.kind_label == "perfect"));
        assert!(rewind_sugs.iter().any(|s| s.word == "blind" && s.kind_label == "perfect"));
        assert!(rewind_sugs.iter().any(|s| s.word == "behind" && s.kind_label == "perfect"));
    }

    #[test]
    fn feminine_and_polysyllabic_words_suggest_rich_rhymes_that_highlight_in_editor() {
        let mut engine = PhoneticEngine::new();
        let overrides = RhymeOverrides::default();

        // mixing: perfects (fixing) + strong near rhymes (missing, kicking, wishing, slipping...)
        let (_, mixing) = engine.suggest_rhymes_for_word("mixing", &overrides, true, false, 30);
        let m_words: Vec<&str> = mixing.iter().map(|s| s.word.as_str()).collect();
        assert!(m_words.contains(&"fixing"));
        assert!(m_words.contains(&"missing"));
        assert!(m_words.contains(&"kicking"));
        assert!(m_words.len() >= 15);

        // doesn't: dozen/cousin + near/slant (wasn't, isn't, sudden, pleasant...)
        let (_, doesnt) = engine.suggest_rhymes_for_word("doesn't", &overrides, true, false, 30);
        let d_words: Vec<&str> = doesnt.iter().map(|s| s.word.as_str()).collect();
        assert!(d_words.contains(&"cousin"));
        assert!(d_words.contains(&"dozen"));
        assert!(d_words.contains(&"wasn't") || d_words.contains(&"pleasant"));
        assert!(d_words.len() >= 10);

        // visually: literally/typically/physically + usually/casually/eventually...
        let (_, visually) = engine.suggest_rhymes_for_word("visually", &overrides, true, false, 60);
        let v_words: Vec<&str> = visually.iter().map(|s| s.word.as_str()).collect();
        assert!(v_words.contains(&"literally"));
        assert!(v_words.contains(&"typically"));
        assert!(v_words.contains(&"usually"));
        assert!(v_words.contains(&"physically"));
        assert!(v_words.len() >= 25);

        // musical: beautiful/cubicle/usual + physical/whimsical/magical/critical...
        let (_, musical) = engine.suggest_rhymes_for_word("musical", &overrides, true, false, 60);
        let mu_words: Vec<&str> = musical.iter().map(|s| s.word.as_str()).collect();
        assert!(mu_words.contains(&"beautiful"));
        assert!(mu_words.contains(&"cubicle"));
        assert!(mu_words.contains(&"physical"));
        assert!(mu_words.contains(&"whimsical"));
        assert!(mu_words.len() >= 25);

        // Verify suggested rhymes actually register as rhyming in document analysis too!
        for (target, sugs) in [
            ("mixing", &mixing),
            ("doesn't", &doesnt),
            ("visually", &visually),
            ("musical", &musical),
        ] {
            for sug in sugs.iter().take(12) {
                let text = format!("Line {target}\nNext {}", sug.word);
                let analysis = engine.analyze_document(
                    &text,
                    &overrides,
                    RhymeScope::Stanza,
                    true,
                    false,
                    RhymeProfile::ClassicWord,
                );
                let g_t = analysis
                    .words
                    .iter()
                    .find(|w| w.token.normalized == target)
                    .and_then(|w| w.rhyme_group);
                let g_s = analysis
                    .words
                    .iter()
                    .find(|w| w.token.normalized == sug.word)
                    .and_then(|w| w.rhyme_group);
                assert!(
                    g_t.is_some() && g_t == g_s,
                    "suggested '{}' ({}) for '{}' did not highlight in editor",
                    sug.word,
                    sug.kind_label,
                    target
                );
            }
        }
    }
}
