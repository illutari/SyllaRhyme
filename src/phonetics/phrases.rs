use std::collections::{HashMap, HashSet};

use phonetik::Phonetik;

use super::overrides::RhymeOverrides;
use super::rhymes::{
    FeminineVocabEntry, RhymeGroup, RhymeScope, RhymeStrength, RhymeSuggestion,
    consonant_class_pub, is_stop_word_pub, is_vowel_phoneme_pub, is_weak_phrase_prefix_pub,
    slice_edit_distance_pub, strip_stress_pub, suggest_rhymes,
};
use super::syllables::{ResolvedWord, resolve_word};
use super::tokenizer::{LineSpan, WordToken, tokenize_document};
use super::wordlist::CommonWordList;

/// A contiguous multi-word span on a single line that participates in a phrase/mosaic rhyme.
#[derive(Debug, Clone)]
pub struct RhymePhraseSpan {
    pub group_id: usize,
    pub color_index: usize,
    pub first_word_idx: usize,
    /// Inclusive index of the final word in the phrase (`last_word_idx > first_word_idx`).
    pub last_word_idx: usize,
    pub strength: RhymeStrength,
}

/// Compact vowel+coda representation of one syllable for mosaic/phrase matching.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SyllablePhonetics {
    pub vowel: String,
    pub coda: Vec<String>,
}

struct MosaicEntry {
    word: String,
    syllables: usize,
    last_coda: Vec<String>,
    freq_rank: u32,
}

/// Lazily built phonetic index of multi-syllable common English words for fast mosaic suggestions.
pub struct MosaicIndex {
    /// Keyed by `(second_to_last_vowel, last_vowel)`.
    by_last_two_vowels: HashMap<(String, String), Vec<MosaicEntry>>,
}

impl MosaicIndex {
    pub fn build(engine: &Phonetik, common_words: &CommonWordList) -> Self {
        let mut by_last_two_vowels: HashMap<(String, String), Vec<MosaicEntry>> =
            HashMap::with_capacity(2048);

        // Index the top ~14,000 common English words (takes ~25ms once, lazy).
        for (rank, word) in common_words.top_common_words(14_000).iter().enumerate() {
            if word.len() < 4 || word.contains('\'') || word.contains('-') {
                continue;
            }
            let Some(info) = engine.lookup(word) else {
                continue;
            };
            if info.syllable_count < 2 {
                continue;
            }
            let syls = extract_syllables(&info.phonemes);
            if syls.len() < 2 {
                continue;
            }
            let prev = &syls[syls.len() - 2];
            let last = &syls[syls.len() - 1];
            by_last_two_vowels
                .entry((prev.vowel.clone(), last.vowel.clone()))
                .or_default()
                .push(MosaicEntry {
                    word: word.clone(),
                    syllables: info.syllable_count,
                    last_coda: last.coda.clone(),
                    freq_rank: rank as u32,
                });
        }

        Self { by_last_two_vowels }
    }

    /// Find single multi-syllable words whose last 2 syllables match `(prev_vowel, last_vowel, last_coda)`.
    pub fn find_mosaic_words(
        &self,
        prev_vowel: &str,
        last_vowel: &str,
        last_coda: &[String],
        include_slant: bool,
        max_results: usize,
    ) -> Vec<(String, usize, RhymeStrength, &'static str, u32)> {
        let Some(candidates) =
            self.by_last_two_vowels
                .get(&(prev_vowel.to_string(), last_vowel.to_string()))
        else {
            return Vec::new();
        };

        let mut exact = Vec::new();
        let mut near = Vec::new();

        for entry in candidates {
            if entry.last_coda == last_coda {
                exact.push((
                    entry.word.clone(),
                    entry.syllables,
                    RhymeStrength::Perfect,
                    "mosaic",
                    entry.freq_rank,
                ));
            } else if include_slant && codas_near_match(&entry.last_coda, last_coda) {
                near.push((
                    entry.word.clone(),
                    entry.syllables,
                    RhymeStrength::Slant,
                    "mosaic",
                    entry.freq_rank,
                ));
            }
        }

        exact.extend(near);
        exact.truncate(max_results);
        exact
    }
}

/// Extract per-syllable `(vowel, coda)` units from an ARPAbet phoneme sequence.
pub fn extract_syllables(phonemes: &[String]) -> Vec<SyllablePhonetics> {
    let vowel_positions: Vec<usize> = phonemes
        .iter()
        .enumerate()
        .filter(|(_, p)| is_vowel_phoneme_pub(p))
        .map(|(i, _)| i)
        .collect();

    let mut out = Vec::with_capacity(vowel_positions.len());
    for (idx, &vpos) in vowel_positions.iter().enumerate() {
        let next_vpos = vowel_positions.get(idx + 1).copied().unwrap_or(phonemes.len());
        let vowel = strip_stress_pub(&phonemes[vpos]);
        // For the final syllable take all remaining consonants as coda; for non-final syllables,
        // take the first consonant after the vowel if there are 2+ consonants between vowels.
        let between = &phonemes[vpos + 1..next_vpos];
        let coda = if idx + 1 == vowel_positions.len() {
            between.to_vec()
        } else if between.len() >= 2 {
            vec![between[0].clone()]
        } else {
            Vec::new()
        };
        out.push(SyllablePhonetics { vowel, coda });
    }
    out
}

fn codas_near_match(a: &[String], b: &[String]) -> bool {
    if a == b {
        return true;
    }
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let dist = slice_edit_distance_pub(a, b);
    if dist != 1 {
        return false;
    }
    let shares = a.iter().any(|c| b.contains(c));
    let same_class = a.len() == 1
        && b.len() == 1
        && consonant_class_pub(&a[0]) == consonant_class_pub(&b[0])
        && consonant_class_pub(&a[0]) != 0;
    shares || same_class
}

fn word_vowels(resolved: &ResolvedWord) -> Vec<String> {
    let Some(phonemes) = &resolved.phonemes else {
        return Vec::new();
    };
    phonemes
        .iter()
        .filter(|p| is_vowel_phoneme_pub(p))
        .map(|p| strip_stress_pub(p))
        .collect()
}

fn words_match_in_phrase_prefix(
    wa: &WordToken,
    ra: &ResolvedWord,
    wb: &WordToken,
    rb: &ResolvedWord,
    word_groups: &[Option<(usize, RhymeStrength)>],
) -> bool {
    if wa.normalized == wb.normalized {
        return true;
    }
    // Never match two *different* unstressed function/stop words (prevents bogus phrases
    // like "a ghost / the most", "are fine / the line", "to play / should pay").
    if is_stop_word_pub(&wa.normalized) || is_stop_word_pub(&wb.normalized) {
        return false;
    }
    if let (Some((ga, _)), Some((gb, _))) = (word_groups[wa.index], word_groups[wb.index])
        && ga == gb
    {
        return true;
    }
    let va = word_vowels(ra);
    let vb = word_vowels(rb);
    if va.is_empty() || va.len() != vb.len() {
        return false;
    }
    // Same syllable count and exact vowel cadence across all syllables of the content word.
    va == vb
}

/// Trim strictly weak leading scaffolding words (`a`, `the`, `is`, `of`, `to`, etc.) from
/// 2-word spans so we don't highlight `"is racing"` / `"a ghost"` / `"of light"` as phrases,
/// while preserving real clause/refrain phrases like `"She's got"`, `"Don't know"`, `"I'm still"`,
/// `"dripping on my face"`, and `"with your life"`.
fn trim_weak_phrase_start(first_w: usize, last_w: usize, words: &[WordToken]) -> Option<usize> {
    let mut start = first_w;
    while start < last_w {
        let span_len = last_w - start + 1;
        if !is_weak_phrase_prefix_pub(&words[start].normalized) {
            break;
        }
        if span_len >= 3 {
            break;
        }
        start += 1;
    }
    if start < last_w {
        Some(start)
    } else {
        None
    }
}

/// Detect multi-word rhyming phrases (extended backwards & forwards from rhyming anchors) and
/// single-word <-> 2-word mosaic rhymes within the active scope (`Stanza` or `Document`).
///
/// Updates `groups` and `assignments` so words absorbed into a unified phrase share that phrase's
/// color cleanly without double-underlining, and dissolves any singleton leftover groups.
#[allow(clippy::too_many_arguments)]
pub fn detect_phrase_and_mosaic_rhymes(
    lines: &[LineSpan],
    words: &[WordToken],
    resolved: &[ResolvedWord],
    overrides: &RhymeOverrides,
    scope: RhymeScope,
    allow_same_word: bool,
    groups: &mut Vec<RhymeGroup>,
    assignments: &mut [Option<(usize, RhymeStrength)>],
) -> Vec<RhymePhraseSpan> {
    if scope == RhymeScope::Off || words.len() < 3 {
        return Vec::new();
    }

    let mut phrase_spans: Vec<RhymePhraseSpan> = Vec::new();
    let mut word_in_phrase: Vec<bool> = vec![false; words.len()];

    // Step 1: Extend existing cross-line rhyming anchor pairs backwards AND forwards into
    // multi-word phrases (e.g. `dripping on my face` <-> `slipping on my pace`,
    // `That will replace me` <-> `That will erase me`, `She's got` <-> `She's got`).
    let snapshot_groups = groups.clone();
    let snapshot_assignments = assignments.to_vec();

    for group in &snapshot_groups {
        let members = &group.word_indices;
        if members.len() < 2 {
            continue;
        }

        // Map anchor_word_idx -> (back_ext, fwd_ext, strength)
        let mut best_ext_for_anchor: HashMap<usize, (usize, usize, RhymeStrength)> = HashMap::new();

        for i in 0..members.len() {
            let ai = members[i];
            let wi = &words[ai];
            let line_i = &lines[wi.line_idx];
            for &aj in &members[i + 1..] {
                let wj = &words[aj];
                if wi.line_idx == wj.line_idx {
                    continue;
                }
                if scope == RhymeScope::Stanza && wi.stanza_idx != wj.stanza_idx {
                    continue;
                }
                let line_j = &lines[wj.line_idx];

                // Walk backwards up to 4 words.
                let avail_back_i = ai - line_i.word_range.start;
                let avail_back_j = aj - line_j.word_range.start;
                let max_back = avail_back_i.min(avail_back_j).min(4);
                let mut back_ext = 0usize;

                for step in 1..=max_back {
                    let pi = ai - step;
                    let pj = aj - step;
                    if word_in_phrase[pi] || word_in_phrase[pj] {
                        break;
                    }
                    if words_match_in_phrase_prefix(
                        &words[pi],
                        &resolved[pi],
                        &words[pj],
                        &resolved[pj],
                        &snapshot_assignments,
                    ) {
                        back_ext = step;
                    } else {
                        break;
                    }
                }

                // Walk forwards up to 4 matching trailing words (e.g. `dripping on my face` /
                // `slipping on my pace`, or `That will replace me` / `That will erase me`).
                let avail_fwd_i = (line_i.word_range.end - 1).saturating_sub(ai);
                let avail_fwd_j = (line_j.word_range.end - 1).saturating_sub(aj);
                let max_fwd = avail_fwd_i.min(avail_fwd_j).min(4);
                let mut fwd_ext = 0usize;

                for step in 1..=max_fwd {
                    let ni = ai + step;
                    let nj = aj + step;
                    if word_in_phrase[ni] || word_in_phrase[nj] {
                        break;
                    }
                    if words_match_in_phrase_prefix(
                        &words[ni],
                        &resolved[ni],
                        &words[nj],
                        &resolved[nj],
                        &snapshot_assignments,
                    ) {
                        fwd_ext = step;
                    } else {
                        break;
                    }
                }

                // Skip purely identical repeated phrases unless `allow_same_word` is enabled!
                if back_ext + fwd_ext >= 1 {
                    let eff_first_i = match trim_weak_phrase_start(ai - back_ext, ai + fwd_ext, words)
                    {
                        Some(s) => s,
                        None => continue,
                    };
                    let eff_first_j = match trim_weak_phrase_start(aj - back_ext, aj + fwd_ext, words)
                    {
                        Some(s) => s,
                        None => continue,
                    };
                    let eff_back = (ai - eff_first_i).min(aj - eff_first_j);
                    if eff_back + fwd_ext == 0 {
                        continue;
                    }

                    // If same-word highlighting is OFF, require at least one pair of distinct
                    // rhyming words inside the phrase (e.g. `dripping`/`slipping` or `replace`/`erase`),
                    // whereas when same-word highlighting is ON, repeated refrains like `She's got`
                    // and `Don't know` highlight cleanly!
                    if !allow_same_word {
                        let span_len = eff_back + fwd_ext + 1;
                        let all_identical = (0..span_len).all(|k| {
                            words[ai - eff_back + k].normalized == words[aj - eff_back + k].normalized
                        });
                        if all_identical {
                            continue;
                        }
                    }

                    let strength_i = snapshot_assignments[ai]
                        .map(|(_, s)| s)
                        .unwrap_or(RhymeStrength::Perfect);
                    let strength_j = snapshot_assignments[aj]
                        .map(|(_, s)| s)
                        .unwrap_or(RhymeStrength::Perfect);
                    let strength = if strength_i == RhymeStrength::Perfect
                        && strength_j == RhymeStrength::Perfect
                    {
                        RhymeStrength::Perfect
                    } else {
                        RhymeStrength::Slant
                    };

                    let total_span = eff_back + fwd_ext;
                    best_ext_for_anchor
                        .entry(ai)
                        .and_modify(|e| {
                            if total_span > e.0 + e.1 {
                                *e = (eff_back, fwd_ext, strength);
                            }
                        })
                        .or_insert((eff_back, fwd_ext, strength));
                    best_ext_for_anchor
                        .entry(aj)
                        .and_modify(|e| {
                            if total_span > e.0 + e.1 {
                                *e = (eff_back, fwd_ext, strength);
                            }
                        })
                        .or_insert((eff_back, fwd_ext, strength));
                }
            }
        }

        if best_ext_for_anchor.len() >= 2 {
            let group_id = group.color_index;
            let mut entries: Vec<(usize, usize, RhymeStrength)> = best_ext_for_anchor
                .into_iter()
                .map(|(anchor, (back, fwd, s))| (anchor - back, anchor + fwd, s))
                .collect();
            entries.sort_by_key(|(start, _, _)| *start);

            for (first_w, last_w, strength) in entries {
                if (first_w..=last_w).any(|w| word_in_phrase[w]) {
                    continue;
                }
                // If this phrase's *ending* word belonged to another rhyme group (e.g. `about you`
                // absorbing `you`, which rhymed with `taboo`; or `dripping on my face` absorbing
                // `face`/`pace`, which rhymed with `space` on a 3rd line), carry over any remaining
                // un-phrased members of that ending word's rhyme group so they aren't orphaned!
                let absorbed_tail_group = snapshot_assignments[last_w]
                    .map(|(old_g, _)| old_g)
                    .filter(|&old_g| old_g != group_id);

                for w in first_w..=last_w {
                    word_in_phrase[w] = true;
                    assignments[w] = Some((group_id, strength));
                    if !groups[group_id].word_indices.contains(&w) {
                        groups[group_id].word_indices.push(w);
                    }
                }

                if let Some(old_g) = absorbed_tail_group {
                    let old_members = snapshot_groups[old_g].word_indices.clone();
                    for other_w in old_members {
                        if !word_in_phrase[other_w]
                            && assignments[other_w].is_some_and(|(cur_g, _)| cur_g == old_g)
                        {
                            let other_strength = snapshot_assignments[other_w]
                                .map(|(_, s)| s)
                                .unwrap_or(strength);
                            assignments[other_w] = Some((group_id, other_strength));
                            if !groups[group_id].word_indices.contains(&other_w) {
                                groups[group_id].word_indices.push(other_w);
                            }
                        }
                    }
                }

                phrase_spans.push(RhymePhraseSpan {
                    group_id,
                    color_index: group.color_index,
                    first_word_idx: first_w,
                    last_word_idx: last_w,
                    strength,
                });
            }
        }
    }

    // Step 1b: When `allow_same_word` is ON, also detect repeated 2-4 word refrain starts
    // across lines (like `"She's got"` on L26/L27/L28 or `"Don't know"` on L18/L19) even if
    // the repeated word pair wasn't already seeded by a different rhyming word!
    if allow_same_word {
        // Protect line-end distinct rhyme anchors (e.g. `you` / `taboo`) from being stolen
        // by a repeated same-word bigram, while allowing line-start refrains like `She's got`.
        let is_protected_end_rhyme = |widx: usize| -> bool {
            if !words[widx].is_line_end {
                return false;
            }
            let Some((gid, _)) = assignments[widx] else {
                return false;
            };
            let my_norm = &words[widx].normalized;
            groups[gid]
                .word_indices
                .iter()
                .any(|&other| &words[other].normalized != my_norm)
        };

        // Group consecutive 2-word bigrams not already in a phrase, skipping weak scaffolding prefixes.
        let mut by_bigram: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut bigram_order: Vec<(String, String)> = Vec::new();
        for line in lines {
            if line.is_blank || line.word_range.len() < 2 {
                continue;
            }
            for w0 in line.word_range.start..(line.word_range.end - 1) {
                let w1 = w0 + 1;
                if word_in_phrase[w0]
                    || word_in_phrase[w1]
                    || is_protected_end_rhyme(w0)
                    || is_protected_end_rhyme(w1)
                {
                    continue;
                }
                if is_weak_phrase_prefix_pub(&words[w0].normalized) {
                    continue;
                }
                // At least one of the two words shouldn't be a tiny stop word (so `She's got`,
                // `Don't know`, `I'm still` pass, while `to the` / `in a` are skipped).
                if is_stop_word_pub(&words[w0].normalized)
                    && is_stop_word_pub(&words[w1].normalized)
                {
                    continue;
                }
                let key = (words[w0].normalized.clone(), words[w1].normalized.clone());
                if !by_bigram.contains_key(&key) {
                    bigram_order.push(key.clone());
                }
                by_bigram.entry(key).or_default().push(w0);
            }
        }

        for key in bigram_order {
            let starts = &by_bigram[&key];
            // Partition occurrences by stanza if stanza-scoped.
            let mut by_bucket: HashMap<usize, Vec<usize>> = HashMap::new();
            for &w0 in starts {
                let bkey = match scope {
                    RhymeScope::Stanza => words[w0].stanza_idx,
                    RhymeScope::Document => 0,
                    RhymeScope::Off => unreachable!(),
                };
                by_bucket.entry(bkey).or_default().push(w0);
            }
            for (_, bucket_starts) in by_bucket {
                // Require occurrences on at least 2 distinct lines and not already in a phrase.
                let valid: Vec<usize> = bucket_starts
                    .into_iter()
                    .filter(|&w0| !word_in_phrase[w0] && !word_in_phrase[w0 + 1])
                    .collect();
                if valid.len() < 2 {
                    continue;
                }
                let first_line = words[valid[0]].line_idx;
                if !valid.iter().any(|&w0| words[w0].line_idx != first_line) {
                    continue;
                }

                // Extend forward if ALL occurrences also share the 3rd/4th word (e.g. "Working with the machine").
                let mut len = 2usize;
                while len < 4 {
                    let can_extend = valid.iter().all(|&w0| {
                        let line = &lines[words[w0].line_idx];
                        w0 + len < line.word_range.end && !word_in_phrase[w0 + len]
                    });
                    if !can_extend {
                        break;
                    }
                    let next_word = &words[valid[0] + len].normalized;
                    if valid.iter().all(|&w0| &words[w0 + len].normalized == next_word) {
                        len += 1;
                    } else {
                        break;
                    }
                }

                // Reuse existing group of the second word if all share it, else allocate a clean group.
                let group_id = groups.len();
                let mut group_words = Vec::new();
                for &w0 in &valid {
                    for w in w0..(w0 + len) {
                        word_in_phrase[w] = true;
                        assignments[w] = Some((group_id, RhymeStrength::Perfect));
                        group_words.push(w);
                    }
                    phrase_spans.push(RhymePhraseSpan {
                        group_id,
                        color_index: group_id,
                        first_word_idx: w0,
                        last_word_idx: w0 + len - 1,
                        strength: RhymeStrength::Perfect,
                    });
                }
                groups.push(RhymeGroup {
                    color_index: group_id,
                    word_indices: group_words,
                });
            }
        }
    }

    // Step 2: True Mosaic rhymes — a single 2+ syllable word matching a 2-word adjacent span
    // on another line (e.g. `shotgun` <-> `got one`, `inbound` <-> `in bound`).
    let word_syls: Vec<Vec<SyllablePhonetics>> = resolved
        .iter()
        .map(|r| {
            r.phonemes
                .as_deref()
                .map(extract_syllables)
                .unwrap_or_default()
        })
        .collect();

    // Collect candidate 2-word adjacent spans whose words aren't already in a phrase.
    // Skip spans starting with an unstressed stop word (prevents `"of light"` <-> `"polite"`).
    let mut two_word_spans: Vec<(usize, usize, SyllablePhonetics, SyllablePhonetics)> = Vec::new();
    for line in lines {
        if line.is_blank || line.word_range.len() < 2 {
            continue;
        }
        for w0 in line.word_range.start..(line.word_range.end - 1) {
            let w1 = w0 + 1;
            if word_in_phrase[w0] || word_in_phrase[w1] {
                continue;
            }
            if is_stop_word_pub(&words[w0].normalized) {
                continue;
            }
            if word_syls[w0].len() == 1 && word_syls[w1].len() == 1 {
                two_word_spans.push((
                    w0,
                    w1,
                    word_syls[w0][0].clone(),
                    word_syls[w1][0].clone(),
                ));
            }
        }
    }

    // Match multi-syllable single words against those 2-word spans.
    for (widx, tok) in words.iter().enumerate() {
        if word_in_phrase[widx] || word_syls[widx].len() < 2 {
            continue;
        }
        let syls = &word_syls[widx];
        let s_prev = &syls[syls.len() - 2];
        let s_last = &syls[syls.len() - 1];

        for &(p0, p1, ref p_prev, ref p_last) in &two_word_spans {
            if word_in_phrase[p0] || word_in_phrase[p1] {
                continue;
            }
            if words[p0].line_idx == tok.line_idx {
                continue;
            }
            if scope == RhymeScope::Stanza && words[p0].stanza_idx != tok.stanza_idx {
                continue;
            }
            if overrides.is_blocked(&tok.normalized, &words[p1].normalized) {
                continue;
            }

            // Require BOTH syllables' vowel nuclei to match AND exact final coda (prevents loose
            // false mosaics like `Quantum` <-> `got one`, while catching `shotgun` <-> `got one`).
            if s_prev.vowel != p_prev.vowel || s_last.vowel != p_last.vowel {
                continue;
            }
            if s_last.coda != p_last.coda {
                continue;
            }

            let strength = RhymeStrength::Perfect;

            let group_id = if let Some((existing_g, _)) = assignments[widx] {
                existing_g
            } else {
                let gid = groups.len();
                groups.push(RhymeGroup {
                    color_index: gid,
                    word_indices: vec![widx],
                });
                assignments[widx] = Some((gid, strength));
                gid
            };

            word_in_phrase[p0] = true;
            word_in_phrase[p1] = true;
            assignments[p0] = Some((group_id, strength));
            assignments[p1] = Some((group_id, strength));
            if !groups[group_id].word_indices.contains(&p0) {
                groups[group_id].word_indices.push(p0);
            }
            if !groups[group_id].word_indices.contains(&p1) {
                groups[group_id].word_indices.push(p1);
            }

            phrase_spans.push(RhymePhraseSpan {
                group_id,
                color_index: groups[group_id].color_index,
                first_word_idx: p0,
                last_word_idx: p1,
                strength,
            });
            break;
        }
    }

    // Prune reassigned word indices from old groups AND dissolve any singleton leftover groups
    // so phrase absorption never leaves orphan 1-word underlines behind!
    for (gid, grp) in groups.iter_mut().enumerate() {
        grp.word_indices
            .retain(|&w| assignments[w].is_some_and(|(ag, _)| ag == gid));
        grp.word_indices.sort_unstable();
        grp.word_indices.dedup();
        if grp.word_indices.len() == 1 {
            let orphan = grp.word_indices.pop().unwrap();
            assignments[orphan] = None;
        }
    }

    phrase_spans.sort_by_key(|s| s.first_word_idx);
    phrase_spans
}

/// Generate ranked single-word mosaic rhymes AND multi-word phrase rhymes for a user-selected phrase.
#[allow(clippy::too_many_arguments)]
pub(crate) fn suggest_phrase_rhymes(
    engine: &Phonetik,
    common_words: &CommonWordList,
    tail_bridges: &HashMap<String, String>,
    feminine_vocab: &[FeminineVocabEntry],
    mosaic_index: &MosaicIndex,
    overrides: &RhymeOverrides,
    phrase_raw: &str,
    include_slant: bool,
    expanded_vocab: bool,
    limit: usize,
) -> (usize, Vec<RhymeSuggestion>) {
    let tokens = tokenize_document(phrase_raw);
    if tokens.words.is_empty() {
        return (0, Vec::new());
    }

    let resolved: Vec<ResolvedWord> = tokens
        .words
        .iter()
        .map(|w| resolve_word(engine, &w.normalized))
        .collect();
    let total_syllables: usize = resolved.iter().map(|r| r.syllables).sum();

    // If selection actually only contained a single word, delegate to normal word suggestions.
    if tokens.words.len() == 1 {
        let w = &tokens.words[0];
        let sugs = suggest_rhymes(
            engine,
            common_words,
            tail_bridges,
            feminine_vocab,
            overrides,
            resolved[0].phonemes.as_deref(),
            &resolved[0].lookup_key,
            &w.normalized,
            include_slant,
            expanded_vocab,
            limit,
        );
        return (total_syllables, sugs);
    }

    let phrase_norm: String = tokens
        .words
        .iter()
        .map(|w| w.normalized.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    let mut results: Vec<RhymeSuggestion> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(phrase_norm.clone());

    // 1. Single-word multi-syllable mosaic matches matching the phrase's final 2 syllables!
    let mut all_syls: Vec<SyllablePhonetics> = Vec::new();
    for r in &resolved {
        if let Some(ph) = &r.phonemes {
            all_syls.extend(extract_syllables(ph));
        }
    }
    if all_syls.len() >= 2 {
        let prev = &all_syls[all_syls.len() - 2];
        let last = &all_syls[all_syls.len() - 1];
        let mosaic_hits = mosaic_index.find_mosaic_words(
            &prev.vowel,
            &last.vowel,
            &last.coda,
            include_slant,
            24,
        );
        for (word, syls, strength, label, _) in mosaic_hits {
            if overrides.is_blocked(&phrase_norm, &word) || !seen.insert(word.clone()) {
                continue;
            }
            let user_boost = overrides.boost_of(&phrase_norm, &word);
            results.push(RhymeSuggestion {
                word,
                syllables: syls,
                strength,
                kind_label: label,
                user_boost,
            });
        }
    }

    // 2. Multi-word phrase rhymes combining top rhymes for the final word + penultimate word.
    let n = tokens.words.len();
    let last_tok = &tokens.words[n - 1];
    let last_res = &resolved[n - 1];
    let prev_tok = &tokens.words[n - 2];
    let prev_res = &resolved[n - 2];

    let leading_prefix: String = if n > 2 {
        tokens.words[..n - 2]
            .iter()
            .map(|w| w.normalized.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    let leading_syls: usize = resolved[..n - 2].iter().map(|r| r.syllables).sum();

    let last_rhymes = suggest_rhymes(
        engine,
        common_words,
        tail_bridges,
        feminine_vocab,
        overrides,
        last_res.phonemes.as_deref(),
        &last_res.lookup_key,
        &last_tok.normalized,
        include_slant,
        expanded_vocab,
        18,
    );

    let mut prev_candidates: Vec<(String, usize, bool)> = Vec::new();
    let prev_is_frame_word = matches!(
        prev_tok.normalized.as_str(),
        "the" | "a" | "my" | "your" | "our" | "his" | "her" | "in" | "on" | "to" | "of" | "for" | "you" | "me"
    );

    // For framing words like "my face" / "the night", keep the original frame word first (so
    // "my pace", "my grace", "the light" show up!) AND also mix in rhymes for it ("high pace", "sky space").
    if prev_is_frame_word {
        prev_candidates.push((prev_tok.normalized.clone(), prev_res.syllables, true));
    }

    let prev_rhymes = suggest_rhymes(
        engine,
        common_words,
        tail_bridges,
        feminine_vocab,
        overrides,
        prev_res.phonemes.as_deref(),
        &prev_res.lookup_key,
        &prev_tok.normalized,
        false, // keep prefix word rhymes crisp (perfect rhymes)
        false,
        8,
    );
    for pr in prev_rhymes.into_iter().take(6) {
        if pr.syllables == prev_res.syllables {
            prev_candidates.push((pr.word, pr.syllables, false));
        }
    }
    if !prev_is_frame_word {
        prev_candidates.push((prev_tok.normalized.clone(), prev_res.syllables, true));
    }

    // Interleave pairs by combined quality (best `last_rhymes` x best `prev_candidates`).
    for lr in &last_rhymes {
        for (pw, psyl, _is_same_prev) in prev_candidates.iter().take(4) {
            if results.len() >= limit {
                break;
            }
            if pw == &lr.word {
                continue;
            }
            let phrase = if leading_prefix.is_empty() {
                format!("{pw} {}", lr.word)
            } else {
                format!("{leading_prefix} {pw} {}", lr.word)
            };
            if overrides.is_blocked(&phrase_norm, &phrase) || !seen.insert(phrase.clone()) {
                continue;
            }
            let user_boost = overrides.boost_of(&phrase_norm, &phrase);
            results.push(RhymeSuggestion {
                word: phrase,
                syllables: leading_syls + psyl + lr.syllables,
                strength: lr.strength,
                kind_label: "phrase",
                user_boost,
            });
        }
        if results.len() >= limit {
            break;
        }
    }

    // Respect user boosts / demotions cleanly.
    results.sort_by(|a, b| {
        let bucket = |v: i32| if v > 0 { 0u8 } else if v == 0 { 1 } else { 2 };
        bucket(a.user_boost)
            .cmp(&bucket(b.user_boost))
            .then_with(|| b.user_boost.cmp(&a.user_boost))
    });
    results.truncate(limit);

    (total_syllables, results)
}
