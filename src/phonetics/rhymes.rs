use std::collections::{HashMap, HashSet};

use phonetik::Phonetik;

use super::syllables::ResolvedWord;
use super::tokenizer::WordToken;
use super::wordlist::CommonWordList;

/// Scope over which automatic rhyme groups are matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RhymeScope {
    Stanza,
    Document,
    Off,
}

impl RhymeScope {
    pub fn cycle(self) -> Self {
        match self {
            Self::Stanza => Self::Document,
            Self::Document => Self::Off,
            Self::Off => Self::Stanza,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stanza => "Stanza",
            Self::Document => "Doc",
            Self::Off => "Off",
        }
    }
}

/// Visual/phonetic tightness of a word's match to its rhyme group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RhymeStrength {
    Perfect,
    Slant,
}

/// A detected rhyme family across lines.
#[derive(Debug, Clone)]
pub struct RhymeGroup {
    pub color_index: usize,
    pub word_indices: Vec<usize>,
}

/// A ranked rhyme suggestion returned for the suggestion popup.
#[derive(Debug, Clone)]
pub struct RhymeSuggestion {
    pub word: String,
    pub syllables: usize,
    pub strength: RhymeStrength,
    pub kind_label: &'static str,
}

/// Extracted ARPAbet rhyme tail (from a stressed vowel to the end of the word).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RhymeTail {
    /// Stressed vowel without stress digit, e.g. `"AW"`, `"EY"`, `"IH"`.
    vowel: String,
    /// Trailing phonemes after the stressed vowel (stress digits stripped).
    rest: Vec<String>,
    /// Immediate coda consonants after the vowel (before any following unstressed vowel).
    coda: Vec<String>,
    /// True if there are additional unstressed syllables after this vowel (e.g. `dripping`).
    is_feminine: bool,
}

impl RhymeTail {
    fn key(&self) -> String {
        let mut s = self.vowel.clone();
        for p in &self.rest {
            s.push('_');
            s.push_str(p);
        }
        s
    }
}

/// Phonetic features extracted for a single word.
#[derive(Debug, Clone)]
struct PhoneticSignature {
    /// Tail from the last primary-stressed (`1`) vowel (standard perfect rhyme).
    primary: Option<RhymeTail>,
    /// Tail from the last stressed (`1` or `2`) vowel (catches compound words like `inbound` -> `AW N D`).
    final_stressed: Option<RhymeTail>,
}

fn is_vowel_phoneme(p: &str) -> bool {
    p.as_bytes()
        .last()
        .is_some_and(|b| matches!(b, b'0' | b'1' | b'2'))
}

fn vowel_stress(p: &str) -> Option<u8> {
    match p.as_bytes().last() {
        Some(b'0') => Some(0),
        Some(b'1') => Some(1),
        Some(b'2') => Some(2),
        _ => None,
    }
}

fn strip_stress(p: &str) -> String {
    if is_vowel_phoneme(p) {
        p[..p.len() - 1].to_string()
    } else {
        p.to_string()
    }
}

fn extract_tail_from(phonemes: &[String], vowel_idx: usize) -> RhymeTail {
    let vowel = strip_stress(&phonemes[vowel_idx]);
    let rest: Vec<String> = phonemes[vowel_idx + 1..]
        .iter()
        .map(|p| strip_stress(p))
        .collect();
    let mut coda = Vec::new();
    let mut is_feminine = false;
    for p in &phonemes[vowel_idx + 1..] {
        if is_vowel_phoneme(p) {
            is_feminine = true;
            break;
        }
        coda.push(p.clone());
    }
    RhymeTail {
        vowel,
        rest,
        coda,
        is_feminine,
    }
}

fn extract_signature(phonemes: &[String]) -> PhoneticSignature {
    let last_primary = phonemes.iter().rposition(|p| vowel_stress(p) == Some(1));
    let last_stressed = phonemes
        .iter()
        .rposition(|p| matches!(vowel_stress(p), Some(1 | 2)));
    let last_vowel = phonemes.iter().rposition(|p| is_vowel_phoneme(p));

    let primary_idx = last_primary.or(last_stressed).or(last_vowel);
    let final_idx = last_stressed.or(last_primary).or(last_vowel);

    PhoneticSignature {
        primary: primary_idx.map(|idx| extract_tail_from(phonemes, idx)),
        final_stressed: final_idx.map(|idx| extract_tail_from(phonemes, idx)),
    }
}

/// High-frequency unstressed function words ignored for *internal* automatic rhyme highlighting
/// so common phrases ("on my ... / on my ...") don't clutter real rhymes.
fn is_internal_stop_word(word: &str) -> bool {
    matches!(
        word,
        "a" | "an"
            | "the"
            | "of"
            | "in"
            | "on"
            | "to"
            | "at"
            | "by"
            | "for"
            | "and"
            | "or"
            | "but"
            | "is"
            | "am"
            | "are"
            | "was"
            | "were"
            | "it"
            | "its"
            | "my"
            | "your"
            | "our"
            | "his"
            | "her"
            | "their"
            | "this"
            | "that"
            | "with"
            | "from"
            | "as"
            | "i"
            | "if"
            | "than"
            | "into"
            | "onto"
    )
}

fn eligible_for_auto_rhyme(token: &WordToken) -> bool {
    if token.normalized.len() < 2 {
        return false;
    }
    if !token.is_line_end && is_internal_stop_word(&token.normalized) {
        return false;
    }
    true
}

/// Check if two words form a perfect rhyme (including compound secondary-stress perfect rhymes).
fn is_perfect_rhyme(a: &PhoneticSignature, b: &PhoneticSignature) -> bool {
    if let (Some(ta), Some(tb)) = (&a.primary, &b.primary)
        && ta.vowel == tb.vowel && ta.rest == tb.rest {
            return true;
        }
    // Compound match: e.g. "down" (`AW N`) and "downtown" (`AW2 N`).
    if let (Some(ta), Some(tb)) = (&a.final_stressed, &b.final_stressed)
        && ta.vowel == tb.vowel && ta.rest == tb.rest {
            return true;
        }
    false
}

/// Compute Levenshtein edit distance between two small phoneme slices.
fn slice_edit_distance(a: &[String], b: &[String]) -> usize {
    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate().take(m + 1) {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(n + 1) {
        *cell = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    dp[m][n]
}

fn consonant_class(p: &str) -> u8 {
    match p {
        "M" | "N" | "NG" => 1,                      // nasals
        "P" | "B" | "T" | "D" | "K" | "G" => 2,     // stops
        "F" | "V" | "TH" | "DH" | "S" | "Z" | "SH" | "ZH" => 3, // fricatives
        "CH" | "JH" => 4,                           // affricates
        "L" | "R" => 5,                             // liquids
        "W" | "Y" | "HH" => 6,                      // glides
        _ => 0,
    }
}

/// Determine whether two words form a strong slant / near rhyme suitable for automatic
/// highlighting (e.g. `down` `[AW N]` <-> `inbound` `[AW N D]`, `time` <-> `mine`, `night` <-> `nice`).
fn is_strong_slant_rhyme(a: &PhoneticSignature, b: &PhoneticSignature) -> bool {
    let pairs = [
        (&a.primary, &b.primary),
        (&a.final_stressed, &b.final_stressed),
        (&a.primary, &b.final_stressed),
        (&a.final_stressed, &b.primary),
    ];

    for (ta, tb) in pairs {
        let (Some(ta), Some(tb)) = (ta, tb) else {
            continue;
        };
        if ta.vowel != tb.vowel {
            continue;
        }
        // Only match masculine tails with masculine tails, or feminine tails whose trailing
        // syllables are close.
        if ta.is_feminine != tb.is_feminine {
            continue;
        }
        if ta.is_feminine {
            // Feminine slant rhyme: total trailing phonemes differ by at most 1.
            if slice_edit_distance(&ta.rest, &tb.rest) <= 1 && !ta.rest.is_empty() {
                return true;
            }
            continue;
        }

        // Both masculine with identical stressed vowel:
        // Require non-empty codas with edit distance == 1 AND either:
        // - They share at least one coda consonant (e.g. ["N"] vs ["N", "D"] -> down/inbound!), OR
        // - Same-length single coda consonant in the same phonetic family (e.g. M/N -> time/mine, T/D, S/Z, P/B).
        if ta.coda.is_empty() || tb.coda.is_empty() {
            continue;
        }
        let dist = slice_edit_distance(&ta.coda, &tb.coda);
        if dist == 1 {
            let shares_consonant = ta.coda.iter().any(|c| tb.coda.contains(c));
            let same_single_class = ta.coda.len() == 1
                && tb.coda.len() == 1
                && consonant_class(&ta.coda[0]) == consonant_class(&tb.coda[0])
                && consonant_class(&ta.coda[0]) != 0;
            if shares_consonant || same_single_class {
                return true;
            }
        }
    }

    false
}

/// Detect cross-line internal and end-rhyme groups across the document.
///
/// Returns `(groups, per_word_assignment)` where each word assignment is
/// `Option<(group_id, RhymeStrength)>`.
pub fn detect_rhyme_groups(
    words: &[WordToken],
    resolved: &[ResolvedWord],
    scope: RhymeScope,
    include_slant: bool,
) -> (Vec<RhymeGroup>, Vec<Option<(usize, RhymeStrength)>>) {
    let mut assignments: Vec<Option<(usize, RhymeStrength)>> = vec![None; words.len()];
    if scope == RhymeScope::Off || words.is_empty() {
        return (Vec::new(), assignments);
    }

    // Extract phonetic signatures for eligible words.
    let sigs: Vec<Option<PhoneticSignature>> = words
        .iter()
        .enumerate()
        .map(|(i, tok)| {
            if !eligible_for_auto_rhyme(tok) {
                return None;
            }
            resolved[i].phonemes.as_deref().map(extract_signature)
        })
        .collect();

    // Partition word indices by scope bucket (stanza_idx or single bucket 0).
    let mut buckets: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut bucket_map: HashMap<usize, usize> = HashMap::new();
    for (idx, tok) in words.iter().enumerate() {
        if sigs[idx].is_none() {
            continue;
        }
        let key = match scope {
            RhymeScope::Stanza => tok.stanza_idx,
            RhymeScope::Document => 0,
            RhymeScope::Off => unreachable!(),
        };
        let pos = *bucket_map.entry(key).or_insert_with(|| {
            let p = buckets.len();
            buckets.push((key, Vec::new()));
            p
        });
        buckets[pos].1.push(idx);
    }

    let mut groups: Vec<RhymeGroup> = Vec::new();

    for (_, bucket_words) in buckets {
        // Phase 1: Group exact perfect rhymes by primary/final-stressed tail key.
        let mut perfect_clusters: Vec<Vec<(usize, RhymeStrength)>> = Vec::new();
        let mut assigned_in_bucket: HashSet<usize> = HashSet::new();

        // Group first by primary tail key.
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        let mut key_order: Vec<String> = Vec::new();
        for &widx in &bucket_words {
            if let Some(sig) = &sigs[widx]
                && let Some(tail) = &sig.final_stressed {
                    let key = tail.key();
                    if !by_key.contains_key(&key) {
                        key_order.push(key.clone());
                    }
                    by_key.entry(key).or_default().push(widx);
                }
        }

        for key in key_order {
            let indices = &by_key[&key];
            if has_cross_line_distinct_words(indices, words) {
                let mut cluster = Vec::with_capacity(indices.len());
                for &widx in indices {
                    assigned_in_bucket.insert(widx);
                    cluster.push((widx, RhymeStrength::Perfect));
                }
                perfect_clusters.push(cluster);
            }
        }

        // Also check perfect matches where primary != final_stressed across remaining words.
        for i in 0..bucket_words.len() {
            let wi = bucket_words[i];
            if assigned_in_bucket.contains(&wi) {
                continue;
            }
            let Some(sig_i) = &sigs[wi] else { continue };
            let mut matched = vec![wi];
            for &wj in &bucket_words[i + 1..] {
                if assigned_in_bucket.contains(&wj) {
                    continue;
                }
                let Some(sig_j) = &sigs[wj] else { continue };
                if is_perfect_rhyme(sig_i, sig_j) {
                    matched.push(wj);
                }
            }
            if has_cross_line_distinct_words(&matched, words) {
                for &w in &matched {
                    assigned_in_bucket.insert(w);
                }
                perfect_clusters.push(
                    matched
                        .into_iter()
                        .map(|w| (w, RhymeStrength::Perfect))
                        .collect(),
                );
            }
        }

        // Phase 2: Strong slant / near rhymes.
        if include_slant {
            // 2a: Attach unassigned words to an existing perfect cluster if they strongly slant-rhyme
            // with that cluster's canonical seed word.
            for &widx in &bucket_words {
                if assigned_in_bucket.contains(&widx) {
                    continue;
                }
                let Some(sig_w) = &sigs[widx] else { continue };
                for cluster in &mut perfect_clusters {
                    let seed = cluster[0].0;
                    if let Some(sig_seed) = &sigs[seed]
                        && words[widx].normalized != words[seed].normalized
                            && is_strong_slant_rhyme(sig_seed, sig_w)
                        {
                            assigned_in_bucket.insert(widx);
                            cluster.push((widx, RhymeStrength::Slant));
                            break;
                        }
                }
            }

            // 2b: Pair remaining unassigned words into slant clusters (e.g. `down` / `inbound`).
            for i in 0..bucket_words.len() {
                let wi = bucket_words[i];
                if assigned_in_bucket.contains(&wi) {
                    continue;
                }
                let Some(sig_i) = &sigs[wi] else { continue };
                let mut matched = vec![wi];
                for &wj in &bucket_words[i + 1..] {
                    if assigned_in_bucket.contains(&wj) {
                        continue;
                    }
                    let Some(sig_j) = &sigs[wj] else { continue };
                    // Same normalized word as seed can join if another distinct word also joins.
                    if words[wi].normalized == words[wj].normalized
                        || is_strong_slant_rhyme(sig_i, sig_j)
                    {
                        matched.push(wj);
                    }
                }
                if has_cross_line_distinct_words(&matched, words) {
                    for &w in &matched {
                        assigned_in_bucket.insert(w);
                    }
                    perfect_clusters.push(
                        matched
                            .into_iter()
                            .map(|w| (w, RhymeStrength::Slant))
                            .collect(),
                    );
                }
            }
        }

        // Sort clusters by earliest word appearance in document for deterministic color assignment.
        for cluster in &mut perfect_clusters {
            cluster.sort_by_key(|(idx, _)| *idx);
        }
        perfect_clusters.sort_by_key(|c| c[0].0);

        for cluster in perfect_clusters {
            let group_id = groups.len();
            let mut word_indices = Vec::with_capacity(cluster.len());
            for (widx, strength) in cluster {
                assignments[widx] = Some((group_id, strength));
                word_indices.push(widx);
            }
            groups.push(RhymeGroup {
                color_index: group_id,
                word_indices,
            });
        }
    }

    (groups, assignments)
}

fn has_cross_line_distinct_words(indices: &[usize], words: &[WordToken]) -> bool {
    if indices.len() < 2 {
        return false;
    }
    let first_line = words[indices[0]].line_idx;
    let first_word = &words[indices[0]].normalized;
    let multi_line = indices.iter().any(|&i| words[i].line_idx != first_line);
    let distinct_words = indices
        .iter()
        .any(|&i| &words[i].normalized != first_word);
    multi_line && distinct_words
}

/// Produce ranked rhyme suggestions (best -> worst) for a target word.
///
/// Uses [`CommonWordList`] (frequency-ranked real English words) to filter out obscure
/// CMUdict surnames, acronyms, and nonsense entries while sorting natural English words
/// first. Also applies strict phonetic filtering to near rhymes so unrelated consonant
/// swaps (e.g. `been` -> `abridge`) are excluded.
pub fn suggest_rhymes(
    engine: &Phonetik,
    common_words: &CommonWordList,
    target_phonemes: Option<&[String]>,
    lookup_key: &str,
    original_normalized: &str,
    include_slant: bool,
    limit: usize,
) -> Vec<RhymeSuggestion> {
    let mut results: Vec<RhymeSuggestion> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(original_normalized.to_string());
    seen.insert(lookup_key.to_string());

    let target_sig = target_phonemes.map(extract_signature);

    let is_clean_spelling = |lower: &str| -> bool {
        lower.len() >= 2
            && lower
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '\'' || c == '-')
            && lower
                .chars()
                .any(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'))
    };

    // Collect, filter against the real-English frequency list, and sort by frequency rank ascending.
    let rank_candidates = |raw: Vec<phonetik::RhymeMatch>,
                           max_rank: u32,
                           require_strong_near: bool,
                           allow_rare_fallback: bool,
                           max_out: usize,
                           seen: &mut HashSet<String>|
     -> Vec<(String, usize)> {
        let mut common: Vec<(String, usize, u32)> = Vec::new();
        let mut fallback: Vec<(String, usize)> = Vec::new();

        for m in raw {
            let lower = m.word.to_ascii_lowercase();
            if seen.contains(&lower) || !is_clean_spelling(&lower) {
                continue;
            }
            if require_strong_near
                && let Some(tsig) = &target_sig
            {
                let csig = extract_signature(&m.phonemes);
                if !is_strong_slant_rhyme(tsig, &csig) {
                    continue;
                }
            }

            if let Some(rank) = common_words.rank(&lower) {
                if rank <= max_rank {
                    common.push((lower, m.syllables.max(1), rank));
                }
            } else if allow_rare_fallback && !require_strong_near && lower.len() >= 4 {
                fallback.push((lower, m.syllables.max(1)));
            }
        }

        // Most natural/common English words first (lowest frequency rank).
        common.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.1.cmp(&b.1)).then_with(|| a.0.cmp(&b.0)));

        let mut picked = Vec::new();
        for (word, syl, _) in common {
            if picked.len() >= max_out {
                break;
            }
            if seen.insert(word.clone()) {
                picked.push((word, syl));
            }
        }

        // Only if a rare target word has fewer than 5 common perfect rhymes, pad with a few clean
        // longer dictionary entries so the user still gets suggestions.
        if allow_rare_fallback && picked.len() < 5 && !fallback.is_empty() {
            fallback.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            for (word, syl) in fallback {
                if picked.len() >= 5 || picked.len() >= max_out {
                    break;
                }
                if seen.insert(word.clone()) {
                    picked.push((word, syl));
                }
            }
        }

        picked
    };

    // 1. Perfect rhymes first — ranked by real English frequency!
    let perfect_cap = if include_slant {
        (limit * 2 / 3).max(40)
    } else {
        limit
    };
    let perfect_raw = engine.perfect_rhymes(lookup_key);
    for (word, syllables) in rank_candidates(perfect_raw, u32::MAX, false, true, perfect_cap, &mut seen) {
        results.push(RhymeSuggestion {
            word,
            syllables,
            strength: RhymeStrength::Perfect,
            kind_label: "perfect",
        });
    }

    if include_slant && results.len() < limit {
        // 2. Near rhymes (same stressed vowel + phonetically close coda, verified by `is_strong_slant_rhyme`).
        let near_budget = (limit - results.len()).min(36);
        let near_raw = engine.near_rhymes(lookup_key, 400);
        for (word, syllables) in
            rank_candidates(near_raw, 20_000, true, false, near_budget, &mut seen)
        {
            results.push(RhymeSuggestion {
                word,
                syllables,
                strength: RhymeStrength::Slant,
                kind_label: "near",
            });
        }

        // 3. High-frequency slant rhymes (same coda consonants, e.g. `been` -> `seen`, `clean`, `mean`, `green`).
        if results.len() < limit {
            let slant_budget = (limit - results.len()).min(24);
            let slant_raw = engine.slant_rhymes(lookup_key, 300);
            for (word, syllables) in
                rank_candidates(slant_raw, 10_000, false, false, slant_budget, &mut seen)
            {
                results.push(RhymeSuggestion {
                    word,
                    syllables,
                    strength: RhymeStrength::Slant,
                    kind_label: "slant",
                });
            }
        }
    }

    results.truncate(limit);
    results
}
