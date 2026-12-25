use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, CentralPanel, CornerRadius, Frame, Key, Modifiers, Rect, Stroke, ViewportCommand, Window,
    text::{CCursor, CCursorRange},
};

use crate::config::{AppConfig, RhymeProfile};
use crate::history::UndoHistory;
use crate::phonetics::overrides::{ImportMode, RhymeOverrides};
use crate::phonetics::tokenizer::{normalize_word, tokenize_document};
use crate::phonetics::{DocumentAnalysis, PhoneticEngine};
use crate::theme::{LoadedEditorFonts, Palette, apply_theme, install_editor_fonts};
use crate::ui::editor::{EditorAction, show_editor};
use crate::ui::modals::{
    show_about_modal, show_documentation_modal, show_release_notes_modal, show_settings_modal,
    show_shortcuts_modal,
};
use crate::ui::popup::{
    ContextMenuAction, InsertMode, PinnedWordRelation, PopupOutcome, RhymePopupState,
    WordContextMenu, fallback_anchor, handle_popup_keyboard, show_rhyme_popup,
    show_word_context_menu,
};
use crate::ui::status_bar::{StatusBarAction, show_status_bar};

const EXAMPLE_POEM: &str = "\
Blood dripping on my face
I got one man down
Now slipping on my pace
I see the light inbound";

#[derive(Debug, Clone)]
struct PinnedTarget {
    raw_word: String,
    normalized: String,
    char_hint: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAction {
    NewFile,
    OpenFile,
    LoadExample,
    CloseApp,
}

pub struct SyllaRhymeApp {
    text: String,
    history: UndoHistory,
    file_path: Option<PathBuf>,
    uses_crlf: bool,
    is_dirty: bool,
    last_window_title: String,

    config: AppConfig,
    loaded_fonts: LoadedEditorFonts,
    overrides: RhymeOverrides,
    engine: PhoneticEngine,
    analysis: DocumentAnalysis,
    analysis_dirty: bool,

    pinned_target: Option<PinnedTarget>,
    last_caret: Option<CCursorRange>,
    last_caret_rect: Option<Rect>,
    last_editor_rect: Option<Rect>,
    last_caret_activity: f64,
    pending_caret: Option<CCursorRange>,
    request_editor_focus: bool,

    rhyme_popup: Option<RhymePopupState>,
    context_menu: Option<WordContextMenu>,

    pending_confirm: Option<PendingAction>,
    unsaved_dialog_focus: usize,
    unsaved_dialog_opened_this_frame: bool,
    reset_modal_profile: Option<RhymeProfile>,
    show_settings: bool,
    show_documentation: bool,
    show_shortcuts: bool,
    show_about: bool,
    show_release_notes: bool,
    allow_close: bool,
    status_toast: Option<(String, Instant)>,

    applied_dark_theme: Option<bool>,
    #[cfg(target_os = "linux")]
    min_frame_time: Duration,
    #[cfg(target_os = "linux")]
    last_frame_end: Option<Instant>,
}

impl SyllaRhymeApp {
    pub fn new(ctx: &egui::Context, initial_file: Option<PathBuf>) -> Self {
        let config = AppConfig::load();
        let loaded_fonts = install_editor_fonts(ctx);
        let overrides = RhymeOverrides::load();
        let mut engine = PhoneticEngine::new();
        let mut text = String::new();
        let mut file_path = None;
        let mut uses_crlf = false;
        let mut status_toast = None;

        if let Some(path) = initial_file {
            match fs::read_to_string(&path) {
                Ok(raw) => {
                    uses_crlf = raw.contains("\r\n");
                    text = raw.replace("\r\n", "\n");
                    file_path = Some(path);
                }
                Err(err) => {
                    // Allow opening a brand-new target path like `syllarhyme new_song.txt`.
                    if err.kind() == std::io::ErrorKind::NotFound {
                        file_path = Some(path);
                    } else {
                        status_toast = Some((
                            format!("Could not read file: {err}"),
                            Instant::now() + Duration::from_secs(4),
                        ));
                    }
                }
            }
        }

        let analysis = engine.analyze_document(
            &text,
            &overrides,
            config.rhyme_scope,
            config.include_slant_rhymes,
            config.highlight_same_word_rhymes,
            config.rhyme_profile,
        );

        let history = UndoHistory::new(text.clone(), 0);

        Self {
            text,
            history,
            file_path,
            uses_crlf,
            is_dirty: false,
            last_window_title: String::new(),
            config,
            loaded_fonts,
            overrides,
            engine,
            analysis,
            analysis_dirty: false,
            pinned_target: None,
            last_caret: None,
            last_caret_rect: None,
            last_editor_rect: None,
            last_caret_activity: 0.0,
            pending_caret: None,
            request_editor_focus: true,
            rhyme_popup: None,
            context_menu: None,
            pending_confirm: None,
            unsaved_dialog_focus: 0,
            unsaved_dialog_opened_this_frame: false,
            reset_modal_profile: None,
            show_settings: false,
            show_documentation: false,
            show_shortcuts: false,
            show_about: false,
            show_release_notes: false,
            allow_close: false,
            status_toast,
            applied_dark_theme: None,
            #[cfg(target_os = "linux")]
            min_frame_time: detect_linux_frame_interval(),
            #[cfg(target_os = "linux")]
            last_frame_end: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn configure_for_screenshot(
        &mut self,
        theme: crate::config::ThemeMode,
        profile: RhymeProfile,
        font_family: crate::config::EditorFontFamily,
        font_size: f32,
        same_word: bool,
    ) {
        self.config.theme = theme;
        self.config.rhyme_profile = profile;
        self.config.font_family = font_family;
        self.config.font_size = font_size;
        self.config.show_line_syllables = true;
        self.config.word_syllable_mode = crate::config::WordSyllableMode::Inline;
        self.config.rhyme_scope = crate::phonetics::rhymes::RhymeScope::Stanza;
        self.config.include_slant_rhymes = true;
        self.config.highlight_same_word_rhymes = same_word;
        self.config.expanded_dictionary = false;
        self.analysis_dirty = true;
        self.applied_dark_theme = None;
        self.status_toast = None;
        #[cfg(target_os = "linux")]
        {
            self.min_frame_time = Duration::ZERO;
        }
    }

    #[cfg(test)]
    pub(crate) fn open_settings_for_screenshot(&mut self, open: bool) {
        self.show_settings = open;
    }

    #[cfg(test)]
    pub(crate) fn pin_word_for_screenshot(&mut self, needle: &str) {
        self.ensure_analysis_fresh();
        if let Some(idx) = self
            .analysis
            .words
            .iter()
            .position(|w| w.token.normalized == needle)
        {
            self.pinned_target = None;
            self.toggle_pin_word_idx(idx);
            self.status_toast = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn open_popup_for_screenshot(
        &mut self,
        ctx: &egui::Context,
        target_word: &str,
        anchor: egui::Pos2,
        selected_idx: usize,
    ) {
        self.ensure_analysis_fresh();
        let caret_char = self.text.chars().count();
        self.open_popup_for_word(
            ctx,
            target_word.to_string(),
            None,
            "pinned",
            InsertMode::InsertAtCaret { caret_char },
        );
        if let Some(p) = self.rhyme_popup.as_mut() {
            p.anchor_pos = anchor;
            p.selected_idx = selected_idx;
            p.opened_this_frame = false;
        }
    }

    #[cfg(test)]
    pub(crate) fn open_context_menu_for_screenshot(
        &mut self,
        word_needle: &str,
        screen_pos: egui::Pos2,
    ) {
        self.ensure_analysis_fresh();
        if let Some((word_idx, word)) = self
            .analysis
            .words
            .iter()
            .enumerate()
            .find(|(_, w)| w.token.normalized == word_needle)
            .map(|(i, w)| (i, w.clone()))
        {
            let pinned_relation = self.pinned_target.as_ref().and_then(|pinned| {
                if pinned.normalized == word.token.normalized {
                    return None;
                }
                let currently_rhymes = self
                    .engine
                    .classify_rhyme_pair(
                        &pinned.raw_word,
                        &word.token.raw,
                        &self.overrides,
                        self.config.include_slant_rhymes,
                    )
                    .is_some();
                let suggested_kind = self
                    .engine
                    .estimate_rhyme_kind(&pinned.raw_word, &word.token.raw);
                Some(PinnedWordRelation {
                    pinned_raw: pinned.raw_word.clone(),
                    currently_rhymes,
                    suggested_kind,
                })
            });
            self.rhyme_popup = None;
            self.context_menu = Some(WordContextMenu {
                word_idx,
                raw_word: word.token.raw,
                syllables: word.syllables,
                stress_display: word.stress_display,
                pinned_relation,
                screen_pos,
                opened_this_frame: false,
            });
        }
    }

    #[cfg(test)]
    pub(crate) fn clear_popups_for_screenshot(&mut self) {
        self.rhyme_popup = None;
        self.context_menu = None;
        self.pinned_target = None;
        self.show_settings = false;
        self.status_toast = None;
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn current_toast(&mut self) -> Option<&str> {
        if let Some((_, expires)) = &self.status_toast
            && Instant::now() > *expires {
                self.status_toast = None;
            }
        self.status_toast.as_ref().map(|(s, _)| s.as_str())
    }

    fn file_display_name(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| "Untitled".to_string())
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let name = self.file_display_name();
        let title = if self.is_dirty {
            format!("{name} • — SyllaRhyme")
        } else {
            format!("{name} — SyllaRhyme")
        };
        if title != self.last_window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_window_title = title;
        }
    }

    fn ensure_analysis_fresh(&mut self) {
        if self.analysis_dirty {
            self.analysis = self.engine.analyze_document(
                &self.text,
                &self.overrides,
                self.config.rhyme_scope,
                self.config.include_slant_rhymes,
                self.config.highlight_same_word_rhymes,
                self.config.rhyme_profile,
            );
            self.analysis_dirty = false;
        }
    }

    fn resolved_pinned_word_idx(&self) -> Option<usize> {
        let pinned = self.pinned_target.as_ref()?;
        self.analysis
            .words
            .iter()
            .enumerate()
            .filter(|(_, w)| w.token.normalized == pinned.normalized)
            .min_by_key(|(_, w)| w.token.char_start.abs_diff(pinned.char_hint))
            .map(|(idx, _)| idx)
    }

    fn toggle_pin_word_idx(&mut self, word_idx: usize) {
        let Some(word) = self.analysis.words.get(word_idx) else {
            return;
        };
        let already_same = self.resolved_pinned_word_idx() == Some(word_idx)
            || self
                .pinned_target
                .as_ref()
                .is_some_and(|p| p.normalized == word.token.normalized);
        if already_same {
            self.pinned_target = None;
            self.set_toast("Cleared pinned rhyme target");
        } else {
            let raw = word.token.raw.clone();
            self.pinned_target = Some(PinnedTarget {
                raw_word: raw.clone(),
                normalized: word.token.normalized.clone(),
                char_hint: word.token.char_start,
            });
            self.set_toast(format!("Pinned \"{raw}\" — press Ctrl+Space for rhymes"));
        }
    }

    fn current_caret_char(&self) -> usize {
        self.last_caret
            .map(|c| c.primary.index)
            .unwrap_or_else(|| self.text.chars().count())
    }

    fn active_selection_bounds(&self) -> Option<(usize, usize)> {
        let range = self.last_caret?;
        if range.primary.index == range.secondary.index {
            return None;
        }
        Some((
            range.primary.index.min(range.secondary.index),
            range.primary.index.max(range.secondary.index),
        ))
    }

    /// Open rhyme popup targeting a specific word (e.g. from right-click or pin)
    /// while preserving the editor's caret position for insertion.
    fn open_popup_for_word(
        &mut self,
        ctx: &egui::Context,
        target_word: String,
        target_word_idx: Option<usize>,
        source_label: &'static str,
        insert_mode: InsertMode,
    ) {
        let target_normalized = normalize_word(&target_word);
        let (resolved, suggestions) = self.engine.suggest_rhymes_for_word(
            &target_word,
            &self.overrides,
            self.config.include_slant_rhymes,
            self.config.expanded_dictionary,
            120,
        );
        let anchor_pos = fallback_anchor(ctx, self.last_caret_rect);
        let _ = target_word_idx;

        self.context_menu = None;
        self.rhyme_popup = Some(RhymePopupState {
            target_word,
            target_normalized,
            is_phrase: false,
            target_syllables: resolved.syllables,
            target_stress: resolved.stress_display,
            source_label,
            insert_mode,
            anchor_pos,
            all_suggestions: suggestions,
            filter_text: String::new(),
            syllable_filter: None,
            selected_idx: 0,
            scroll_to_selected: false,
            opened_this_frame: true,
        });
    }

    /// Open rhyme popup targeting a multi-word selected phrase (mosaic + phrase suggestions).
    fn open_popup_for_phrase(
        &mut self,
        ctx: &egui::Context,
        phrase: String,
        insert_mode: InsertMode,
    ) {
        let phrase_norm: String = tokenize_document(&phrase)
            .words
            .into_iter()
            .map(|w| w.normalized)
            .collect::<Vec<_>>()
            .join(" ");
        let (syllables, suggestions) = self.engine.suggest_rhymes_for_phrase(
            &phrase,
            &self.overrides,
            self.config.include_slant_rhymes,
            self.config.expanded_dictionary,
            80,
        );
        let anchor_pos = fallback_anchor(ctx, self.last_caret_rect);

        self.context_menu = None;
        self.rhyme_popup = Some(RhymePopupState {
            target_word: phrase,
            target_normalized: phrase_norm,
            is_phrase: true,
            target_syllables: syllables,
            target_stress: None,
            source_label: "phrase",
            insert_mode,
            anchor_pos,
            all_suggestions: suggestions,
            filter_text: String::new(),
            syllable_filter: None,
            selected_idx: 0,
            scroll_to_selected: false,
            opened_this_frame: true,
        });
    }

    fn refresh_popup_suggestions(&mut self, p: &mut RhymePopupState) {
        if p.is_phrase {
            let (_, refreshed) = self.engine.suggest_rhymes_for_phrase(
                &p.target_word,
                &self.overrides,
                self.config.include_slant_rhymes,
                self.config.expanded_dictionary,
                80,
            );
            p.all_suggestions = refreshed;
        } else {
            let (_, refreshed) = self.engine.suggest_rhymes_for_word(
                &p.target_word,
                &self.overrides,
                self.config.include_slant_rhymes,
                self.config.expanded_dictionary,
                120,
            );
            p.all_suggestions = refreshed;
        }
    }

    fn apply_popup_outcome(&mut self, outcome: PopupOutcome, popup: &mut Option<RhymePopupState>) {
        match outcome {
            PopupOutcome::None => {}
            PopupOutcome::Accepted { word, insert_mode } => {
                let new_caret = apply_rhyme_insertion(&mut self.text, &word, insert_mode);
                self.history.push_discrete(&self.text, new_caret);
                self.is_dirty = !self.history.is_at_saved_state();
                self.analysis_dirty = true;
                self.pending_caret = Some(CCursorRange::one(CCursor::new(new_caret)));
                self.request_editor_focus = true;
                *popup = None;
            }
            PopupOutcome::AdjustRank { word, delta } => {
                if let Some(p) = popup.as_mut() {
                    let next = self
                        .overrides
                        .adjust_rank(&p.target_normalized, &word, delta);
                    self.overrides.save();
                    self.analysis_dirty = true;
                    self.refresh_popup_suggestions(p);
                    // Keep selection tracking the word we just ranked so repeated Alt+Up/Down feels natural!
                    let filtered = p.filtered_indices();
                    if let Some(new_pos) = filtered
                        .iter()
                        .position(|&idx| p.all_suggestions[idx].word == word)
                    {
                        p.selected_idx = new_pos;
                        p.scroll_to_selected = true;
                    }
                    let dir = if delta > 0 { "higher" } else { "lower" };
                    self.set_toast(format!(
                        "Ranked \"{word}\" {dir} for \"{}\" ({next:+})",
                        p.target_word
                    ));
                }
            }
            PopupOutcome::RemoveWord { word, global } => {
                if let Some(p) = popup.as_mut() {
                    if global {
                        self.overrides.block_globally(&word);
                        self.set_toast(format!("Hid \"{word}\" from all rhyme lists"));
                    } else {
                        self.overrides
                            .block_for_target(&p.target_normalized, &word);
                        self.set_toast(format!(
                            "Removed \"{word}\" from \"{}\" rhymes",
                            p.target_word
                        ));
                    }
                    self.overrides.save();
                    self.analysis_dirty = true;
                    self.refresh_popup_suggestions(p);
                    let count = p.filtered_indices().len();
                    if count == 0 {
                        p.selected_idx = 0;
                    } else if p.selected_idx >= count {
                        p.selected_idx = count - 1;
                    }
                }
            }
            PopupOutcome::ResetTargetOverrides => {
                if let Some(p) = popup.as_mut() {
                    self.overrides.reset_target(&p.target_normalized);
                    self.overrides.save();
                    self.analysis_dirty = true;
                    self.refresh_popup_suggestions(p);
                    p.selected_idx = 0;
                    self.set_toast(format!("Reset custom rhymes for \"{}\"", p.target_word));
                }
            }
            PopupOutcome::Cancelled => {
                *popup = None;
                self.request_editor_focus = true;
            }
        }
    }

    /// Trigger `Ctrl+Space` IntelliSense rhyme suggestions.
    fn trigger_ctrl_space_rhymes(&mut self, ctx: &egui::Context) {
        self.ensure_analysis_fresh();

        // 0. If the user explicitly selected a multi-word phrase (2..=6 words), suggest mosaic
        //    and phrase rhymes for that selection!
        if let Some(range) = self.last_caret
            && range.primary.index != range.secondary.index
        {
            let sel_start = range.primary.index.min(range.secondary.index);
            let sel_end = range.primary.index.max(range.secondary.index);
            let b_start = char_to_byte_idx(&self.text, sel_start);
            let b_end = char_to_byte_idx(&self.text, sel_end);
            let selected = self.text[b_start..b_end].trim();
            if !selected.contains('\n') {
                let words = tokenize_document(selected).words;
                if words.len() >= 2 && words.len() <= 6 {
                    self.open_popup_for_phrase(
                        ctx,
                        selected.to_string(),
                        InsertMode::ReplaceWord {
                            char_start: sel_start,
                            char_end: sel_end,
                        },
                    );
                    return;
                }
            }
        }

        let caret_char = self.current_caret_char();
        let caret_word_idx = self.analysis.word_at_char(caret_char);

        // 1. If a rhyme target is pinned, rhyme against the pinned word without moving caret.
        if let Some(pinned) = self.pinned_target.clone() {
            let pinned_idx = self.resolved_pinned_word_idx();
            let insert_mode = if let Some((char_start, char_end)) = self.active_selection_bounds() {
                InsertMode::ReplaceWord {
                    char_start,
                    char_end,
                }
            } else {
                match caret_word_idx {
                    Some(widx) if Some(widx) != pinned_idx => {
                        let tok = &self.analysis.words[widx].token;
                        InsertMode::ReplaceWord {
                            char_start: tok.char_start,
                            char_end: tok.char_end,
                        }
                    }
                    _ => InsertMode::InsertAtCaret { caret_char },
                }
            };
            self.open_popup_for_word(ctx, pinned.raw_word, pinned_idx, "pinned", insert_mode);
            return;
        }

        // 2. If caret is inside or touching a word, rhyme against that word (and replace it).
        if let Some(widx) = caret_word_idx {
            let tok = self.analysis.words[widx].token.clone();
            self.open_popup_for_word(
                ctx,
                tok.raw,
                Some(widx),
                "at cursor",
                InsertMode::ReplaceWord {
                    char_start: tok.char_start,
                    char_end: tok.char_end,
                },
            );
            return;
        }

        // 3. Caret on whitespace/end-of-line with nothing pinned: smart fallback to previous line's end word.
        if let Some(prev_idx) = self.analysis.previous_line_end_word(caret_char) {
            let tok = self.analysis.words[prev_idx].token.clone();
            self.open_popup_for_word(
                ctx,
                tok.raw,
                Some(prev_idx),
                "prev line",
                InsertMode::InsertAtCaret { caret_char },
            );
            return;
        }

        self.set_toast("Right-click or Alt+Click a word to target rhymes");
    }

    fn perform_undo(&mut self) {
        if let Some(snap) = self.history.undo() {
            self.text = snap.text.clone();
            let caret = snap.caret_char.min(self.text.chars().count());
            self.pending_caret = Some(CCursorRange::one(CCursor::new(caret)));
            self.is_dirty = !self.history.is_at_saved_state();
            self.analysis_dirty = true;
            self.rhyme_popup = None;
            self.context_menu = None;
            self.request_editor_focus = true;
        }
    }

    fn perform_redo(&mut self) {
        if let Some(snap) = self.history.redo() {
            self.text = snap.text.clone();
            let caret = snap.caret_char.min(self.text.chars().count());
            self.pending_caret = Some(CCursorRange::one(CCursor::new(caret)));
            self.is_dirty = !self.history.is_at_saved_state();
            self.analysis_dirty = true;
            self.rhyme_popup = None;
            self.context_menu = None;
            self.request_editor_focus = true;
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut trigger_rhymes = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_new = false;
        let mut do_open = false;
        let mut do_save = false;
        let mut do_save_as = false;
        let mut config_changed = false;
        let mut clear_pin_on_esc = false;

        ctx.input_mut(|input| {
            // Native Undo (Ctrl+Z) and Redo (Ctrl+Y or Ctrl+Shift+Z), intercepted before TextEdit.
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || input.consume_key(Modifiers::COMMAND, Key::Y)
            {
                do_redo = true;
            } else if input.consume_key(Modifiers::COMMAND, Key::Z) {
                do_undo = true;
            }

            // Ctrl+Space opens IntelliSense rhyme suggestions (strip any stray space text event).
            if input.consume_key(Modifiers::CTRL, Key::Space) {
                input
                    .events
                    .retain(|ev| !matches!(ev, egui::Event::Text(s) if s == " "));
                trigger_rhymes = true;
            }

            // File operations.
            if input.consume_key(Modifiers::COMMAND, Key::N) {
                do_new = true;
            }
            if input.consume_key(Modifiers::COMMAND, Key::O) {
                do_open = true;
            }
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
                do_save_as = true;
            } else if input.consume_key(Modifiers::COMMAND, Key::S) {
                do_save = true;
            }

            // Font size zoom.
            if input.consume_key(Modifiers::COMMAND, Key::Equals)
                || input.consume_key(Modifiers::COMMAND, Key::Plus)
            {
                self.config.font_size =
                    (self.config.font_size + 1.5).min(AppConfig::MAX_FONT_SIZE);
                config_changed = true;
            }
            if input.consume_key(Modifiers::COMMAND, Key::Minus) {
                self.config.font_size =
                    (self.config.font_size - 1.5).max(AppConfig::MIN_FONT_SIZE);
                config_changed = true;
            }
            if input.consume_key(Modifiers::COMMAND, Key::Num0) {
                self.config.font_size = AppConfig::DEFAULT_FONT_SIZE;
                config_changed = true;
            }
            let zoom = input.zoom_delta();
            if (zoom - 1.0).abs() > 0.001 {
                let delta_pt = (zoom.ln() * 8.0).clamp(-2.0, 2.0);
                let next = (self.config.font_size + delta_pt)
                    .clamp(AppConfig::MIN_FONT_SIZE, AppConfig::MAX_FONT_SIZE);
                if (next - self.config.font_size).abs() > 0.005 {
                    self.config.font_size = next;
                    config_changed = true;
                }
                input.smooth_scroll_delta = egui::Vec2::ZERO;
                input.raw_scroll_delta = egui::Vec2::ZERO;
            } else if (input.modifiers.command || input.modifiers.ctrl)
                && input.raw_scroll_delta.y.abs() > 0.01
            {
                let step = if input.raw_scroll_delta.y > 0.0 {
                    1.5
                } else {
                    -1.5
                };
                let next = (self.config.font_size + step)
                    .clamp(AppConfig::MIN_FONT_SIZE, AppConfig::MAX_FONT_SIZE);
                if (next - self.config.font_size).abs() > 0.005 {
                    self.config.font_size = next;
                    config_changed = true;
                }
                input.smooth_scroll_delta = egui::Vec2::ZERO;
                input.raw_scroll_delta = egui::Vec2::ZERO;
            }

            // Display toggles.
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::L) {
                self.config.show_line_syllables = !self.config.show_line_syllables;
                config_changed = true;
            }
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::W) {
                self.config.word_syllable_mode = self.config.word_syllable_mode.cycle();
                config_changed = true;
            }
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::R) {
                self.config.rhyme_scope = self.config.rhyme_scope.cycle();
                config_changed = true;
            }

            // Escape clears pinned target when no popup/menu is open.
            if self.rhyme_popup.is_none()
                && self.context_menu.is_none()
                && self.pinned_target.is_some()
                && input.consume_key(Modifiers::NONE, Key::Escape)
            {
                clear_pin_on_esc = true;
            }
        });

        if config_changed {
            self.config.save();
            self.analysis_dirty = true;
        }
        if clear_pin_on_esc {
            self.pinned_target = None;
            self.set_toast("Cleared pinned rhyme target");
        }
        if do_undo {
            self.perform_undo();
        }
        if do_redo {
            self.perform_redo();
        }
        if trigger_rhymes {
            self.trigger_ctrl_space_rhymes(ctx);
        }
        if do_new {
            self.request_action(PendingAction::NewFile);
        }
        if do_open {
            self.request_action(PendingAction::OpenFile);
        }
        if do_save {
            self.save_file(false);
        }
        if do_save_as {
            self.save_file(true);
        }
    }

    fn open_unsaved_confirm(&mut self, action: PendingAction) {
        self.rhyme_popup = None;
        self.context_menu = None;
        self.pending_confirm = Some(action);
        self.unsaved_dialog_focus = 0; // Default focus to "Save"
        self.unsaved_dialog_opened_this_frame = true;
    }

    fn request_action(&mut self, action: PendingAction) {
        if self.is_dirty {
            self.open_unsaved_confirm(action);
        } else {
            self.execute_action(action);
        }
    }

    fn execute_action(&mut self, action: PendingAction) {
        match action {
            PendingAction::NewFile => {
                self.text.clear();
                self.history.reset(String::new(), 0);
                self.file_path = None;
                self.uses_crlf = false;
                self.is_dirty = false;
                self.pinned_target = None;
                self.rhyme_popup = None;
                self.context_menu = None;
                self.analysis_dirty = true;
                self.pending_caret = Some(CCursorRange::one(CCursor::new(0)));
                self.request_editor_focus = true;
                self.set_toast("New note");
            }
            PendingAction::OpenFile => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Text & Markdown", &["txt", "md", "lyrics"])
                    .add_filter("All Files", &["*"])
                    .pick_file()
                {
                    match fs::read_to_string(&path) {
                        Ok(raw) => {
                            self.uses_crlf = raw.contains("\r\n");
                            self.text = raw.replace("\r\n", "\n");
                            self.history.reset(self.text.clone(), 0);
                            self.file_path = Some(path);
                            self.is_dirty = false;
                            self.pinned_target = None;
                            self.rhyme_popup = None;
                            self.context_menu = None;
                            self.analysis_dirty = true;
                            self.pending_caret = Some(CCursorRange::one(CCursor::new(0)));
                            self.request_editor_focus = true;
                            let name = self.file_display_name();
                            self.set_toast(format!("Opened {name}"));
                        }
                        Err(err) => {
                            self.set_toast(format!("Open failed: {err}"));
                        }
                    }
                }
            }
            PendingAction::LoadExample => {
                self.text = EXAMPLE_POEM.to_string();
                let end_char = self.text.chars().count();
                self.history.reset(self.text.clone(), end_char);
                self.file_path = None;
                self.uses_crlf = false;
                self.is_dirty = false;
                self.pinned_target = None;
                self.rhyme_popup = None;
                self.context_menu = None;
                self.analysis_dirty = true;
                self.pending_caret = Some(CCursorRange::one(CCursor::new(end_char)));
                self.request_editor_focus = true;
                self.set_toast("Loaded example poem");
            }
            PendingAction::CloseApp => {
                self.allow_close = true;
            }
        }
    }

    fn save_file(&mut self, force_dialog: bool) -> bool {
        let target_path = if force_dialog || self.file_path.is_none() {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("Text", &["txt"])
                .add_filter("Markdown", &["md"])
                .add_filter("All Files", &["*"]);
            if let Some(existing) = &self.file_path {
                if let Some(parent) = existing.parent() {
                    dialog = dialog.set_directory(parent);
                }
                if let Some(name) = existing.file_name().and_then(|n| n.to_str()) {
                    dialog = dialog.set_file_name(name);
                }
            } else {
                dialog = dialog.set_file_name("untitled.txt");
            }
            match dialog.save_file() {
                Some(p) => p,
                None => return false,
            }
        } else {
            self.file_path.clone().unwrap()
        };

        let content_to_write = if self.uses_crlf {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };

        match fs::write(&target_path, content_to_write) {
            Ok(()) => {
                self.file_path = Some(target_path);
                self.history.mark_saved();
                self.is_dirty = false;
                let name = self.file_display_name();
                self.set_toast(format!("Saved {name}"));
                true
            }
            Err(err) => {
                self.set_toast(format!("Save failed: {err}"));
                false
            }
        }
    }

    fn export_overrides_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SyllaRhyme Overrides JSON", &["json"])
            .set_file_name("syllarhyme_overrides.json")
            .save_file()
        {
            match self.overrides.export_to_path(&path) {
                Ok(stats) => {
                    self.set_toast(format!(
                        "Exported overrides ({} words, {} custom, {} blocked)",
                        stats.word_entries, stats.custom_pairs, stats.blocked_entries
                    ));
                }
                Err(err) => self.set_toast(err),
            }
        }
    }

    fn import_overrides_dialog(&mut self, mode: ImportMode) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SyllaRhyme Overrides JSON", &["json"])
            .pick_file()
        {
            match self.overrides.import_from_path(&path, mode) {
                Ok(stats) => {
                    self.analysis_dirty = true;
                    let verb = match mode {
                        ImportMode::Merge => "Merged",
                        ImportMode::Replace => "Replaced",
                    };
                    self.set_toast(format!(
                        "{verb} overrides ({} words, backup saved)",
                        stats.word_entries
                    ));
                }
                Err(err) => self.set_toast(err),
            }
        }
    }

    fn restore_overrides_backup(&mut self) {
        match self.overrides.restore_backup() {
            Ok(stats) => {
                self.analysis_dirty = true;
                self.set_toast(format!(
                    "Restored backup ({} words, {} custom)",
                    stats.word_entries, stats.custom_pairs
                ));
            }
            Err(err) => self.set_toast(err),
        }
    }

    fn show_reset_overrides_modal(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(mut chosen_profile) = self.reset_modal_profile else {
            return;
        };

        let stats = self.overrides.stats();
        let mut close_modal = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut apply_reset = false;
        let screen = ctx.content_rect();
        let max_w = (screen.width() - 24.0).max(240.0);
        let max_h = (screen.height() - 56.0).max(190.0);

        Window::new("Reset Rhyme Overrides")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, -14.0])
            .constrain_to(screen.shrink(6.0))
            .max_width(max_w)
            .max_height(max_h)
            .frame(
                Frame::window(&ctx.style())
                    .fill(palette.popup_bg)
                    .stroke(Stroke::new(1.0_f32, palette.hairline))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_max_width((max_w - 32.0).max(200.0));
                ui.set_min_width(340.0_f32.min((max_w - 32.0).max(200.0)));
                ui.label(format!(
                    "Clear {} custom rhyme rule(s) and {} blocked word(s)?",
                    stats.custom_pairs, stats.blocked_entries
                ));
                ui.label(
                    egui::RichText::new(
                        "An automatic backup is saved first (Engine -> Restore Last Backup).",
                    )
                    .size(11.5)
                    .color(palette.text_muted),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Rhyme Profile to use:")
                        .strong()
                        .size(12.5),
                );
                ui.add_space(4.0);
                for profile in RhymeProfile::ALL {
                    ui.radio_value(&mut chosen_profile, profile, profile.label());
                    ui.label(
                        egui::RichText::new(format!("    {}", profile.description()))
                            .size(11.0)
                            .color(palette.text_muted),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Reset & Apply").clicked() {
                        apply_reset = true;
                        close_modal = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_modal = true;
                    }
                });
            });

        if apply_reset {
            self.overrides.reset_all();
            self.config.rhyme_profile = chosen_profile;
            self.config.save();
            self.analysis_dirty = true;
            self.rhyme_popup = None;
            self.set_toast(format!(
                "Reset overrides & switched to {} (backup saved)",
                chosen_profile.label()
            ));
        }

        self.reset_modal_profile = if close_modal {
            None
        } else {
            Some(chosen_profile)
        };
    }

    fn show_unsaved_dialog(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(pending) = self.pending_confirm else {
            return;
        };

        let mut activate_focused = false;
        let mut cancel_pressed = false;
        if !self.unsaved_dialog_opened_this_frame {
            ctx.input_mut(|input| {
                if input.consume_key(Modifiers::NONE, Key::Escape) {
                    cancel_pressed = true;
                } else if input.consume_key(Modifiers::SHIFT, Key::Tab)
                    || input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                {
                    self.unsaved_dialog_focus = (self.unsaved_dialog_focus + 2) % 3;
                } else if input.consume_key(Modifiers::NONE, Key::Tab)
                    || input.consume_key(Modifiers::NONE, Key::ArrowRight)
                {
                    self.unsaved_dialog_focus = (self.unsaved_dialog_focus + 1) % 3;
                } else if input.consume_key(Modifiers::NONE, Key::Enter)
                    || input.consume_key(Modifiers::NONE, Key::Space)
                {
                    activate_focused = true;
                }
            });
        }
        self.unsaved_dialog_opened_this_frame = false;

        let mut close_modal = cancel_pressed;
        let mut trigger_idx: Option<usize> = if activate_focused {
            Some(self.unsaved_dialog_focus)
        } else {
            None
        };

        let screen = ctx.content_rect();
        let max_w = (screen.width() - 24.0).max(240.0);
        let max_h = (screen.height() - 56.0).max(160.0);

        Window::new("Unsaved Changes")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, -14.0])
            .constrain_to(screen.shrink(6.0))
            .max_width(max_w)
            .max_height(max_h)
            .frame(
                Frame::window(&ctx.style())
                    .fill(palette.popup_bg)
                    .stroke(Stroke::new(1.0_f32, palette.hairline))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.label(format!(
                    "Save changes to \"{}\" before continuing?",
                    self.file_display_name()
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let labels = ["Save", "Discard", "Cancel"];
                    for (idx, label) in labels.iter().enumerate() {
                        let is_focused = self.unsaved_dialog_focus == idx;
                        let mut btn = egui::Button::new(*label)
                            .min_size(egui::Vec2::new(72.0, 26.0))
                            .corner_radius(CornerRadius::same(5));
                        if is_focused {
                            btn = btn
                                .fill(palette.popup_selected_bg)
                                .stroke(Stroke::new(1.5_f32, palette.accent));
                        }
                        let resp = ui.add(btn);
                        if is_focused {
                            resp.request_focus();
                        }
                        if resp.clicked() {
                            self.unsaved_dialog_focus = idx;
                            trigger_idx = Some(idx);
                        }
                    }
                });
            });

        match trigger_idx {
            Some(0) => {
                if self.save_file(false) {
                    close_modal = true;
                    self.execute_action(pending);
                }
            }
            Some(1) => {
                close_modal = true;
                self.is_dirty = false;
                self.execute_action(pending);
            }
            Some(2) => {
                close_modal = true;
            }
            _ => {}
        }

        if close_modal {
            self.pending_confirm = None;
            if !self.allow_close {
                self.request_editor_focus = true;
            }
        }
    }
}

impl SyllaRhymeApp {
    pub(crate) fn update_ui(&mut self, ctx: &egui::Context) {
        // Intercept window close button if there are unsaved changes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.is_dirty {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.pending_confirm != Some(PendingAction::CloseApp) {
                self.open_unsaved_confirm(PendingAction::CloseApp);
            }
        }
        if self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        let palette = apply_theme(ctx, self.config.theme, &mut self.applied_dark_theme);
        self.update_window_title(ctx);
        self.ensure_analysis_fresh();

        // 1. Handle popup keyboard navigation BEFORE TextEdit runs so keys don't leak into text.
        if let Some(mut popup) = self.rhyme_popup.take() {
            let outcome = handle_popup_keyboard(ctx, &mut popup);
            let mut slot = Some(popup);
            self.apply_popup_outcome(outcome, &mut slot);
            self.rhyme_popup = slot;
        }

        // 2. Global keyboard shortcuts (Ctrl+Z/Y, Ctrl+Space, file ops, zoom, toggles).
        let any_modal_open = self.pending_confirm.is_some()
            || self.reset_modal_profile.is_some()
            || self.show_settings
            || self.show_documentation
            || self.show_shortcuts
            || self.show_about
            || self.show_release_notes;
        if !any_modal_open {
            self.handle_global_shortcuts(ctx);
        }

        self.ensure_analysis_fresh();

        // 3. Slim Omawrite-inspired bottom status & toggle bar.
        let file_label = self.file_display_name();
        let has_backup = RhymeOverrides::has_backup();
        let can_undo = self.history.can_undo();
        let can_redo = self.history.can_redo();
        let pinned_label = self.pinned_target.as_ref().map(|p| p.raw_word.clone());
        let toast_str = self.current_toast().map(ToString::to_string);
        let bar_action = show_status_bar(
            ctx,
            &file_label,
            self.is_dirty,
            can_undo,
            can_redo,
            has_backup,
            pinned_label.as_deref(),
            toast_str.as_deref(),
            &self.analysis,
            &mut self.config,
            &palette,
        );
        match bar_action {
            StatusBarAction::None => {}
            StatusBarAction::NewFile => self.request_action(PendingAction::NewFile),
            StatusBarAction::OpenFile => self.request_action(PendingAction::OpenFile),
            StatusBarAction::SaveFile => {
                self.save_file(false);
            }
            StatusBarAction::SaveFileAs => {
                self.save_file(true);
            }
            StatusBarAction::Undo => self.perform_undo(),
            StatusBarAction::Redo => self.perform_redo(),
            StatusBarAction::LoadExample => self.request_action(PendingAction::LoadExample),
            StatusBarAction::OpenSettings => {
                self.rhyme_popup = None;
                self.context_menu = None;
                self.show_documentation = false;
                self.show_shortcuts = false;
                self.show_about = false;
                self.show_release_notes = false;
                self.show_settings = true;
            }
            StatusBarAction::OpenDocumentation => {
                self.rhyme_popup = None;
                self.context_menu = None;
                self.show_settings = false;
                self.show_shortcuts = false;
                self.show_about = false;
                self.show_release_notes = false;
                self.show_documentation = true;
            }
            StatusBarAction::OpenShortcuts => {
                self.rhyme_popup = None;
                self.context_menu = None;
                self.show_settings = false;
                self.show_documentation = false;
                self.show_about = false;
                self.show_release_notes = false;
                self.show_shortcuts = true;
            }
            StatusBarAction::OpenAbout => {
                self.rhyme_popup = None;
                self.context_menu = None;
                self.show_settings = false;
                self.show_documentation = false;
                self.show_shortcuts = false;
                self.show_release_notes = false;
                self.show_about = true;
            }
            StatusBarAction::OpenReleaseNotes => {
                self.rhyme_popup = None;
                self.context_menu = None;
                self.show_settings = false;
                self.show_documentation = false;
                self.show_shortcuts = false;
                self.show_about = false;
                self.show_release_notes = true;
            }
            StatusBarAction::ClearPin => {
                self.pinned_target = None;
                self.set_toast("Cleared pinned rhyme target");
            }
            StatusBarAction::SetProfile(profile) => {
                self.config.rhyme_profile = profile;
                self.config.save();
                self.analysis_dirty = true;
                self.rhyme_popup = None;
                self.set_toast(format!("Switched to {} profile", profile.label()));
            }
            StatusBarAction::ExportOverrides => self.export_overrides_dialog(),
            StatusBarAction::ImportOverrides(mode) => self.import_overrides_dialog(mode),
            StatusBarAction::RestoreBackup => self.restore_overrides_backup(),
            StatusBarAction::OpenResetOverridesModal => {
                self.reset_modal_profile = Some(self.config.rhyme_profile);
            }
            StatusBarAction::ConfigChanged => {
                self.config.save();
                self.analysis_dirty = true;
            }
        }

        // 4. Main distraction-free writing canvas.
        let pinned_idx = self.resolved_pinned_word_idx();
        let popup_open = self.rhyme_popup.is_some()
            || self.context_menu.is_some()
            || self.reset_modal_profile.is_some()
            || self.pending_confirm.is_some()
            || self.show_settings
            || self.show_documentation
            || self.show_shortcuts
            || self.show_about
            || self.show_release_notes;

        let editor_res = CentralPanel::default()
            .frame(Frame::new().fill(palette.canvas_bg))
            .show(ctx, |ui| {
                show_editor(
                    ui,
                    &mut self.text,
                    &self.analysis,
                    &self.config,
                    &self.loaded_fonts,
                    &palette,
                    pinned_idx,
                    self.last_caret,
                    self.last_editor_rect,
                    self.last_caret_activity,
                    &mut self.pending_caret,
                    &mut self.request_editor_focus,
                    popup_open,
                )
            })
            .inner;

        let _ = editor_res.editor_id;
        self.last_editor_rect = Some(editor_res.editor_rect);
        if editor_res.caret_range.is_some() {
            self.last_caret = editor_res.caret_range;
        }
        if editor_res.caret_screen_rect.is_some() {
            self.last_caret_rect = editor_res.caret_screen_rect;
        }
        if editor_res.text_changed {
            let caret = self.current_caret_char();
            self.history.record_interactive(&self.text, caret);
            self.is_dirty = !self.history.is_at_saved_state();
            self.analysis_dirty = true;
            self.last_caret_activity = ctx.input(|i| i.time);
        }
        if editor_res.caret_moved {
            self.last_caret_activity = ctx.input(|i| i.time);
        }

        for action in editor_res.actions {
            match action {
                EditorAction::TogglePinWord(widx) => {
                    self.toggle_pin_word_idx(widx);
                }
                EditorAction::OpenContextMenu {
                    word_idx,
                    screen_pos,
                } => {
                    if let Some(word) = self.analysis.words.get(word_idx).cloned() {
                        let pinned_relation = self.pinned_target.as_ref().and_then(|pinned| {
                            if pinned.normalized == word.token.normalized {
                                return None;
                            }
                            let currently_rhymes = self
                                .engine
                                .classify_rhyme_pair(
                                    &pinned.raw_word,
                                    &word.token.raw,
                                    &self.overrides,
                                    self.config.include_slant_rhymes,
                                )
                                .is_some();
                            let suggested_kind = self
                                .engine
                                .estimate_rhyme_kind(&pinned.raw_word, &word.token.raw);
                            Some(PinnedWordRelation {
                                pinned_raw: pinned.raw_word.clone(),
                                currently_rhymes,
                                suggested_kind,
                            })
                        });

                        self.rhyme_popup = None;
                        self.context_menu = Some(WordContextMenu {
                            word_idx,
                            raw_word: word.token.raw,
                            syllables: word.syllables,
                            stress_display: word.stress_display,
                            pinned_relation,
                            screen_pos,
                            opened_this_frame: true,
                        });
                    }
                }
            }
        }

        // 5. Right-click word context menu (zero caret movement).
        if let Some(mut menu) = self.context_menu.take() {
            let is_pinned = self
                .pinned_target
                .as_ref()
                .is_some_and(|p| p.normalized == normalize_word(&menu.raw_word));
            let menu_action = show_word_context_menu(ctx, &mut menu, is_pinned, &palette);
            match menu_action {
                ContextMenuAction::None => {
                    self.context_menu = Some(menu);
                }
                ContextMenuAction::Close => {}
                ContextMenuAction::TogglePin => {
                    self.toggle_pin_word_idx(menu.word_idx);
                    self.request_editor_focus = true;
                }
                ContextMenuAction::AddCustomRhyme(kind) => {
                    if let Some(pinned) = self.pinned_target.clone() {
                        let clicked_norm = normalize_word(&menu.raw_word);
                        self.overrides
                            .add_custom_rhyme(&pinned.normalized, &clicked_norm, kind);
                        self.overrides.save();
                        self.analysis_dirty = true;
                        self.set_toast(format!(
                            "Added \"{}\" as {} rhyme for \"{}\"",
                            menu.raw_word,
                            kind.label(),
                            pinned.raw_word
                        ));
                    }
                    self.request_editor_focus = true;
                }
                ContextMenuAction::RemoveRhymePair => {
                    if let Some(pinned) = self.pinned_target.clone() {
                        let clicked_norm = normalize_word(&menu.raw_word);
                        self.overrides
                            .remove_rhyme_pair(&pinned.normalized, &clicked_norm);
                        self.overrides.save();
                        self.analysis_dirty = true;
                        self.set_toast(format!(
                            "Removed \"{}\" from \"{}\" rhymes",
                            menu.raw_word, pinned.raw_word
                        ));
                    }
                    self.request_editor_focus = true;
                }
                ContextMenuAction::SuggestRhymesAtCaret => {
                    let insert_mode = if let Some((char_start, char_end)) =
                        self.active_selection_bounds()
                    {
                        InsertMode::ReplaceWord {
                            char_start,
                            char_end,
                        }
                    } else {
                        let caret_char = self.current_caret_char();
                        let caret_word = self.analysis.word_at_char(caret_char);
                        match caret_word {
                            Some(cw) if cw != menu.word_idx => {
                                let tok = &self.analysis.words[cw].token;
                                InsertMode::ReplaceWord {
                                    char_start: tok.char_start,
                                    char_end: tok.char_end,
                                }
                            }
                            _ => InsertMode::InsertAtCaret { caret_char },
                        }
                    };
                    self.open_popup_for_word(
                        ctx,
                        menu.raw_word,
                        Some(menu.word_idx),
                        "right-click",
                        insert_mode,
                    );
                }
            }
        }

        // 6. Floating IntelliSense rhyme suggestion popup.
        if let Some(mut popup) = self.rhyme_popup.take() {
            let override_count = self
                .overrides
                .target_override_count(&popup.target_normalized);
            let outcome = show_rhyme_popup(ctx, &mut popup, override_count, &palette);
            let mut slot = Some(popup);
            self.apply_popup_outcome(outcome, &mut slot);
            self.rhyme_popup = slot;
        }

        // 7. Modals (unsaved changes, reset rhyme overrides, Settings, Documentation, Shortcuts, About, Release Notes).
        self.show_unsaved_dialog(ctx, &palette);
        self.show_reset_overrides_modal(ctx, &palette);
        let settings_was_open = self.show_settings;
        if show_settings_modal(
            ctx,
            &mut self.show_settings,
            &mut self.config,
            &self.loaded_fonts,
            &palette,
        ) {
            self.config.save();
        }
        if settings_was_open && !self.show_settings {
            self.request_editor_focus = true;
        }
        let docs_was_open = self.show_documentation;
        show_documentation_modal(ctx, &mut self.show_documentation, &palette);
        if docs_was_open && !self.show_documentation {
            self.request_editor_focus = true;
        }
        let shortcuts_was_open = self.show_shortcuts;
        show_shortcuts_modal(ctx, &mut self.show_shortcuts, &palette);
        if shortcuts_was_open && !self.show_shortcuts {
            self.request_editor_focus = true;
        }
        let about_was_open = self.show_about;
        show_about_modal(ctx, &mut self.show_about, &palette);
        if about_was_open && !self.show_about {
            self.request_editor_focus = true;
        }
        let notes_was_open = self.show_release_notes;
        show_release_notes_modal(ctx, &mut self.show_release_notes, &palette);
        if notes_was_open && !self.show_release_notes {
            self.request_editor_focus = true;
        }

        // 8. On Linux (where `vsync: false` prevents Wayland hidden-workspace deadlocks),
        // pace active repaints to the display's native refresh rate so hover/scroll/selection
        // bursts never spin at thousands of FPS and trigger GPU coil whine.
        #[cfg(target_os = "linux")]
        {
            if let Some(prev) = self.last_frame_end {
                let elapsed = prev.elapsed();
                if elapsed < self.min_frame_time {
                    std::thread::sleep(self.min_frame_time - elapsed);
                }
            }
            self.last_frame_end = Some(Instant::now());
        }
    }
}

impl eframe::App for SyllaRhymeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_ui(ctx);
    }
}

#[cfg(target_os = "linux")]
fn detect_linux_frame_interval() -> Duration {
    let hz = detect_hyprland_refresh_hz()
        .or_else(detect_sway_refresh_hz)
        .unwrap_or(60.0)
        .clamp(30.0, 240.0);
    Duration::from_secs_f64(1.0 / hz)
}

#[cfg(target_os = "linux")]
fn detect_hyprland_refresh_hz() -> Option<f64> {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let output = std::process::Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let monitors = val.as_array()?;
    // Prefer the currently focused monitor's refresh rate, else fall back to the highest active one.
    let focused_hz = monitors
        .iter()
        .find(|m| m.get("focused").and_then(|v| v.as_bool()) == Some(true))
        .and_then(|m| m.get("refreshRate"))
        .and_then(|v| v.as_f64());
    focused_hz.or_else(|| {
        monitors
            .iter()
            .filter_map(|m| m.get("refreshRate").and_then(|v| v.as_f64()))
            .fold(None, |acc: Option<f64>, r| Some(acc.map_or(r, |a| a.max(r))))
    })
}

#[cfg(target_os = "linux")]
fn detect_sway_refresh_hz() -> Option<f64> {
    std::env::var_os("SWAYSOCK")?;
    let output = std::process::Command::new("swaymsg")
        .args(["-t", "get_outputs"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let outputs = val.as_array()?;
    let focused_mhz = outputs
        .iter()
        .find(|o| o.get("focused").and_then(|v| v.as_bool()) == Some(true))
        .and_then(|o| o.get("current_mode"))
        .and_then(|m| m.get("refresh"))
        .and_then(|v| v.as_f64());
    focused_mhz.map(|mhz| mhz / 1000.0)
}

fn char_to_byte_idx(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

fn match_casing(template: &str, replacement: &str) -> String {
    let mut chars = template.chars();
    let Some(first) = chars.next() else {
        return replacement.to_string();
    };
    let all_upper = first.is_uppercase()
        && template.chars().filter(|c| c.is_alphabetic()).count() > 1
        && template
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
    if all_upper {
        replacement.to_uppercase()
    } else if first.is_uppercase() {
        let mut out = String::with_capacity(replacement.len());
        let mut r_chars = replacement.chars();
        if let Some(rf) = r_chars.next() {
            for uc in rf.to_uppercase() {
                out.push(uc);
            }
            out.push_str(r_chars.as_str());
        }
        out
    } else {
        replacement.to_string()
    }
}

/// Insert or replace a rhyme suggestion in `text`, returning the new caret char index.
pub fn apply_rhyme_insertion(text: &mut String, word: &str, insert_mode: InsertMode) -> usize {
    match insert_mode {
        InsertMode::ReplaceWord {
            char_start,
            char_end,
        } => {
            let b_start = char_to_byte_idx(text, char_start);
            let b_end = char_to_byte_idx(text, char_end).max(b_start);
            let existing = &text[b_start..b_end];
            let cased = match_casing(existing, word);
            let inserted_chars = cased.chars().count();
            text.replace_range(b_start..b_end, &cased);
            char_start + inserted_chars
        }
        InsertMode::InsertAtCaret { caret_char } => {
            let b_pos = char_to_byte_idx(text, caret_char);
            let needs_leading_space = text[..b_pos]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
            let insertion = if needs_leading_space {
                format!(" {word}")
            } else {
                word.to_string()
            };
            let inserted_chars = insertion.chars().count();
            text.insert_str(b_pos, &insertion);
            caret_char + inserted_chars
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_at_caret_after_trailing_space_without_doubling() {
        let mut buf = "Blood dripping on my face\nI got one man down\nNow slipping on my pace\nI see the light ".to_string();
        let caret = buf.chars().count();
        let new_caret = apply_rhyme_insertion(&mut buf, "crown", InsertMode::InsertAtCaret { caret_char: caret });
        assert!(buf.ends_with("I see the light crown"));
        assert_eq!(new_caret, buf.chars().count());
    }

    #[test]
    fn replaces_word_preserving_capitalization() {
        let mut buf = "Face the light".to_string();
        let new_caret = apply_rhyme_insertion(
            &mut buf,
            "pace",
            InsertMode::ReplaceWord {
                char_start: 0,
                char_end: 4,
            },
        );
        assert_eq!(buf, "Pace the light");
        assert_eq!(new_caret, 4);
    }

    #[test]
    fn inserts_leading_space_when_caret_touches_word() {
        let mut buf = "I see the light".to_string();
        let caret = buf.chars().count();
        let new_caret = apply_rhyme_insertion(&mut buf, "crown", InsertMode::InsertAtCaret { caret_char: caret });
        assert_eq!(buf, "I see the light crown");
        assert_eq!(new_caret, buf.chars().count());
    }

    #[test]
    fn replaces_multi_word_selection_instead_of_appending() {
        let mut buf = "I see the old slow road ahead".to_string();
        let start = "I see ".chars().count();
        let end = "I see the old slow road".chars().count();
        let new_caret = apply_rhyme_insertion(
            &mut buf,
            "gold",
            InsertMode::ReplaceWord {
                char_start: start,
                char_end: end,
            },
        );
        assert_eq!(buf, "I see gold ahead");
        assert_eq!(new_caret, start + "gold".len());
    }
}
