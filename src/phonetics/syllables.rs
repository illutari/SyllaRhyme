use phonetik::{Phonetik, WordInfo};

/// Result of resolving a word's phonetic and syllable data.
#[derive(Debug, Clone)]
pub struct ResolvedWord {
    pub syllables: usize,
    pub estimated: bool,
    pub phonemes: Option<Vec<String>>,
    pub stress_display: Option<String>,
    /// Dictionary key that matched (e.g. "dripping" for "drippin'").
    pub lookup_key: String,
}

/// Resolve a normalized word against `phonetik` (CMUdict), handling colloquial
/// contractions (`drippin'` -> `dripping`), possessives (`night's`), hyphenated
/// compounds (`mid-air`), and falling back to an English syllable heuristic.
pub fn resolve_word(engine: &Phonetik, normalized: &str) -> ResolvedWord {
    if let Some(info) = engine.lookup(normalized) {
        return from_word_info(info, normalized.to_string());
    }

    // Colloquial dropped-g form: "drippin'" or "drippin" -> "dripping"
    if let Some(stem) = normalized.strip_suffix("in'") {
        let candidate = format!("{stem}ing");
        if let Some(info) = engine.lookup(&candidate) {
            return from_word_info(info, candidate);
        }
    }
    if let Some(stem) = normalized.strip_suffix("in")
        && stem.len() >= 2 {
            let candidate = format!("{stem}ing");
            if let Some(info) = engine.lookup(&candidate) {
                return from_word_info(info, candidate);
            }
        }

    // Possessive / plural "'s": try base word + heuristic adjustment.
    if let Some(base) = normalized.strip_suffix("'s")
        && let Some(info) = engine.lookup(base) {
            let extra = ends_with_sibilant(&info.phonemes);
            let mut phonemes = info.phonemes;
            if extra {
                phonemes.push("IH0".to_string());
                phonemes.push("Z".to_string());
            } else {
                phonemes.push("Z".to_string());
            }
            return ResolvedWord {
                syllables: info.syllable_count + usize::from(extra),
                estimated: false,
                phonemes: Some(phonemes),
                stress_display: Some(info.stress_display),
                lookup_key: base.to_string(),
            };
        }

    // Strip internal apostrophe (e.g. "rock'n'roll" or uncommon contractions)
    if normalized.contains('\'') {
        let stripped = normalized.replace('\'', "");
        if let Some(info) = engine.lookup(&stripped) {
            return from_word_info(info, stripped);
        }
    }

    // Hyphenated compound word: sum syllables of components and keep last component's phonemes
    if normalized.contains('-') {
        let parts: Vec<&str> = normalized.split('-').filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            let mut total_syllables = 0usize;
            let mut any_estimated = false;
            let mut last_phonemes = None;
            let mut last_key = normalized.to_string();
            for part in &parts {
                let resolved = resolve_word(engine, part);
                total_syllables += resolved.syllables;
                any_estimated |= resolved.estimated;
                if resolved.phonemes.is_some() {
                    last_phonemes = resolved.phonemes;
                    last_key = resolved.lookup_key;
                }
            }
            return ResolvedWord {
                syllables: total_syllables.max(1),
                estimated: any_estimated,
                phonemes: last_phonemes,
                stress_display: None,
                lookup_key: last_key,
            };
        }
    }

    // Productive English prefixes (e.g. "reload", "retold", "unseen", "outlast", "overthink")
    // that CMUdict occasionally omits: resolve the stem and prepend prefix phonemes + syllables.
    const PREFIXES: &[(&str, usize, &[&str])] = &[
        ("over", 2, &["OW1", "V", "ER0"]),
        ("under", 2, &["AH1", "N", "D", "ER0"]),
        ("out", 1, &["AW1", "T"]),
        ("pre", 1, &["P", "R", "IY0"]),
        ("dis", 1, &["D", "IH0", "S"]),
        ("mis", 1, &["M", "IH0", "S"]),
        ("non", 1, &["N", "AA0", "N"]),
        ("re", 1, &["R", "IY0"]),
        ("un", 1, &["AH0", "N"]),
    ];
    for &(prefix, pre_syls, pre_phones) in PREFIXES {
        if let Some(stem) = normalized.strip_prefix(prefix)
            && stem.len() >= 3
            && let Some(info) = engine.lookup(stem)
        {
            let mut phonemes: Vec<String> = pre_phones.iter().map(|s| (*s).to_string()).collect();
            phonemes.extend(info.phonemes);
            return ResolvedWord {
                syllables: pre_syls + info.syllable_count.max(1),
                estimated: false,
                phonemes: Some(phonemes),
                stress_display: None,
                // Use the resolved stem as `lookup_key` so `phonetik` rhyme queries work too!
                lookup_key: stem.to_string(),
            };
        }
    }

    // Fallback: English heuristic syllable estimator.
    ResolvedWord {
        syllables: count_syllables_heuristic(normalized),
        estimated: true,
        phonemes: None,
        stress_display: None,
        lookup_key: normalized.to_string(),
    }
}

fn from_word_info(info: WordInfo, lookup_key: String) -> ResolvedWord {
    ResolvedWord {
        syllables: info.syllable_count.max(1),
        estimated: false,
        phonemes: Some(info.phonemes),
        stress_display: Some(info.stress_display),
        lookup_key,
    }
}

fn ends_with_sibilant(phonemes: &[String]) -> bool {
    matches!(
        phonemes.last().map(String::as_str),
        Some("S" | "Z" | "SH" | "ZH" | "CH" | "JH")
    )
}

/// Heuristic English syllable counter for out-of-vocabulary words.
pub fn count_syllables_heuristic(word: &str) -> usize {
    let cleaned: String = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    if cleaned.is_empty() {
        return 0;
    }
    if cleaned.len() <= 3 {
        return 1;
    }

    let bytes = cleaned.as_bytes();
    let is_vowel = |b: u8| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y');

    // Count contiguous vowel groups.
    let mut count = 0isize;
    let mut prev_vowel = false;
    for &b in bytes {
        let v = is_vowel(b);
        if v && !prev_vowel {
            count += 1;
        }
        prev_vowel = v;
    }

    // Silent trailing 'e' (unless ending in consonant + "le" like "table", "apple").
    if cleaned.ends_with('e') {
        let ends_consonant_le = cleaned.ends_with("le")
            && bytes.len() >= 3
            && !is_vowel(bytes[bytes.len() - 3]);
        if !ends_consonant_le && !cleaned.ends_with("ee") && !cleaned.ends_with("ye") {
            count -= 1;
        }
    }

    // Silent "-ed" unless preceded by 't' or 'd'.
    if cleaned.ends_with("ed") && bytes.len() >= 3 {
        let before = bytes[bytes.len() - 3];
        if before != b't' && before != b'd' && !is_vowel(before) {
            count -= 1;
        }
    }

    // Common vowel hiatuses that split into 2 syllables.
    for hiatus in ["ia", "io", "iu", "eo", "ua", "uo", "ii"] {
        if cleaned.contains(hiatus) {
            count += 1;
        }
    }

    count.max(1) as usize
}
