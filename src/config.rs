use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::phonetics::rhymes::RhymeScope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Auto",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordSyllableMode {
    Inline,
    Hover,
    Off,
}

impl WordSyllableMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Inline => Self::Hover,
            Self::Hover => Self::Off,
            Self::Off => Self::Inline,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Inline => "Inline",
            Self::Hover => "Hover",
            Self::Off => "Off",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub font_size: f32,
    pub show_line_syllables: bool,
    pub word_syllable_mode: WordSyllableMode,
    pub rhyme_scope: RhymeScope,
    pub include_slant_rhymes: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            font_size: 20.0,
            show_line_syllables: true,
            word_syllable_mode: WordSyllableMode::Inline,
            rhyme_scope: RhymeScope::Stanza,
            include_slant_rhymes: true,
        }
    }
}

impl AppConfig {
    pub const MIN_FONT_SIZE: f32 = 13.0;
    pub const MAX_FONT_SIZE: f32 = 34.0;
    pub const DEFAULT_FONT_SIZE: f32 = 20.0;

    fn config_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("io", "syllarhyme", "SyllaRhyme")?;
        Some(dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&contents).unwrap_or_default();
        cfg.font_size = cfg
            .font_size
            .clamp(Self::MIN_FONT_SIZE, Self::MAX_FONT_SIZE);
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
