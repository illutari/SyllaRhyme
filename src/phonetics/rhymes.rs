use std::collections::{HashMap, HashSet};

use phonetik::{Phonetik, RhymeType};

use super::overrides::{CustomRhymeKind, RhymeOverrides};
use super::syllables::{ResolvedWord, resolve_word};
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
    /// User rank adjustment (`> 0` promoted higher, `< 0` demoted lower, `0` default).
    pub user_boost: i32,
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
pub(crate) struct PhoneticSignature {
    /// Tail from the last primary-stressed (`1`) vowel (standard perfect rhyme).
    primary: Option<RhymeTail>,
    /// Tail from the last stressed (`1` or `2`) vowel — OR a final syllable carrying an
    /// unreduced full vowel/diphthong that CMUdict marked `0` in compounds (e.g. `rewind`
    /// `R IY1 W AY0 N D` -> `AY N D`).
    final_stressed: Option<RhymeTail>,
}

/// Pre-extracted feminine/polysyllabic entry from our common English vocabulary so
/// multi-syllable words (`visually`, `musical`, `mixing`, `doesn't`, `orange`, `silver`)
/// get rich, phonetically ranked near & slant suggestions beyond `phonetik`'s masculine index.
#[derive(Debug, Clone)]
pub(crate) struct FeminineVocabEntry {
    pub word: String,
    pub syllables: usize,
    pub rank: u32,
    pub sig: PhoneticSignature,
}

/// Build the lazy feminine/polysyllabic vocabulary index from our frequency-ordered common list.
pub(crate) fn build_feminine_vocab(
    engine: &Phonetik,
    common_words: &CommonWordList,
) -> Vec<FeminineVocabEntry> {
    let mut entries = Vec::with_capacity(12_000);
    for (rank, word) in common_words.top_common_words(25_000).iter().enumerate() {
        if word.len() < 3 {
            continue;
        }
        let Some(info) = engine.lookup(word) else {
            continue;
        };
        if info.syllable_count < 2 {
            continue;
        }
        let sig = extract_signature(&info.phonemes);
        let is_fem = sig.primary.as_ref().is_some_and(|t| t.is_feminine)
            || sig.final_stressed.as_ref().is_some_and(|t| t.is_feminine);
        if !is_fem {
            continue;
        }
        entries.push(FeminineVocabEntry {
            word: word.clone(),
            syllables: info.syllable_count.max(1),
            rank: rank as u32,
            sig,
        });
    }
    entries
}

pub(crate) fn is_vowel_phoneme_pub(p: &str) -> bool {
    is_vowel_phoneme(p)
}

pub(crate) fn strip_stress_pub(p: &str) -> String {
    strip_stress(p)
}

pub(crate) fn slice_edit_distance_pub(a: &[String], b: &[String]) -> usize {
    slice_edit_distance(a, b)
}

pub(crate) fn consonant_class_pub(p: &str) -> u8 {
    consonant_class(p)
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

/// Full unreduced vowels/diphthongs that can carry compound stress even when CMUdict
/// annotates them with `0` in compound/prefixed words (e.g. `rewind` = `R IY1 W AY0 N D`).
/// Deliberately excludes reduced/unstressed vowels (`AH0`, `IH0`, `ER0`, `IY0`, `UH0`) so
/// words like `mercy`, `heavy`, `rabbit`, `levin`, `bastard's` are never affected.
fn is_unreduced_compound_vowel(base_vowel: &str) -> bool {
    matches!(
        base_vowel,
        "AY" | "AW" | "OW" | "EY" | "OY" | "UW" | "AE" | "AA" | "AO"
    )
}

/// Collapse pre-liquid schwa (`<VOWEL> AH L` -> `<VOWEL> L`), capturing standard English
/// rhyming equivalences like `cruel` (`UW AH L`) <-> `tool` (`UW L`), `trial` (`AY AH L`)
/// <-> `mile` (`AY L`), `royal` (`OY AH L`) <-> `oil` (`OY L`), `towel` (`AW AH L`) <-> `owl` (`AW L`).
fn collapse_pre_liquid_schwa(tail: &RhymeTail) -> Option<RhymeTail> {
    if tail.rest.len() == 2 && tail.rest[0] == "AH" && tail.rest[1] == "L" {
        return Some(RhymeTail {
            vowel: tail.vowel.clone(),
            rest: vec!["L".to_string()],
            coda: vec!["L".to_string()],
            is_feminine: false,
        });
    }
    None
}

/// Return the alternate pre-liquid schwa tail key (both directions: `UW_AH_L` <-> `UW_L`)
/// so suggestions for `cruel` also include `tool`/`school`/`cool`, and `tool` also includes `cruel`/`jewel`/`fuel`.
fn alternate_pre_liquid_key(tail: &RhymeTail) -> Option<String> {
    if let Some(collapsed) = collapse_pre_liquid_schwa(tail) {
        return Some(collapsed.key());
    }
    if !tail.is_feminine
        && tail.coda.len() == 1
        && tail.coda[0] == "L"
        && matches!(tail.vowel.as_str(), "UW" | "AY" | "OY" | "AW" | "IY")
    {
        return Some(format!("{}_AH_L", tail.vowel));
    }
    None
}

/// Exact (uncollapsed) final-stressed tail key for a phoneme sequence.
pub fn raw_final_tail_key(phonemes: &[String]) -> Option<String> {
    let sig = extract_signature(phonemes);
    let tail = sig.final_stressed.as_ref().or(sig.primary.as_ref())?;
    Some(tail.key())
}

fn extract_signature(phonemes: &[String]) -> PhoneticSignature {
    let last_primary = phonemes.iter().rposition(|p| vowel_stress(p) == Some(1));
    let last_stressed = phonemes
        .iter()
        .rposition(|p| matches!(vowel_stress(p), Some(1 | 2)));
    let last_vowel = phonemes.iter().rposition(|p| is_vowel_phoneme(p));

    let primary_idx = last_primary.or(last_stressed).or(last_vowel);
    let mut final_idx = last_stressed.or(last_primary).or(last_vowel);

    // If the final syllable carries an unreduced full vowel/diphthong marked `0` after an
    // earlier stressed syllable (e.g. `rewind` = `R IY1 W AY0 N D`), promote it to `final_stressed`!
    if let (Some(lv), Some(fi)) = (last_vowel, final_idx)
        && lv > fi
        && vowel_stress(&phonemes[lv]) == Some(0)
    {
        let base = strip_stress(&phonemes[lv]);
        let has_coda = lv + 1 < phonemes.len();
        if is_unreduced_compound_vowel(&base) && (has_coda || matches!(base.as_str(), "AY" | "AW" | "OW" | "EY" | "OY")) {
            final_idx = Some(lv);
        }
    }

    PhoneticSignature {
        primary: primary_idx.map(|idx| extract_tail_from(phonemes, idx)),
        final_stressed: final_idx.map(|idx| extract_tail_from(phonemes, idx)),
    }
}

pub(crate) fn is_stop_word_pub(word: &str) -> bool {
    is_internal_stop_word(word)
}

/// Strictly weak unstressed scaffolding words (articles, tiny prepositions, copulas)
/// that shouldn't start a 2-word phrase on their own (e.g. "a ghost", "is racing", "of light").
/// Contractions with a subject+verb ("she's", "i'm", "he's", "don't", "we're") are intentionally
/// NOT in this list so repeated chorus phrases like "She's got" and "I'm still" highlight cleanly!
pub(crate) fn is_weak_phrase_prefix_pub(word: &str) -> bool {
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
            | "is"
            | "am"
            | "are"
            | "was"
            | "were"
            | "be"
    )
}

/// High-frequency unstressed function words & pronouns ignored for *internal* automatic
/// rhyme highlighting so common scaffolding ("he", "you", "on my", "in the") doesn't drown
/// out real rhymes. End-of-line words are NEVER filtered here so end rhymes like
/// "replace me / erase me" or "I see you / what you do" still highlight cleanly!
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
            | "be"
            | "it"
            | "its"
            | "it's"
            | "my"
            | "your"
            | "our"
            | "his"
            | "her"
            | "their"
            | "this"
            | "that"
            | "that's"
            | "these"
            | "those"
            | "with"
            | "from"
            | "as"
            | "i"
            | "i'm"
            | "if"
            | "than"
            | "into"
            | "onto"
            | "he"
            | "he's"
            | "she"
            | "she's"
            | "we"
            | "we're"
            | "they"
            | "they're"
            | "you"
            | "you're"
            | "me"
            | "him"
            | "them"
            | "us"
            | "do"
            | "did"
            | "does"
            | "can"
            | "will"
            | "would"
            | "should"
            | "could"
            | "have"
            | "has"
            | "had"
            | "what"
            | "who"
            | "when"
            | "where"
            | "how"
            | "there"
            | "there's"
            | "here"
            | "so"
            | "no"
            | "not"
            | "just"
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

/// Check if two words form a perfect rhyme (including compound secondary-stress perfect rhymes
/// and pre-liquid schwa equivalences like `cruel` [UW AH L] <-> `tool` [UW L]).
fn is_perfect_rhyme(a: &PhoneticSignature, b: &PhoneticSignature) -> bool {
    let tails_match = |ta: &RhymeTail, tb: &RhymeTail| -> bool {
        if ta.vowel == tb.vowel && ta.rest == tb.rest {
            return true;
        }
        let ca = collapse_pre_liquid_schwa(ta);
        let cb = collapse_pre_liquid_schwa(tb);
        let eff_a = ca.as_ref().unwrap_or(ta);
        let eff_b = cb.as_ref().unwrap_or(tb);
        eff_a.vowel == eff_b.vowel && eff_a.rest == eff_b.rest
    };

    if let (Some(ta), Some(tb)) = (&a.primary, &b.primary)
        && tails_match(ta, tb)
    {
        return true;
    }
    // Compound match: e.g. "down" (`AW N`) and "downtown" (`AW2 N`), or `rewind` (`AY0 N D`) and `find` (`AY1 N D`).
    if let (Some(ta), Some(tb)) = (&a.final_stressed, &b.final_stressed)
        && tails_match(ta, tb)
    {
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
        // Post-vocalic `R` strongly colors the vowel in rhotic English (`heart` vs `got`,
        // `not` vs `heart`). Disallow inserting/deleting a leading `R` unless the remaining coda
        // already shares 2+ consonants (e.g. `palms` [M Z] <-> `arms` [R M Z]).
        let a_starts_r = ta.coda.first().map(String::as_str) == Some("R");
        let b_starts_r = tb.coda.first().map(String::as_str) == Some("R");
        if a_starts_r != b_starts_r {
            let shared_count = ta.coda.iter().filter(|c| tb.coda.contains(c)).count();
            if shared_count < 2 {
                continue;
            }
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

/// Check if two words form a stress-compatible variant perfect rhyme via `phonetik::compare`
/// (e.g. `been`/`when` where CMUdict has a variant pronunciation), strictly rejecting
/// stress-mismatched false positives (`he`/`heavy`, `me`/`mercy`) AND reduced-schwa false
/// positives (`sun`/`been` where `been` has a reduced `B AH0 N` variant).
fn is_stress_compatible_variant_perfect(
    engine: &Phonetik,
    key_a: &str,
    sig_a: Option<&PhoneticSignature>,
    key_b: &str,
    sig_b: Option<&PhoneticSignature>,
) -> bool {
    if key_a == key_b {
        return false;
    }
    let (Some(sa), Some(sb)) = (sig_a, sig_b) else {
        return false;
    };
    let (Some(ta), Some(tb)) = (&sa.final_stressed, &sb.final_stressed) else {
        return false;
    };
    if ta.is_feminine != tb.is_feminine {
        return false;
    }
    if ta.coda != tb.coda {
        return false;
    }
    // Prevent unstressed reduced-vowel CMUdict variants (e.g. `been` B AH0 N matching `sun` S AH1 N).
    if !vowels_are_close(&ta.vowel, &tb.vowel) {
        return false;
    }
    engine
        .compare(key_a, key_b)
        .is_some_and(|cmp| cmp.rhyme_type == RhymeType::Perfect)
}

/// Determine whether two words form a strong feminine assonance / flap rhyme
/// (e.g. `sweaty` [EH T IY] <-> `already` [EH D IY] <-> `heavy` [EH V IY],
/// `worry` [ER IY] <-> `bury` [EH R IY], `different` [IH F R AH N T] <-> `distant` [IH S T AH N T],
/// `poverty` [AA V ER T IY] <-> `equality` [AA L AH T IY]).
fn is_feminine_assonance_rhyme(a: &PhoneticSignature, b: &PhoneticSignature) -> bool {
    let (Some(ta), Some(tb)) = (&a.primary, &b.primary) else {
        return false;
    };
    if !ta.is_feminine || !tb.is_feminine {
        return false;
    }

    // Special American English r-colored feminine match: `ER IY` (`worry`, `hurry`, `blurry`)
    // <-> `EH R IY` (`bury`, `berry`, `very`, `merry`).
    let is_er_iy = |t: &RhymeTail| t.vowel == "ER" && t.rest.as_slice() == ["IY"];
    let is_eh_r_iy = |t: &RhymeTail| t.vowel == "EH" && t.rest.as_slice() == ["R", "IY"];
    if (is_er_iy(ta) && is_eh_r_iy(tb)) || (is_eh_r_iy(ta) && is_er_iy(tb)) {
        return true;
    }

    if ta.vowel != tb.vowel {
        return false;
    }

    // Same stressed vowel + same length trailing phonemes with at most 1 consonant difference
    // (e.g. sweaty/already/heavy, nervous/surface).
    if ta.rest.len() == tb.rest.len() && slice_edit_distance(&ta.rest, &tb.rest) <= 1 {
        return true;
    }

    // Same stressed vowel + identical final unstressed syllable (2+ phonemes, e.g.
    // `different` [IH F R AH N T] <-> `distant` [IH S T AH N T],
    // `mixing` [IH K S IH NG] <-> `missing` [IH S IH NG] / `kicking` [IH K IH NG],
    // `visually` [IH ZH W AH L IY] <-> `physically` [IH Z IH K AH L IY],
    // `musical` [UW Z IH K AH L] <-> `beautiful` [UW T AH F AH L],
    // `poverty` [AA V ER T IY] <-> `equality` [AA L AH T IY]).
    // Also strip an optional final alveolar stop `T`/`D` after `N` (`doesn't` [AH Z AH N T]
    // <-> `sudden` [AH D AH N] / `button` [AH T AH N] / `husband` [AH Z B AH N D]).
    fn strip_final_nt(rest: &[String]) -> &[String] {
        let len = rest.len();
        if len >= 3
            && matches!(rest[len - 1].as_str(), "T" | "D")
            && rest[len - 2] == "N"
        {
            &rest[..len - 1]
        } else {
            rest
        }
    }
    let ra = strip_final_nt(&ta.rest);
    let rb = strip_final_nt(&tb.rest);
    if ra.len() >= 2 && rb.len() >= 2 {
        let tail_a = &ra[ra.len() - 2..];
        let tail_b = &rb[rb.len() - 2..];
        if tail_a == tail_b {
            return true;
        }
    }

    // Slight trailing `-y` <-> `-ing` flap match with exact medial coda
    // (`sweaty` [EH T IY] <-> `forgetting` [EH T IH NG]). Strictly gated so
    // unrelated endings (`musical` [-AH L] vs `confusing` [-IH NG] or `doesn't` [-AH N T]
    // vs `puzzle` [-AH L]) never leak in.
    let is_iy_vs_ing = |x: &[String], y: &[String]| -> bool {
        x.len() <= 3
            && y.len() <= 3
            && x.last().map(String::as_str) == Some("IY")
            && y.len() >= 2
            && y[y.len() - 2..] == ["IH", "NG"]
    };
    !ta.coda.is_empty()
        && ta.coda == tb.coda
        && (is_iy_vs_ing(&ta.rest, &tb.rest) || is_iy_vs_ing(&tb.rest, &ta.rest))
}

/// Wrenched / unstressed-final `-IY0` end rhyme (e.g. line-end `diversity` / `me`,
/// line-end `secretly` / `me`, line-end `poverty` / `equality` even when stressed vowels differ).
/// Strictly gated on BOTH words being line-end words (`is_line_end`) so internal pronouns
/// (`he`, `me`) NEVER cause false highlights!
fn is_line_end_iy_rhyme(
    tok_a: &WordToken,
    sig_a: &PhoneticSignature,
    tok_b: &WordToken,
    sig_b: &PhoneticSignature,
) -> bool {
    if !tok_a.is_line_end || !tok_b.is_line_end {
        return false;
    }
    let ends_iy = |sig: &PhoneticSignature| -> Option<bool /* is_stressed_iy */> {
        let t = sig.final_stressed.as_ref()?;
        if !t.is_feminine && t.vowel == "IY" && t.coda.is_empty() {
            Some(true)
        } else if t.is_feminine && t.rest.last().map(String::as_str) == Some("IY") {
            Some(false)
        } else {
            None
        }
    };
    let (Some(sa_stressed), Some(sb_stressed)) = (ends_iy(sig_a), ends_iy(sig_b)) else {
        return false;
    };
    // Match stressed line-end `IY` (`me`, `be`, `free`) with unstressed `-y`/`-ly`/`-ity` (`secretly`, `diversity`),
    // OR two 3+ syllable `-ity`/`-erty` line-end words ending in `T IY`.
    if sa_stressed != sb_stressed {
        return true;
    }
    if !sa_stressed && !sb_stressed {
        let ends_t_iy = |sig: &PhoneticSignature| {
            sig.primary
                .as_ref()
                .is_some_and(|t| t.rest.len() >= 2 && t.rest[t.rest.len() - 2..] == ["T", "IY"])
        };
        if ends_t_iy(sig_a) && ends_t_iy(sig_b) {
            return true;
        }
    }
    false
}

fn is_vowel_base(p: &str) -> bool {
    matches!(
        p,
        "AA" | "AE"
            | "AH"
            | "AO"
            | "AW"
            | "AY"
            | "EH"
            | "ER"
            | "EY"
            | "IH"
            | "IY"
            | "OW"
            | "OY"
            | "UH"
            | "UW"
    )
}

/// Detect internal and end-rhyme groups across the document (both across lines and
/// within the same line for eligible words).
///
/// Aligns with `suggest_rhymes` so any `perfect`, `near`, or `slant` suggestion inserted
/// into the same scope is recognized and underlined consistently, including stress-compatible
/// CMUdict pronunciation variants (e.g. `been`/`when`) and user [`RhymeOverrides`].
///
/// Returns `(groups, per_word_assignment)` where each word assignment is
/// `Option<(group_id, RhymeStrength)>`.
#[allow(clippy::too_many_arguments)]
pub fn detect_rhyme_groups(
    engine: &Phonetik,
    words: &[WordToken],
    resolved: &[ResolvedWord],
    overrides: &RhymeOverrides,
    scope: RhymeScope,
    include_slant: bool,
    allow_same_word: bool,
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

    let pair_blocked = |wi: usize, wj: usize| -> bool {
        let a = &words[wi].normalized;
        let b = &words[wj].normalized;
        overrides.is_blocked(a, b) || overrides.is_blocked(b, a)
    };

    let custom_pair_kind = |wi: usize, wj: usize| -> Option<CustomRhymeKind> {
        let a = &words[wi].normalized;
        let b = &words[wj].normalized;
        overrides.custom_rhyme_kind(a, b)
    };

    let pair_boosted = |wi: usize, wj: usize| -> bool {
        let a = &words[wi].normalized;
        let b = &words[wj].normalized;
        overrides.boost_of(a, b) > 0 || overrides.boost_of(b, a) > 0
    };

    let is_variant_perfect = |wi: usize, wj: usize| -> bool {
        if custom_pair_kind(wi, wj) == Some(CustomRhymeKind::Perfect) {
            return true;
        }
        is_stress_compatible_variant_perfect(
            engine,
            &resolved[wi].lookup_key,
            sigs[wi].as_ref(),
            &resolved[wj].lookup_key,
            sigs[wj].as_ref(),
        )
    };

    let is_near_match = |wi: usize, wj: usize| -> bool {
        if pair_blocked(wi, wj) {
            return false;
        }
        if matches!(
            custom_pair_kind(wi, wj),
            Some(CustomRhymeKind::Near | CustomRhymeKind::Slant)
        ) || pair_boosted(wi, wj)
        {
            return true;
        }
        let (Some(sa), Some(sb)) = (&sigs[wi], &sigs[wj]) else {
            return false;
        };
        is_strong_slant_rhyme(sa, sb)
            || is_feminine_assonance_rhyme(sa, sb)
            || is_line_end_iy_rhyme(&words[wi], sa, &words[wj], sb)
    };

    let is_loose_slant_match = |wi: usize, wj: usize| -> bool {
        if pair_blocked(wi, wj) {
            return false;
        }
        let (Some(sa), Some(sb)) = (&sigs[wi], &sigs[wj]) else {
            return false;
        };
        is_good_slant_suggestion(sa, sb)
    };

    // Partition word indices by scope bucket (stanza_idx or single bucket 0).
    // Include OOV words too if they participate in a user-added custom rhyme!
    let mut buckets: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut bucket_map: HashMap<usize, usize> = HashMap::new();
    for (idx, tok) in words.iter().enumerate() {
        let has_custom = overrides
            .per_word
            .get(&tok.normalized)
            .is_some_and(|w| !w.custom_rhymes.is_empty());
        if sigs[idx].is_none() && !has_custom {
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
        // Phase 1: Group exact perfect rhymes by final-stressed tail key.
        let mut perfect_clusters: Vec<Vec<(usize, RhymeStrength)>> = Vec::new();
        let mut assigned_in_bucket: HashSet<usize> = HashSet::new();

        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        let mut key_order: Vec<String> = Vec::new();
        for &widx in &bucket_words {
            if let Some(sig) = &sigs[widx]
                && let Some(tail) = &sig.final_stressed
            {
                let key = collapse_pre_liquid_schwa(tail)
                    .unwrap_or_else(|| tail.clone())
                    .key();
                if !by_key.contains_key(&key) {
                    key_order.push(key.clone());
                }
                by_key.entry(key).or_default().push(widx);
            }
        }

        for key in key_order {
            let indices = &by_key[&key];
            if has_rhyme_cluster(indices, words, allow_same_word) {
                let mut cluster = Vec::with_capacity(indices.len());
                for &widx in indices {
                    if cluster.first().is_some_and(|&(seed, _)| pair_blocked(seed, widx)) {
                        continue;
                    }
                    assigned_in_bucket.insert(widx);
                    cluster.push((widx, RhymeStrength::Perfect));
                }
                let cluster_indices: Vec<usize> = cluster.iter().map(|(w, _)| *w).collect();
                if has_rhyme_cluster(&cluster_indices, words, allow_same_word) {
                    perfect_clusters.push(cluster);
                } else {
                    for (widx, _) in cluster {
                        assigned_in_bucket.remove(&widx);
                    }
                }
            }
        }

        // Check perfect matches where primary != final_stressed, stress-compatible CMUdict variant
        // (e.g. `been`/`when`), or user-added custom Perfect rhyme.
        for &widx in &bucket_words {
            if assigned_in_bucket.contains(&widx) {
                continue;
            }
            for cluster in &mut perfect_clusters {
                let seed = cluster[0].0;
                if pair_blocked(seed, widx) || words[widx].normalized == words[seed].normalized {
                    continue;
                }
                let sig_match = matches!(
                    (&sigs[seed], &sigs[widx]),
                    (Some(sig_seed), Some(sig_w)) if is_perfect_rhyme(sig_seed, sig_w)
                );
                if sig_match || is_variant_perfect(seed, widx) {
                    assigned_in_bucket.insert(widx);
                    cluster.push((widx, RhymeStrength::Perfect));
                    break;
                }
            }
        }

        for i in 0..bucket_words.len() {
            let wi = bucket_words[i];
            if assigned_in_bucket.contains(&wi) {
                continue;
            }
            let mut matched = vec![wi];
            for &wj in &bucket_words[i + 1..] {
                if assigned_in_bucket.contains(&wj) || pair_blocked(wi, wj) {
                    continue;
                }
                let sig_match = matches!(
                    (&sigs[wi], &sigs[wj]),
                    (Some(sig_i), Some(sig_j)) if is_perfect_rhyme(sig_i, sig_j)
                );
                if words[wi].normalized == words[wj].normalized
                    || sig_match
                    || is_variant_perfect(wi, wj)
                {
                    matched.push(wj);
                }
            }
            if has_rhyme_cluster(&matched, words, allow_same_word) {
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

        // Phase 2: Same-vowel NEAR rhymes, feminine assonance, & line-end -IY rhymes (+ custom).
        // Runs completely BEFORE Phase 3 (different-vowel slant) so strong same-vowel near rhymes
        // like `sick` / `twenty-six` are NEVER stolen by weak consonance (`makes` / `twenty-six`)!
        let is_explicit_custom_slant = |wi: usize, wj: usize| -> bool {
            !pair_blocked(wi, wj)
                && matches!(
                    custom_pair_kind(wi, wj),
                    Some(CustomRhymeKind::Near | CustomRhymeKind::Slant)
                )
        };

        // 2a: Attach unassigned words to an existing cluster if they near-rhyme (when slant is on)
        // or were explicitly added by the user as a custom rhyme.
        for &widx in &bucket_words {
            if assigned_in_bucket.contains(&widx) {
                continue;
            }
            for cluster in &mut perfect_clusters {
                let seed = cluster[0].0;
                if words[widx].normalized != words[seed].normalized
                    && ((include_slant && is_near_match(seed, widx))
                        || is_explicit_custom_slant(seed, widx))
                {
                    assigned_in_bucket.insert(widx);
                    cluster.push((widx, RhymeStrength::Slant));
                    break;
                }
            }
        }

        // 2b: Pair remaining unassigned words into near-rhyme clusters (e.g. `down`/`inbound`,
        // `sick`/`twenty-six`, `worry`/`bury`, `reload`/`retold`, `different`/`distant`).
        for i in 0..bucket_words.len() {
            let wi = bucket_words[i];
            if assigned_in_bucket.contains(&wi) {
                continue;
            }
            let mut matched = vec![wi];
            for &wj in &bucket_words[i + 1..] {
                if assigned_in_bucket.contains(&wj) || pair_blocked(wi, wj) {
                    continue;
                }
                if words[wi].normalized == words[wj].normalized
                    || (include_slant && is_near_match(wi, wj))
                    || is_explicit_custom_slant(wi, wj)
                {
                    matched.push(wj);
                }
            }
            if has_rhyme_cluster(&matched, words, allow_same_word) {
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

        // Phase 3: Different-vowel close slant rhymes (e.g. `been`/`seen`, `line`/`join`).
        if include_slant {
            // 3a: Attach remaining unassigned words to existing clusters via close-vowel slant.
            for &widx in &bucket_words {
                if assigned_in_bucket.contains(&widx) {
                    continue;
                }
                for cluster in &mut perfect_clusters {
                    let seed = cluster[0].0;
                    if words[widx].normalized != words[seed].normalized
                        && is_loose_slant_match(seed, widx)
                    {
                        assigned_in_bucket.insert(widx);
                        cluster.push((widx, RhymeStrength::Slant));
                        break;
                    }
                }
            }

            // 3b: Pair remaining unassigned words via close-vowel slant.
            for i in 0..bucket_words.len() {
                let wi = bucket_words[i];
                if assigned_in_bucket.contains(&wi) {
                    continue;
                }
                let mut matched = vec![wi];
                for &wj in &bucket_words[i + 1..] {
                    if assigned_in_bucket.contains(&wj) || pair_blocked(wi, wj) {
                        continue;
                    }
                    if words[wi].normalized == words[wj].normalized
                        || is_loose_slant_match(wi, wj)
                    {
                        matched.push(wj);
                    }
                }
                if has_rhyme_cluster(&matched, words, allow_same_word) {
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

        // 2c: Merge feminine assonance / flap clusters (e.g. `sweaty`/`spaghetti` [EH T IY] +
        // `already`/`ready` [EH D IY] + `heavy` [EH V IY]) into unified rhyme families!
        if include_slant && perfect_clusters.len() >= 2 {
            let mut i = 0;
            while i < perfect_clusters.len() {
                let seed_i = perfect_clusters[i][0].0;
                let mut j = i + 1;
                while j < perfect_clusters.len() {
                    let seed_j = perfect_clusters[j][0].0;
                    let can_merge = !pair_blocked(seed_i, seed_j)
                        && matches!(
                            (&sigs[seed_i], &sigs[seed_j]),
                            (Some(sa), Some(sb)) if is_feminine_assonance_rhyme(sa, sb)
                        );
                    if can_merge {
                        let moved = perfect_clusters.remove(j);
                        for (w, _) in moved {
                            perfect_clusters[i].push((w, RhymeStrength::Slant));
                        }
                    } else {
                        j += 1;
                    }
                }
                i += 1;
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

fn has_rhyme_cluster(indices: &[usize], words: &[WordToken], allow_same_word: bool) -> bool {
    if indices.len() < 2 {
        return false;
    }
    if allow_same_word {
        return true;
    }
    let first_word = &words[indices[0]].normalized;
    indices.iter().any(|&i| &words[i].normalized != first_word)
}

/// Returns true if two ARPAbet vowel nuclei are close enough in English prosody
/// to form a convincing slant rhyme when sharing the exact same coda consonants
/// (e.g. `IH`/`IY` -> `been`/`seen`, `IH`/`EH` -> `been`/`then`, `AY`/`EY` -> `line`/`rain`).
/// Rejects distant vowel pairs like `AY`/`AE` (`line`/`japan`) or `AY`/`AH` (`line`/`one`).
fn vowels_are_close(v1: &str, v2: &str) -> bool {
    if v1 == v2 {
        return true;
    }
    let (a, b) = if v1 < v2 { (v1, v2) } else { (v2, v1) };
    matches!(
        (a, b),
        ("AA", "AE")
            | ("AA", "AH")
            | ("AA", "AO")
            | ("AA", "AW")
            | ("AE", "EH")
            | ("AH", "ER")
            | ("AH", "UH")
            | ("AO", "ER")
            | ("AO", "OW")
            | ("AW", "OW")
            | ("AY", "EY")
            | ("AY", "OY")
            | ("EH", "ER")
            | ("EH", "EY")
            | ("EH", "IH")
            | ("EY", "IY")
            | ("IH", "IY")
            | ("OW", "OY")
            | ("OW", "UW")
            | ("UH", "UW")
    )
}

/// Count how many trailing phonemes two slices share identically from the end.
fn shared_suffix_len(a: &[String], b: &[String]) -> usize {
    a.iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
}

/// Detect rich multi-syllable feminine slant rhymes where stressed vowels differ:
/// - Quality 0: Exact 3+ phoneme feminine tail (`doesn't` [AH Z AH N T] <-> `wasn't` / `isn't` /
///   `pleasant` / `present`; `mixing` [IH K S IH NG] <-> `flexing` / `texting`).
/// - Quality 1: Shared 3+ phoneme dactylic unstressed suffix containing at least 2 vowel phonemes
///   (`musical` [... IH K AH L] <-> `physical` / `lyrical` / `magical` / `miracle`;
///   `visually` [... W AH L IY] <-> `usually` / `actually` / `virtually` / `casually`).
///
/// Never matches short 2-syllable endings like `-ing` or `-y` across unrelated stressed vowels.
fn rich_feminine_slant_quality(
    target: &PhoneticSignature,
    candidate: &PhoneticSignature,
) -> Option<(u8, usize)> {
    let (Some(ta), Some(tb)) = (&target.primary, &candidate.primary) else {
        return None;
    };
    if !ta.is_feminine || !tb.is_feminine {
        return None;
    }
    if ta.rest == tb.rest && ta.rest.len() >= 3 {
        return Some((0, ta.rest.len()));
    }
    let shared = shared_suffix_len(&ta.rest, &tb.rest);
    if shared >= 3 {
        let suffix = &ta.rest[ta.rest.len() - shared..];
        let vowel_count = suffix.iter().filter(|p| is_vowel_base(p)).count();
        if vowel_count >= 2 {
            return Some((1, shared));
        }
    }
    None
}

/// Gate slant rhyme suggestions (same coda consonants, different vowel) so only
/// genuinely plausible slant rhymes pass:
/// - Either the stressed vowels are phonetically close (`been`/`seen`, `line`/`rain`), OR
/// - Both share a substantial multi-consonant coda cluster (2+ consonants, e.g. `heart`/`hurt`, `fast`/`first`), OR
/// - Both form a rich multi-syllable feminine slant rhyme (`doesn't`/`wasn't`, `musical`/`lyrical`, `visually`/`usually`).
fn is_good_slant_suggestion(target: &PhoneticSignature, candidate: &PhoneticSignature) -> bool {
    if rich_feminine_slant_quality(target, candidate).is_some() {
        return true;
    }
    let pairs = [
        (&target.primary, &candidate.primary),
        (&target.final_stressed, &candidate.final_stressed),
    ];
    let check_pair = |ta: &RhymeTail, tb: &RhymeTail| -> bool {
        if ta.is_feminine != tb.is_feminine {
            return false;
        }
        if ta.coda != tb.coda || ta.coda.is_empty() {
            return false;
        }
        if vowels_are_close(&ta.vowel, &tb.vowel) {
            return true;
        }
        ta.coda.len() >= 2 && !ta.is_feminine
    };
    for (ta, tb) in pairs {
        let (Some(ta), Some(tb)) = (ta, tb) else {
            continue;
        };
        if check_pair(ta, tb) {
            return true;
        }
        let ca = collapse_pre_liquid_schwa(ta);
        let cb = collapse_pre_liquid_schwa(tb);
        if (ca.is_some() || cb.is_some())
            && check_pair(ca.as_ref().unwrap_or(ta), cb.as_ref().unwrap_or(tb))
        {
            return true;
        }
    }
    false
}

/// Determine whether two resolved words currently count as rhyming under the active
/// engine rules and user [`RhymeOverrides`].
pub fn classify_active_rhyme_pair(
    engine: &Phonetik,
    word_a: &str,
    resolved_a: &ResolvedWord,
    word_b: &str,
    resolved_b: &ResolvedWord,
    overrides: &RhymeOverrides,
    include_slant: bool,
) -> Option<RhymeStrength> {
    if word_a == word_b || overrides.is_blocked(word_a, word_b) || overrides.is_blocked(word_b, word_a) {
        return None;
    }
    if let Some(kind) = overrides.custom_rhyme_kind(word_a, word_b) {
        return Some(match kind {
            CustomRhymeKind::Perfect => RhymeStrength::Perfect,
            CustomRhymeKind::Near | CustomRhymeKind::Slant => RhymeStrength::Slant,
        });
    }

    let sig_a = resolved_a.phonemes.as_deref().map(extract_signature);
    let sig_b = resolved_b.phonemes.as_deref().map(extract_signature);

    let perfect_by_sig = matches!((&sig_a, &sig_b), (Some(sa), Some(sb)) if is_perfect_rhyme(sa, sb));
    let perfect_by_variant = is_stress_compatible_variant_perfect(
        engine,
        &resolved_a.lookup_key,
        sig_a.as_ref(),
        &resolved_b.lookup_key,
        sig_b.as_ref(),
    );
    if perfect_by_sig || perfect_by_variant {
        return Some(RhymeStrength::Perfect);
    }

    if include_slant {
        if overrides.boost_of(word_a, word_b) > 0 || overrides.boost_of(word_b, word_a) > 0 {
            return Some(RhymeStrength::Slant);
        }
        if let (Some(sa), Some(sb)) = (&sig_a, &sig_b)
            && (is_strong_slant_rhyme(sa, sb)
                || is_feminine_assonance_rhyme(sa, sb)
                || is_good_slant_suggestion(sa, sb))
        {
            return Some(RhymeStrength::Slant);
        }
    }

    None
}

/// Automatically classify the best phonetic rhyme category (`Perfect`, `Near`, or `Slant`)
/// on the fly when a user manually adds a pair as rhyming.
pub fn estimate_custom_rhyme_kind(
    engine: &Phonetik,
    resolved_a: &ResolvedWord,
    resolved_b: &ResolvedWord,
) -> CustomRhymeKind {
    let sig_a = resolved_a.phonemes.as_deref().map(extract_signature);
    let sig_b = resolved_b.phonemes.as_deref().map(extract_signature);

    if matches!((&sig_a, &sig_b), (Some(sa), Some(sb)) if is_perfect_rhyme(sa, sb))
        || is_stress_compatible_variant_perfect(
            engine,
            &resolved_a.lookup_key,
            sig_a.as_ref(),
            &resolved_b.lookup_key,
            sig_b.as_ref(),
        )
    {
        return CustomRhymeKind::Perfect;
    }

    if let (Some(sa), Some(sb)) = (&sig_a, &sig_b) {
        // Strong near rhyme (same vowel + close coda) OR assonant same stressed vowel
        // (e.g. `light` [AY T] / `life` [AY F], `down` [AW N] / `crowd` [AW D]).
        let same_stressed_vowel = [
            (&sa.primary, &sb.primary),
            (&sa.final_stressed, &sb.final_stressed),
            (&sa.primary, &sb.final_stressed),
            (&sa.final_stressed, &sb.primary),
        ]
        .iter()
        .any(|(ta, tb)| matches!((ta, tb), (Some(a), Some(b)) if a.vowel == b.vowel));

        if is_strong_slant_rhyme(sa, sb) || same_stressed_vowel {
            return CustomRhymeKind::Near;
        }
    }

    CustomRhymeKind::Slant
}

/// Produce ranked rhyme suggestions (best -> worst) for a target word.
///
/// Uses [`CommonWordList`] (frequency-ranked real English words) to filter out obscure
/// CMUdict surnames, acronyms, and nonsense entries while sorting natural English words
/// first. Applies strict phonetic filtering to both near and slant rhymes, and respects
/// persistent user [`RhymeOverrides`] (boosts, demotions, per-word removals, global blocks).
#[allow(clippy::too_many_arguments)]
pub(crate) fn suggest_rhymes(
    engine: &Phonetik,
    common_words: &CommonWordList,
    tail_bridges: &HashMap<String, String>,
    feminine_vocab: &[FeminineVocabEntry],
    overrides: &RhymeOverrides,
    target_phonemes: Option<&[String]>,
    lookup_key: &str,
    original_normalized: &str,
    include_slant: bool,
    expanded_vocab: bool,
    limit: usize,
) -> Vec<RhymeSuggestion> {
    let mut results: Vec<(RhymeSuggestion, u8, u32)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(original_normalized.to_string());
    if lookup_key == original_normalized {
        seen.insert(lookup_key.to_string());
    }

    let target_sig = target_phonemes.map(extract_signature);

    // Collect query keys to ask `phonetik` for rhymes:
    // 1. Primary `lookup_key` (the word itself or its resolved prefix stem).
    // 2. If the target has a compound final tail (e.g. `rewind` -> `AY N D` where CMUdict
    //    marked `AY0` so `phonetik.perfect_rhymes("rewind")` returns empty!), bridge through
    //    a common word sharing that exact tail (e.g. `"find"` -> yields find/mind/kind/blind/...!).
    // 3. If the target has a pre-liquid schwa tail (`cruel` `UW AH L` <-> `tool` `UW L`,
    //    `trial` <-> `mile`, `royal` <-> `oil`, `towel` <-> `owl`), ALSO bridge the counterpart tail!
    let mut query_keys: Vec<String> = vec![lookup_key.to_string()];
    if let Some(sig) = &target_sig
        && let Some(tail) = sig.final_stressed.as_ref().or(sig.primary.as_ref())
    {
        let raw_key = tail.key();
        if let Some(bridge) = tail_bridges.get(&raw_key)
            && !query_keys.contains(bridge)
            && engine.perfect_rhymes(lookup_key).len() < 4
        {
            query_keys.push(bridge.clone());
        }
        if let Some(alt_key) = alternate_pre_liquid_key(tail)
            && let Some(bridge) = tail_bridges.get(&alt_key)
            && !query_keys.contains(bridge)
        {
            query_keys.push(bridge.clone());
        }
    }

    let is_clean_spelling = |lower: &str| -> bool {
        lower.len() >= 2
            && lower
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '\'' || c == '-')
            && lower
                .chars()
                .any(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'))
    };

    #[derive(Clone, Copy)]
    enum PhoneticFilter {
        StressPerfect,
        StrongNear,
        GoodSlant,
    }

    // Collect, filter against real-English frequency list + user blocks, and sort by frequency rank.
    let collect_tier = |raw: Vec<phonetik::RhymeMatch>,
                        max_rank: u32,
                        filter: PhoneticFilter,
                        allow_rare_fallback: bool,
                        max_out: usize,
                        seen: &mut HashSet<String>|
     -> Vec<(String, usize, u32)> {
        let mut common: Vec<(String, usize, u32)> = Vec::new();
        let mut fallback: Vec<(String, usize, u32)> = Vec::new();

        for m in raw {
            let lower = m.word.to_ascii_lowercase();
            if seen.contains(&lower)
                || !is_clean_spelling(&lower)
                || overrides.is_blocked(original_normalized, &lower)
            {
                continue;
            }
            let boost = overrides.boost_of(original_normalized, &lower);

            // User-boosted words bypass strict phonetic/rank gates so promoted rhymes stay visible!
            if boost <= 0
                && let Some(tsig) = &target_sig
            {
                let csig = extract_signature(&m.phonemes);
                match filter {
                    PhoneticFilter::StressPerfect => {
                        if !is_perfect_rhyme(tsig, &csig)
                            && !is_stress_compatible_variant_perfect(
                                engine,
                                lookup_key,
                                Some(tsig),
                                &lower,
                                Some(&csig),
                            )
                        {
                            continue;
                        }
                    }
                    PhoneticFilter::StrongNear => {
                        if !is_strong_slant_rhyme(tsig, &csig)
                            && !is_feminine_assonance_rhyme(tsig, &csig)
                        {
                            continue;
                        }
                    }
                    PhoneticFilter::GoodSlant => {
                        if !is_good_slant_suggestion(tsig, &csig) {
                            continue;
                        }
                    }
                }
            }

            if let Some(rank) = common_words.rank_with_mode(&lower, expanded_vocab) {
                if rank <= max_rank
                    || boost > 0
                    || (expanded_vocab && matches!(filter, PhoneticFilter::StressPerfect))
                {
                    common.push((lower, m.syllables.max(1), rank));
                }
            } else if boost > 0 {
                common.push((lower, m.syllables.max(1), u32::MAX - 1));
            } else if allow_rare_fallback
                && matches!(filter, PhoneticFilter::StressPerfect)
                && lower.len() >= 4
            {
                fallback.push((lower, m.syllables.max(1), u32::MAX));
            }
        }

        // Most natural/common English words first (boosted words always preserved).
        common.sort_by(|a, b| {
            let ba = overrides.boost_of(original_normalized, &a.0);
            let bb = overrides.boost_of(original_normalized, &b.0);
            bb.cmp(&ba)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut picked = Vec::new();
        for item in common {
            if picked.len() >= max_out {
                break;
            }
            if seen.insert(item.0.clone()) {
                picked.push(item);
            }
        }

        // Only if a rare target word has fewer than 5 common perfect rhymes, pad with a few clean
        // longer dictionary entries so the user still gets suggestions.
        if allow_rare_fallback && picked.len() < 5 && !fallback.is_empty() {
            fallback.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            for item in fallback {
                if picked.len() >= 5 || picked.len() >= max_out {
                    break;
                }
                if seen.insert(item.0.clone()) {
                    picked.push(item);
                }
            }
        }

        picked
    };

    // 1. Perfect rhymes (tier 0) — ranked by real English frequency!
    // Gather from primary key plus any compound/pre-liquid bridge keys (and include the bridge word itself!).
    let perfect_cap = if include_slant {
        (limit * 2 / 3).max(40)
    } else {
        limit
    };
    let mut perfect_raw = Vec::new();
    for qk in &query_keys {
        if qk != original_normalized
            && let Some(info) = engine.lookup(qk)
        {
            perfect_raw.push(phonetik::RhymeMatch {
                word: info.word,
                phonemes: info.phonemes,
                syllables: info.syllable_count,
                rhyme_type: RhymeType::Perfect,
                confidence: 1.0,
            });
        }
        perfect_raw.extend(engine.perfect_rhymes(qk));
    }
    for (word, syllables, rank) in collect_tier(
        perfect_raw,
        u32::MAX,
        PhoneticFilter::StressPerfect,
        true,
        perfect_cap,
        &mut seen,
    ) {
        let user_boost = overrides.boost_of(original_normalized, &word);
        results.push((
            RhymeSuggestion {
                word,
                syllables,
                strength: RhymeStrength::Perfect,
                kind_label: "perfect",
                user_boost,
            },
            0,
            rank,
        ));
    }

    if include_slant && results.len() < limit {
        // 2. Near rhymes (tier 1: same stressed vowel + phonetically close coda).
        let near_budget = (limit - results.len()).min(36);
        let mut near_raw = Vec::new();
        for qk in &query_keys {
            near_raw.extend(engine.near_rhymes(qk, 2500));
        }
        for (word, syllables, rank) in collect_tier(
            near_raw,
            22_000,
            PhoneticFilter::StrongNear,
            false,
            near_budget,
            &mut seen,
        ) {
            let user_boost = overrides.boost_of(original_normalized, &word);
            results.push((
                RhymeSuggestion {
                    word,
                    syllables,
                    strength: RhymeStrength::Slant,
                    kind_label: "near",
                    user_boost,
                },
                1,
                rank,
            ));
        }

        // 3. Slant rhymes (tier 2: same coda + close vowel or heavy consonant cluster).
        if results.len() < limit {
            let slant_budget = (limit - results.len()).min(24);
            let mut slant_raw = Vec::new();
            for qk in &query_keys {
                slant_raw.extend(engine.slant_rhymes(qk, 2500));
            }
            for (word, syllables, rank) in collect_tier(
                slant_raw,
                12_000,
                PhoneticFilter::GoodSlant,
                false,
                slant_budget,
                &mut seen,
            ) {
                let user_boost = overrides.boost_of(original_normalized, &word);
                results.push((
                    RhymeSuggestion {
                        word,
                        syllables,
                        strength: RhymeStrength::Slant,
                        kind_label: "slant",
                        user_boost,
                    },
                    2,
                    rank,
                ));
            }
        }

        // 3b. Feminine & polysyllabic vocabulary scan: `phonetik`'s internal rhyme index is tuned
        // mainly for masculine endings and returns 0–3 matches for multi-syllable words like
        // `visually`, `musical`, `mixing`, `doesn't`, `orange`, `silver`, `purple`. Scan our
        // frequency-ranked common feminine vocabulary directly to surface natural songwriting
        // near rhymes (ranked by phonetic distance first!) and rich multisyllabic slant rhymes.
        if let Some(tsig) = &target_sig
            && tsig.primary.as_ref().is_some_and(|t| t.is_feminine)
            && results.len() < limit
        {
            let target_tail = tsig.primary.as_ref().unwrap();
            let target_syls = target_phonemes
                .map(|ph| ph.iter().filter(|p| is_vowel_phoneme(p)).count().max(1))
                .unwrap_or(2);

            let mut fem_near: Vec<(&FeminineVocabEntry, u32)> = Vec::new();
            let mut fem_slant: Vec<(&FeminineVocabEntry, u32)> = Vec::new();

            for entry in feminine_vocab {
                if seen.contains(&entry.word)
                    || overrides.is_blocked(original_normalized, &entry.word)
                {
                    continue;
                }
                if is_strong_slant_rhyme(tsig, &entry.sig)
                    || is_feminine_assonance_rhyme(tsig, &entry.sig)
                {
                    let dist = entry
                        .sig
                        .primary
                        .as_ref()
                        .map(|ct| slice_edit_distance(&target_tail.rest, &ct.rest).min(8) as u32)
                        .unwrap_or(6);
                    let syl_diff = entry.syllables.abs_diff(target_syls).min(4) as u32;
                    let sort_key = dist * 200_000 + syl_diff * 40_000 + entry.rank;
                    fem_near.push((entry, sort_key));
                } else if let Some((qual, shared)) = rich_feminine_slant_quality(tsig, &entry.sig) {
                    let syl_diff = entry.syllables.abs_diff(target_syls).min(4) as u32;
                    let suffix_bonus = 10u32.saturating_sub(shared.min(10) as u32);
                    let sort_key = (qual as u32) * 1_000_000
                        + suffix_bonus * 100_000
                        + syl_diff * 25_000
                        + entry.rank;
                    fem_slant.push((entry, sort_key));
                }
            }

            fem_near.sort_by_key(|(_, k)| *k);
            let remaining = limit.saturating_sub(results.len());
            let near_cap = if fem_slant.is_empty() {
                remaining.min(36)
            } else {
                // Leave room for high-quality feminine slant rhymes (`physical`/`magical` for
                // `musical`, `usually`/`actually` for `visually`, `wasn't`/`pleasant` for `doesn't`).
                (remaining * 2 / 3).max(12).min(remaining).min(36)
            };
            for (entry, sort_key) in fem_near.into_iter().take(near_cap) {
                if seen.insert(entry.word.clone()) {
                    let user_boost = overrides.boost_of(original_normalized, &entry.word);
                    results.push((
                        RhymeSuggestion {
                            word: entry.word.clone(),
                            syllables: entry.syllables,
                            strength: RhymeStrength::Slant,
                            kind_label: "near",
                            user_boost,
                        },
                        1,
                        50_000 + sort_key,
                    ));
                }
            }

            if results.len() < limit {
                fem_slant.sort_by_key(|(_, k)| *k);
                let slant_cap = (limit - results.len()).min(32);
                for (entry, sort_key) in fem_slant.into_iter().take(slant_cap) {
                    if seen.insert(entry.word.clone()) {
                        let user_boost = overrides.boost_of(original_normalized, &entry.word);
                        results.push((
                            RhymeSuggestion {
                                word: entry.word.clone(),
                                syllables: entry.syllables,
                                strength: RhymeStrength::Slant,
                                kind_label: "slant",
                                user_boost,
                            },
                            2,
                            50_000 + sort_key,
                        ));
                    }
                }
            }
        }
    }

    // 4. Inject any user-added custom rhymes for this target that weren't already in `phonetik`'s
    // candidate lists (e.g. creative slant pairs, assonance, or OOV slang words).
    for (custom_word, kind) in overrides.custom_rhymes_for(original_normalized) {
        if !seen.insert(custom_word.clone()) {
            continue;
        }
        let resolved = resolve_word(engine, &custom_word);
        let (strength, tier) = match kind {
            CustomRhymeKind::Perfect => (RhymeStrength::Perfect, 0u8),
            CustomRhymeKind::Near => (RhymeStrength::Slant, 1u8),
            CustomRhymeKind::Slant => (RhymeStrength::Slant, 2u8),
        };
        let rank = common_words.rank(&custom_word).unwrap_or(u32::MAX - 1);
        let user_boost = overrides.boost_of(original_normalized, &custom_word).max(1);
        results.push((
            RhymeSuggestion {
                word: custom_word,
                syllables: resolved.syllables,
                strength,
                kind_label: kind.label(),
                user_boost,
            },
            tier,
            rank,
        ));
    }

    // Final unified ordering respecting persistent user ranking:
    //   1. Boosted (`user_boost > 0`): highest boost first, then rhyme tier, then frequency.
    //   2. Default (`user_boost == 0`): Perfect -> Near -> Slant, then frequency.
    //   3. Demoted (`user_boost < 0`): least demoted first, then rhyme tier, then frequency.
    results.sort_by(|(sa, ta, ra), (sb, tb, rb)| {
        let bucket = |b: i32| -> u8 {
            if b > 0 {
                0
            } else if b == 0 {
                1
            } else {
                2
            }
        };
        bucket(sa.user_boost)
            .cmp(&bucket(sb.user_boost))
            .then_with(|| sb.user_boost.cmp(&sa.user_boost))
            .then_with(|| ta.cmp(tb))
            .then_with(|| ra.cmp(rb))
            .then_with(|| sa.word.cmp(&sb.word))
    });

    results
        .into_iter()
        .take(limit)
        .map(|(s, _, _)| s)
        .collect()
}
