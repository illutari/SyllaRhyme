use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Stroke, TopBottomPanel};

use crate::config::AppConfig;
use crate::phonetics::rhymes::RhymeScope;
use crate::phonetics::DocumentAnalysis;
use crate::theme::Palette;
use crate::ui::editor::color_swatch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarAction {
    None,
    NewFile,
    OpenFile,
    SaveFile,
    SaveFileAs,
    LoadExample,
    ClearPin,
    ConfigChanged,
}

#[allow(clippy::too_many_arguments)]
pub fn show_status_bar(
    ctx: &egui::Context,
    file_label: &str,
    is_dirty: bool,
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
                        ui.set_min_width(185.0);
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
                        if ui.button("Load Example Poem").clicked() {
                            action = StatusBarAction::LoadExample;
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
                                            egui::RichText::new("×")
                                                .size(12.0)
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

                // Right side: unobtrusive display toggles and lightweight stats.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // Summary count.
                    let non_blank_lines = analysis
                        .lines
                        .iter()
                        .filter(|l| !l.span.is_blank)
                        .count();
                    ui.label(
                        egui::RichText::new(format!(
                            "{non_blank_lines} ln · {} syl",
                            analysis.total_syllables
                        ))
                        .size(11.5)
                        .color(palette.text_muted),
                    );

                    ui.separator();

                    // Theme cycle button.
                    if pill_button(
                        ui,
                        &format!("Theme: {}", config.theme.label()),
                        false,
                        palette,
                    )
                    .on_hover_text("Cycle Theme (Auto / Dark / Light)")
                    .clicked()
                    {
                        config.theme = config.theme.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    // Slant rhymes toggle (shown when rhyme highlighting is active).
                    if config.rhyme_scope != RhymeScope::Off
                        && pill_button(ui, "Slant", config.include_slant_rhymes, palette)
                            .on_hover_text("Include strong slant / near rhymes (e.g. down / inbound)")
                            .clicked()
                        {
                            config.include_slant_rhymes = !config.include_slant_rhymes;
                            action = StatusBarAction::ConfigChanged;
                        }

                    // Rhyme scope toggle.
                    if pill_button(
                        ui,
                        &format!("Rhymes: {}", config.rhyme_scope.label()),
                        config.rhyme_scope != RhymeScope::Off,
                        palette,
                    )
                    .on_hover_text("Cycle rhyme scope: Stanza / Document / Off (Ctrl+Shift+R)")
                    .clicked()
                    {
                        config.rhyme_scope = config.rhyme_scope.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    // Word syllable mode toggle.
                    if pill_button(
                        ui,
                        &format!("Words: {}", config.word_syllable_mode.label()),
                        config.word_syllable_mode != crate::config::WordSyllableMode::Off,
                        palette,
                    )
                    .on_hover_text("Cycle word syllables: Inline / Hover / Off (Ctrl+Shift+W)")
                    .clicked()
                    {
                        config.word_syllable_mode = config.word_syllable_mode.cycle();
                        action = StatusBarAction::ConfigChanged;
                    }

                    // Line syllable gutter toggle.
                    if pill_button(ui, "Lines", config.show_line_syllables, palette)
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

fn pill_button(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    palette: &Palette,
) -> egui::Response {
    let text_color = if active {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let bg = if active {
        palette.popup_selected_bg.gamma_multiply(0.75)
    } else {
        Color32::TRANSPARENT
    };
    let btn = egui::Button::new(egui::RichText::new(label).size(11.5).color(text_color))
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4));
    ui.add(btn)
}
