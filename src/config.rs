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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RhymeProfile {
    /// Original word-only rhyming engine (individual word rhymes).
    ClassicWord,
    /// Multi-word phrase & mosaic cadence engine.
    PhraseMosaic,
}

impl RhymeProfile {
    pub const ALL: [Self; 2] = [Self::PhraseMosaic, Self::ClassicWord];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClassicWord => "Classic (Word)",
            Self::PhraseMosaic => "Phrase + Mosaic",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::ClassicWord => "Classic",
            Self::PhraseMosaic => "Phrase",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::ClassicWord => "Individual word rhymes only",
            Self::PhraseMosaic => "Multi-word phrase & mosaic rhymes",
        }
    }

    pub fn uses_phrases(self) -> bool {
        matches!(self, Self::PhraseMosaic)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditorFontFamily {
    SansSerif,
    Monospace,
    SystemSerif,
    SystemSans,
    SystemMono,
}

impl EditorFontFamily {
    pub const ALL: [Self; 5] = [
        Self::SansSerif,
        Self::Monospace,
        Self::SystemSerif,
        Self::SystemSans,
        Self::SystemMono,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SansSerif => "Sans-Serif (Built-in)",
            Self::Monospace => "Monospace (Built-in)",
            Self::SystemSerif => "Serif (Literary)",
            Self::SystemSans => "System Sans",
            Self::SystemMono => "System Monospace",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub font_family: EditorFontFamily,
    pub font_size: f32,
    pub scroll_speed: f32,
    pub show_line_syllables: bool,
    pub word_syllable_mode: WordSyllableMode,
    pub rhyme_scope: RhymeScope,
    pub include_slant_rhymes: bool,
    pub highlight_same_word_rhymes: bool,
    pub expanded_dictionary: bool,
    pub rhyme_profile: RhymeProfile,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            font_family: EditorFontFamily::SansSerif,
            font_size: 20.0,
            scroll_speed: 1.0,
            show_line_syllables: true,
            word_syllable_mode: WordSyllableMode::Inline,
            rhyme_scope: RhymeScope::Stanza,
            include_slant_rhymes: true,
            highlight_same_word_rhymes: false,
            expanded_dictionary: false,
            rhyme_profile: RhymeProfile::PhraseMosaic,
        }
    }
}

impl AppConfig {
    pub const MIN_FONT_SIZE: f32 = 13.0;
    pub const MAX_FONT_SIZE: f32 = 34.0;
    pub const DEFAULT_FONT_SIZE: f32 = 20.0;
    pub const MIN_SCROLL_SPEED: f32 = 0.25;
    pub const MAX_SCROLL_SPEED: f32 = 4.0;
    pub const DEFAULT_SCROLL_SPEED: f32 = 1.0;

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
        // Seamlessly migrate legacy `"ExpandedLiterary"` profile to `PhraseMosaic` + `expanded_dictionary: true`.
        let mut cfg: Self = if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&contents) {
            if let Some(obj) = val.as_object_mut()
                && obj.get("rhyme_profile").and_then(|v| v.as_str()) == Some("ExpandedLiterary")
            {
                obj.insert(
                    "rhyme_profile".to_string(),
                    serde_json::Value::String("PhraseMosaic".to_string()),
                );
                obj.entry("expanded_dictionary".to_string())
                    .or_insert(serde_json::Value::Bool(true));
            }
            serde_json::from_value(val).unwrap_or_default()
        } else {
            Self::default()
        };
        cfg.font_size = cfg
            .font_size
            .clamp(Self::MIN_FONT_SIZE, Self::MAX_FONT_SIZE);
        cfg.scroll_speed = cfg
            .scroll_speed
            .clamp(Self::MIN_SCROLL_SPEED, Self::MAX_SCROLL_SPEED);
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
