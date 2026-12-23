use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OverrideStats {
    pub word_entries: usize,
    pub custom_pairs: usize,
    pub blocked_entries: usize,
}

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

    fn backup_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("io", "syllarhyme", "SyllaRhyme")?;
        Some(dirs.config_dir().join("rhyme_overrides.backup.json"))
    }

    pub fn has_backup() -> bool {
        Self::backup_path().is_some_and(|p| p.exists())
    }

    pub fn backup_current(&self) -> bool {
        let Some(path) = Self::backup_path() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        serde_json::to_string_pretty(self)
            .ok()
            .and_then(|json| fs::write(path, json).ok())
            .is_some()
    }

    pub fn restore_backup(&mut self) -> Result<OverrideStats, String> {
        let path = Self::backup_path().ok_or_else(|| "No config directory available".to_string())?;
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Could not read backup file: {e}"))?;
        let restored: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("Backup file is not valid JSON: {e}"))?;
        *self = restored;
        self.save();
        Ok(self.stats())
    }

    pub fn export_to_path(&self, path: &Path) -> Result<OverrideStats, String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Serialization failed: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Write failed: {e}"))?;
        Ok(self.stats())
    }

    pub fn import_from_path(
        &mut self,
        path: &Path,
        mode: ImportMode,
    ) -> Result<OverrideStats, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("Read failed: {e}"))?;
        let incoming: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid SyllaRhyme overrides JSON: {e}"))?;

        self.backup_current();

        match mode {
            ImportMode::Replace => {
                *self = incoming;
            }
            ImportMode::Merge => {
                for word in incoming.global_blocked {
                    self.block_globally(&word);
                }
                for (target, inc_word) in incoming.per_word {
                    let entry = self.per_word.entry(target).or_default();
                    for blocked in inc_word.blocked {
                        entry.custom_rhymes.remove(&blocked);
                        entry.boosts.remove(&blocked);
                        entry.blocked.insert(blocked);
                    }
                    for (word, kind) in inc_word.custom_rhymes {
                        entry.blocked.remove(&word);
                        entry.custom_rhymes.insert(word, kind);
                    }
                    for (word, boost) in inc_word.boosts {
                        if !entry.blocked.contains(&word) {
                            entry.boosts.insert(word, boost.clamp(-10, 10));
                        }
                    }
                }
            }
        }

        self.save();
        Ok(self.stats())
    }

    pub fn reset_all(&mut self) {
        self.backup_current();
        self.global_blocked.clear();
        self.per_word.clear();
        self.save();
    }

    pub fn stats(&self) -> OverrideStats {
        let custom_pairs: usize = self
            .per_word
            .values()
            .map(|w| w.custom_rhymes.len())
            .sum();
        let blocked_entries: usize = self.global_blocked.len()
            + self.per_word.values().map(|w| w.blocked.len()).sum::<usize>();
        OverrideStats {
            word_entries: self.per_word.len(),
            custom_pairs,
            blocked_entries,
        }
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
