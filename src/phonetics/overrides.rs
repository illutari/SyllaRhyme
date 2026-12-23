use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Classification stored for a user-added custom rhyme pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomRhymeKind {
    Perfect,
    Near,
    Slant,
}

impl CustomRhymeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Perfect => "perfect",
            Self::Near => "near",
            Self::Slant => "slant",
        }
    }
}

/// Per-target-word custom rhyme ranking, additions, and removal overrides.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WordOverrides {
    /// Positive = ranked higher (promoted), negative = ranked lower (demoted).
    pub boosts: HashMap<String, i32>,
    /// Candidate words removed specifically for this target word.
    pub blocked: HashSet<String>,
    /// User-added custom rhymes for this target word with their detected/chosen kind.
    pub custom_rhymes: HashMap<String, CustomRhymeKind>,
}

/// Persistent user preferences for custom rhyme rankings, additions, and blocked words.
/// Saved to `rhyme_overrides.json` alongside `config.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RhymeOverrides {
    /// Words hidden globally across all target rhyme lists (e.g. unwanted dictionary words).
    pub global_blocked: HashSet<String>,
    /// Per-target-word overrides keyed by normalized lowercase target word.
    pub per_word: HashMap<String, WordOverrides>,
}

impl RhymeOverrides {
    fn overrides_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("io", "syllarhyme", "SyllaRhyme")?;
        Some(dirs.config_dir().join("rhyme_overrides.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::overrides_path() else {
            return Self::default();
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&contents).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::overrides_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn is_blocked(&self, target: &str, candidate: &str) -> bool {
        if self.global_blocked.contains(candidate) {
            return true;
        }
        self.per_word
            .get(target)
            .is_some_and(|w| w.blocked.contains(candidate))
    }

    pub fn boost_of(&self, target: &str, candidate: &str) -> i32 {
        self.per_word
            .get(target)
            .and_then(|w| w.boosts.get(candidate))
            .copied()
            .unwrap_or(0)
    }

    pub fn custom_rhyme_kind(&self, word_a: &str, word_b: &str) -> Option<CustomRhymeKind> {
        if self.is_blocked(word_a, word_b) || self.is_blocked(word_b, word_a) {
            return None;
        }
        self.per_word
            .get(word_a)
            .and_then(|w| w.custom_rhymes.get(word_b).copied())
            .or_else(|| {
                self.per_word
                    .get(word_b)
                    .and_then(|w| w.custom_rhymes.get(word_a).copied())
            })
    }

    pub fn custom_rhymes_for(&self, target: &str) -> Vec<(String, CustomRhymeKind)> {
        let Some(entry) = self.per_word.get(target) else {
            return Vec::new();
        };
        entry
            .custom_rhymes
            .iter()
            .filter(|(word, _)| !self.is_blocked(target, word))
            .map(|(word, &kind)| (word.clone(), kind))
            .collect()
    }

    /// Add a symmetric custom rhyme relationship between `word_a` and `word_b`, clearing any
    /// previous block between them and gently promoting each in the other's suggestion list.
    pub fn add_custom_rhyme(&mut self, word_a: &str, word_b: &str, kind: CustomRhymeKind) {
        if word_a == word_b {
            return;
        }
        self.global_blocked.remove(word_a);
        self.global_blocked.remove(word_b);

        for (from, to) in [(word_a, word_b), (word_b, word_a)] {
            let entry = self.per_word.entry(from.to_string()).or_default();
            entry.blocked.remove(to);
            entry.custom_rhymes.insert(to.to_string(), kind);
            let current = entry.boosts.get(to).copied().unwrap_or(0);
            if current <= 0 {
                entry.boosts.insert(to.to_string(), 1);
            }
        }
    }

    /// Symmetrically remove `word_b` from `word_a`'s rhymes (and `word_a` from `word_b`'s rhymes).
    pub fn remove_rhyme_pair(&mut self, word_a: &str, word_b: &str) {
        if word_a == word_b {
            return;
        }
        for (from, to) in [(word_a, word_b), (word_b, word_a)] {
            let entry = self.per_word.entry(from.to_string()).or_default();
            entry.custom_rhymes.remove(to);
            entry.boosts.remove(to);
            entry.blocked.insert(to.to_string());
        }
    }

    pub fn adjust_rank(&mut self, target: &str, candidate: &str, delta: i32) -> i32 {
        let entry = self.per_word.entry(target.to_string()).or_default();
        entry.blocked.remove(candidate);
        let current = entry.boosts.get(candidate).copied().unwrap_or(0);
        let next = (current + delta).clamp(-10, 10);
        if next == 0 {
            entry.boosts.remove(candidate);
        } else {
            entry.boosts.insert(candidate.to_string(), next);
        }
        self.prune_empty_target(target);
        next
    }

    pub fn block_for_target(&mut self, target: &str, candidate: &str) {
        let entry = self.per_word.entry(target.to_string()).or_default();
        entry.custom_rhymes.remove(candidate);
        entry.boosts.remove(candidate);
        entry.blocked.insert(candidate.to_string());
    }

    pub fn block_globally(&mut self, candidate: &str) {
        self.global_blocked.insert(candidate.to_string());
        for entry in self.per_word.values_mut() {
            entry.custom_rhymes.remove(candidate);
            entry.boosts.remove(candidate);
        }
    }

    pub fn target_override_count(&self, target: &str) -> usize {
        self.per_word
            .get(target)
            .map(|w| w.boosts.len() + w.blocked.len() + w.custom_rhymes.len())
            .unwrap_or(0)
    }

    pub fn reset_target(&mut self, target: &str) {
        self.per_word.remove(target);
    }

    fn prune_empty_target(&mut self, target: &str) {
        if let Some(w) = self.per_word.get(target)
            && w.boosts.is_empty()
            && w.blocked.is_empty()
            && w.custom_rhymes.is_empty()
        {
            self.per_word.remove(target);
        }
    }
}
