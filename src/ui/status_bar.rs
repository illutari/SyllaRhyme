use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Stroke, TopBottomPanel, Vec2,
};

use crate::config::{AppConfig, RhymeProfile};
use crate::phonetics::DocumentAnalysis;
use crate::phonetics::overrides::ImportMode;
use crate::phonetics::rhymes::RhymeScope;
use crate::theme::Palette;
use crate::ui::editor::color_swatch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarAction {
    None,
    NewFile,
    OpenFile,
    SaveFile,
    SaveFileAs,
    Undo,
    Redo,
    LoadExample,
    OpenSettings,
    OpenDocumentation,
    OpenShortcuts,
    OpenAbout,
    OpenReleaseNotes,
    ClearPin,
    SetProfile(RhymeProfile),
    ExportOverrides,
    ImportOverrides(ImportMode),
    RestoreBackup,
    OpenResetOverridesModal,
    ConfigChanged,
}

#[allow(clippy::too_many_arguments)]
pub fn show_status_bar(
    ctx: &egui::Context,
    file_label: &str,
    is_dirty: bool,
    can_undo: bool,
    can_redo: bool,
    has_override_backup: bool,
    pinned_word: Option<&str>,
    status_toast: Option<&str>,
    analysis: &DocumentAnalysis,
    config: &mut AppConfig,
    palette: &Palette,
) -> StatusBarAction {
    let mut action = StatusBarAction::None;

    TopBottomPanel::bottom("syllarhyme_status_bar")
        .exact_height(32.0)
        .frame(
            Frame::new()
                .fill(palette.bar_bg)
                .inner_margin(egui::Margin::symmetric(12, 4))
                .stroke(Stroke::new(1.0_f32, palette.hairline)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                // Left: compact Omawrite-style File menu button showing current document name.
                let title = if is_dirty {
                    format!("{file_label} •")
                } else {
                    file_label.to_string()
                };

                ui.menu_button(
                    egui::RichText::new(title)
                        .size(12.0)
                        .color(palette.text_primary),
                    |ui| {
                        ui.set_min_width(210.0);
                        if ui.button("New                 Ctrl+N").clicked() {
                            action = StatusBarAction::NewFile;
                            ui.close();
                        }
                        if ui.button("Open...             Ctrl+O").clicked() {
                            action = StatusBarAction::OpenFile;
                            ui.close();
                        }
                        if ui.button("Save                Ctrl+S").clicked() {
                            action = StatusBarAction::SaveFile;
                            ui.close();
                        }
                        if ui.button("Save As...    Ctrl+Shift+S").clicked() {
                            action = StatusBarAction::SaveFileAs;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(can_undo, egui::Button::new("Undo                Ctrl+Z"))
                            .clicked()
                        {
                            action = StatusBarAction::Undo;
                            ui.close();
                        }
                        if ui
                            .add_enabled(can_redo, egui::Button::new("Redo                Ctrl+Y"))
                            .clicked()
                        {
                            action = StatusBarAction::Redo;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Load Example Poem").clicked() {
                            action = StatusBarAction::LoadExample;
                            ui.close();
                        }
                    },
                );

                // Rhyme Engine & Overrides menu (profiles + JSON import/export + backup/reset).
                ui.menu_button(
                    egui::RichText::new(format!("Engine: {}", config.rhyme_profile.short_label()))
                        .size(11.5)
                        .color(palette.text_muted),
                    |ui| {
                        ui.set_min_width(250.0);
                        ui.label(
                            egui::RichText::new("Rhyme Profile")
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                        for profile in RhymeProfile::ALL {
                            let selected = config.rhyme_profile == profile;
                            let resp = ui
                                .selectable_label(selected, profile.label())
                                .on_hover_text(profile.description());
                            if resp.clicked() && !selected {
                                action = StatusBarAction::SetProfile(profile);
                                ui.close();
                            }
                        }

                        ui.separator();
                        if ui
                            .checkbox(
                                &mut config.expanded_dictionary,
                                "Expanded Dictionary (173K)",
                            )
                            .on_hover_text(
                                "Append rarer verified English words below common rhyme suggestions (applies to both profiles)",
                            )
                            .changed()
                        {
                            action = StatusBarAction::ConfigChanged;
                        }
                        if ui
                            .checkbox(
                                &mut config.highlight_same_word_rhymes,
                                "Highlight Same-Word Rhymes",
                            )
                            .on_hover_text(
                                "Count repeated identical words as rhyming in the editor (never suggested in popups)",
                            )
                            .changed()
                        {
                            action = StatusBarAction::ConfigChanged;
                        }

                        ui.separator();
                        ui.label(
                            egui::RichText::new("Custom Rhyme Overrides (JSON)")
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                        if ui.button("Export Overrides...").clicked() {
                            action = StatusBarAction::ExportOverrides;
                            ui.close();
                        }
                        if ui.button("Import Overrides (Merge)...").clicked() {
                            action = StatusBarAction::ImportOverrides(ImportMode::Merge);
                            ui.close();
                        }
                        if ui.button("Import Overrides (Replace)...").clicked() {
                            action = StatusBarAction::ImportOverrides(ImportMode::Replace);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                has_override_backup,
                                egui::Button::new("Restore Last Backup"),
                            )
                            .clicked()
                        {
                            action = StatusBarAction::RestoreBackup;
                            ui.close();
                        }
                        if ui.button("Reset to Default...").clicked() {
                            action = StatusBarAction::OpenResetOverridesModal;
                            ui.close();
                        }
                    },
                );

                // Settings popup button (between Engine and Help), styled identically to Engine & Help.
                if ui
                    .button(
                        egui::RichText::new("Settings")
                            .size(11.5)
                            .color(palette.text_muted),
                    )
                    .clicked()
                {
                    action = StatusBarAction::OpenSettings;
                }

                // Help / Info menu (Documentation, Shortcuts, Release Notes, About).
                ui.menu_button(
                    egui::RichText::new("Help")
                        .size(11.5)
                        .color(palette.text_muted),
                    |ui| {
                        ui.set_min_width(180.0);
                        if ui.button("Documentation").clicked() {
                            action = StatusBarAction::OpenDocumentation;
                            ui.close();
                        }
                        if ui.button("Shortcuts").clicked() {
                            action = StatusBarAction::OpenShortcuts;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Release Notes").clicked() {
                            action = StatusBarAction::OpenReleaseNotes;
                            ui.close();
                        }
                        if ui.button("About SyllaRhyme").clicked() {
                            action = StatusBarAction::OpenAbout;
                            ui.close();
                        }
                    },
                );

                // Pinned rhyme target chip (if active).
                if let Some(target) = pinned_word {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(palette.pin_tint())
                        .stroke(Stroke::new(1.0_f32, palette.pin_color.gamma_multiply(0.7)))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                color_swatch(ui, palette.pin_color);
                                ui.label(
                                    egui::RichText::new(format!("Target: {target}"))
                                        .size(11.5)
                                        .color(palette.text_primary),
                                );
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("x")
                                                .size(11.5)
                                                .color(palette.text_muted),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Unpin rhyme target (Esc)")
                                    .clicked()
                                {
                                    action = StatusBarAction::ClearPin;
                                }
                            });
                        });
                }

                // Transient status message (e.g., Saved / Pinned).
                if let Some(msg) = status_toast {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(msg)
                            .size(11.5)
                            .color(palette.text_muted),
                    );
                }

                // Right side: fixed-width stationary controls so cycling labels never shifts
                // neighboring buttons under the pointer.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let non_blank_lines = analysis
                        .lines
                        .iter()
                        .filter(|l| !l.span.is_blank)
                        .count();
                    let word_count = analysis.words.len();
                    let syl_count = analysis.total_syllables;
                    let rhyme_count = analysis.underlined_rhyme_count();
                    let compact_stats =
                        format!("{non_blank_lines} L · {word_count} W · {syl_count} S · {rhyme_count} R");
                    let full_stats_tooltip = format!(
                        "{}\n{}\n{}\n{}",
                        pluralize(non_blank_lines, "line", "lines"),
                        pluralize(word_count, "word", "words"),
                        pluralize(syl_count, "syllable", "syllables"),
                        pluralize(rhyme_count, "rhyme", "rhymes"),
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(152.0, 22.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(compact_stats)
                                        .size(11.5)
                                        .color(palette.text_muted),
                                )
                                .sense(egui::Sense::hover()),
                            )
                            .on_hover_text(full_stats_tooltip);
                        },
                    );

                    ui.separator();

                    if fixed_pill_button(
                        ui,
                        &format!("Theme: {}", config.theme.label()),
                        78.0,
                        false,
                        true,
                        palette,
                    )
                    .on_hover_text("Cycle Theme (Auto / Dark / Light)")
                    .clicked()
                    {
                        config.theme = config.theme.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    let rhymes_on = config.rhyme_scope != RhymeScope::Off;
                    if fixed_pill_button(
                        ui,
                        "Slant",
                        42.0,
                        rhymes_on && config.include_slant_rhymes,
                        rhymes_on,
                        palette,
                    )
                    .on_hover_text("Include strong slant / near rhymes (e.g. down / inbound)")
                    .clicked()
                    {
                        config.include_slant_rhymes = !config.include_slant_rhymes;
                        action = StatusBarAction::ConfigChanged;
                    }

                    if fixed_pill_button(
                        ui,
                        &format!("Rhymes: {}", config.rhyme_scope.label()),
                        96.0,
                        rhymes_on,
                        true,
                        palette,
                    )
                    .on_hover_text("Cycle rhyme scope: Stanza / Document / Off (Ctrl+Shift+R)")
                    .clicked()
                    {
                        config.rhyme_scope = config.rhyme_scope.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    if fixed_pill_button(
                        ui,
                        &format!("Words: {}", config.word_syllable_mode.label()),
                        86.0,
                        config.word_syllable_mode != crate::config::WordSyllableMode::Off,
                        true,
                        palette,
                    )
                    .on_hover_text("Cycle word syllables: Inline / Hover / Off (Ctrl+Shift+W)")
                    .clicked()
                    {
                        config.word_syllable_mode = config.word_syllable_mode.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    if fixed_pill_button(
                        ui,
                        "Lines",
                        44.0,
                        config.show_line_syllables,
                        true,
                        palette,
                    )
                    .on_hover_text("Toggle line syllable gutter (Ctrl+Shift+L)")
                    .clicked()
                    {
                        config.show_line_syllables = !config.show_line_syllables;
                        action = StatusBarAction::ConfigChanged;
                    }
                });
            });
        });

    action
}

fn pluralize(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn fixed_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    active: bool,
    enabled: bool,
    palette: &Palette,
) -> egui::Response {
    let text_color = if !enabled {
        palette.text_muted.gamma_multiply(0.45)
    } else if active {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let bg = if enabled && active {
        palette.popup_selected_bg.gamma_multiply(0.75)
    } else {
        Color32::TRANSPARENT
    };
    let btn = egui::Button::new(egui::RichText::new(label).size(11.5).color(text_color))
        .min_size(Vec2::new(width, 22.0))
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4));
    ui.add_enabled(enabled, btn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pluralizes_counts_for_zero_one_and_many() {
        assert_eq!(pluralize(0, "line", "lines"), "0 lines");
        assert_eq!(pluralize(1, "line", "lines"), "1 line");
        assert_eq!(pluralize(2, "line", "lines"), "2 lines");
        assert_eq!(pluralize(0, "rhyme", "rhymes"), "0 rhymes");
        assert_eq!(pluralize(1, "rhyme", "rhymes"), "1 rhyme");
        assert_eq!(pluralize(12, "syllable", "syllables"), "12 syllables");
    }
}
