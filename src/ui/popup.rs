use eframe::egui::{
    self, Align, Area, Color32, CornerRadius, Event, FontId, Frame, Id, Key, Layout, Order, Pos2,
    Rect, ScrollArea, Sense, Stroke, Vec2,
};

use crate::phonetics::rhymes::{RhymeStrength, RhymeSuggestion};
use crate::theme::Palette;

/// How accepting a rhyme suggestion modifies the document buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertMode {
    /// Insert at the saved caret position without moving/replacing the target word elsewhere.
    InsertAtCaret { caret_char: usize },
    /// Replace the word currently under/touching the caret.
    ReplaceWord {
        char_start: usize,
        char_end: usize,
    },
}

/// State of the IntelliSense-style rhyme suggestion popup.
#[derive(Debug, Clone)]
pub struct RhymePopupState {
    pub target_word: String,
    pub target_syllables: usize,
    pub target_stress: Option<String>,
    pub source_label: &'static str,
    pub insert_mode: InsertMode,
    pub anchor_pos: Pos2,
    pub all_suggestions: Vec<RhymeSuggestion>,
    pub filter_text: String,
    /// `None` = All, `Some(1)` = 1 syl, `Some(2)` = 2 syl, `Some(3)` = 3 syl, `Some(4)` = 4+ syl.
    pub syllable_filter: Option<usize>,
    pub selected_idx: usize,
    pub opened_this_frame: bool,
}

impl RhymePopupState {
    pub fn filtered_indices(&self) -> Vec<usize> {
        let needle = self.filter_text.trim().to_ascii_lowercase();
        self.all_suggestions
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let matches_text = needle.is_empty() || s.word.contains(&needle);
                let matches_syl = match self.syllable_filter {
                    None => true,
                    Some(4) => s.syllables >= 4,
                    Some(n) => s.syllables == n,
                };
                matches_text && matches_syl
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// Outcome of rendering/handling the rhyme suggestion popup for a frame.
#[derive(Debug, Clone)]
pub enum PopupOutcome {
    None,
    Accepted {
        word: String,
        insert_mode: InsertMode,
    },
    Cancelled,
}

/// Process keyboard navigation & live filtering BEFORE `TextEdit` runs so keys like
/// Up/Down/Enter/Tab/Escape and filter typing never leak into the editor buffer while open.
pub fn handle_popup_keyboard(ctx: &egui::Context, popup: &mut RhymePopupState) -> PopupOutcome {
    let filtered = popup.filtered_indices();
    let count = filtered.len();
    if count > 0 && popup.selected_idx >= count {
        popup.selected_idx = count - 1;
    }

    let mut outcome = PopupOutcome::None;
    let mut filter_changed = false;

    ctx.input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
            outcome = PopupOutcome::Cancelled;
            return;
        }
        if input.consume_key(egui::Modifiers::NONE, Key::ArrowDown) && count > 0 {
            popup.selected_idx = (popup.selected_idx + 1) % count;
        }
        if input.consume_key(egui::Modifiers::NONE, Key::ArrowUp) && count > 0 {
            popup.selected_idx = (popup.selected_idx + count - 1) % count;
        }
        if input.consume_key(egui::Modifiers::NONE, Key::PageDown) && count > 0 {
            popup.selected_idx = (popup.selected_idx + 6).min(count - 1);
        }
        if input.consume_key(egui::Modifiers::NONE, Key::PageUp) && count > 0 {
            popup.selected_idx = popup.selected_idx.saturating_sub(6);
        }

        let accept = input.consume_key(egui::Modifiers::NONE, Key::Enter)
            || input.consume_key(egui::Modifiers::NONE, Key::Tab);
        if accept {
            if let Some(&orig_idx) = filtered.get(popup.selected_idx) {
                outcome = PopupOutcome::Accepted {
                    word: popup.all_suggestions[orig_idx].word.clone(),
                    insert_mode: popup.insert_mode,
                };
            } else {
                outcome = PopupOutcome::Cancelled;
            }
            return;
        }

        if input.consume_key(egui::Modifiers::NONE, Key::Backspace) && !popup.filter_text.is_empty()
        {
            popup.filter_text.pop();
            filter_changed = true;
        }

        // Capture printable letters typed while popup is open to live-filter suggestions.
        if !popup.opened_this_frame {
            input.events.retain(|ev| match ev {
                Event::Text(txt) => {
                    let mut consumed = false;
                    for ch in txt.chars() {
                        if ch.is_ascii_alphabetic() || ch == '\'' || ch == '-' {
                            popup.filter_text.push(ch.to_ascii_lowercase());
                            filter_changed = true;
                            consumed = true;
                        }
                    }
                    !consumed
                }
                _ => true,
            });
        }
    });

    if filter_changed {
        popup.selected_idx = 0;
    }

    outcome
}

/// Render the floating rhyme suggestion popup card anchored near the caret.
pub fn show_rhyme_popup(
    ctx: &egui::Context,
    popup: &mut RhymePopupState,
    palette: &Palette,
) -> PopupOutcome {
    let mut outcome = PopupOutcome::None;

    let popup_width = 300.0_f32;
    let est_height = 330.0_f32;
    let screen = ctx.content_rect();

    // Clamp popup position cleanly inside the viewport (flip above caret if near bottom).
    let mut pos = popup.anchor_pos + Vec2::new(0.0, 8.0);
    if pos.x + popup_width > screen.max.x - 12.0 {
        pos.x = (screen.max.x - popup_width - 12.0).max(12.0);
    }
    if pos.y + est_height > screen.max.y - 36.0 {
        pos.y = (popup.anchor_pos.y - est_height - 16.0).max(12.0);
    }

    let area_resp = Area::new(Id::new("syllarhyme_suggestion_popup"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(palette.popup_bg)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(popup_width);

                    // Header row: Target word + source badge + close button.
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Rhymes for \"{}\"", popup.target_word))
                                .strong()
                                .size(14.0)
                                .color(palette.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(format!("{} syl", popup.target_syllables))
                                .size(11.5)
                                .color(palette.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("×")
                                            .size(14.0)
                                            .color(palette.text_muted),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                outcome = PopupOutcome::Cancelled;
                            }
                            ui.label(
                                egui::RichText::new(popup.source_label)
                                    .size(10.5)
                                    .color(palette.text_muted),
                            );
                        });
                    });

                    if let Some(stress) = &popup.target_stress {
                        ui.label(
                            egui::RichText::new(stress)
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                    }

                    ui.add_space(4.0);

                    // Syllable filter chips + live typed filter indicator.
                    ui.horizontal(|ui| {
                        for (label, val) in [
                            ("All", None),
                            ("1", Some(1)),
                            ("2", Some(2)),
                            ("3", Some(3)),
                            ("4+", Some(4)),
                        ] {
                            let active = popup.syllable_filter == val;
                            let btn = egui::Button::new(
                                egui::RichText::new(label).size(11.0).color(if active {
                                    palette.text_primary
                                } else {
                                    palette.text_muted
                                }),
                            )
                            .fill(if active {
                                palette.popup_selected_bg
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    palette.accent.gamma_multiply(0.6)
                                } else {
                                    palette.hairline
                                },
                            ))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() {
                                popup.syllable_filter = val;
                                popup.selected_idx = 0;
                            }
                        }

                        if !popup.filter_text.is_empty() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(format!("/{}", popup.filter_text))
                                        .monospace()
                                        .size(11.5)
                                        .color(palette.pin_color),
                                );
                            });
                        }
                    });

                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);

                    let filtered = popup.filtered_indices();
                    if filtered.is_empty() {
                        ui.add_space(16.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No matching rhymes")
                                    .size(12.5)
                                    .color(palette.text_muted),
                            );
                        });
                        ui.add_space(16.0);
                    } else {
                        ScrollArea::vertical()
                            .max_height(220.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (row_i, &orig_idx) in filtered.iter().enumerate() {
                                    let suggestion = &popup.all_suggestions[orig_idx];
                                    let is_selected = row_i == popup.selected_idx;

                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 26.0),
                                        Sense::click(),
                                    );

                                    if resp.hovered() && !popup.opened_this_frame {
                                        popup.selected_idx = row_i;
                                    }

                                    if is_selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(5),
                                            palette.popup_selected_bg,
                                        );
                                        if resp.rect.min.y < ui.clip_rect().min.y
                                            || resp.rect.max.y > ui.clip_rect().max.y
                                        {
                                            resp.scroll_to_me(None);
                                        }
                                    }

                                    // Left: suggested word.
                                    ui.painter().text(
                                        Pos2::new(rect.min.x + 8.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &suggestion.word,
                                        FontId::proportional(14.0),
                                        palette.text_primary,
                                    );

                                    // Right: quality tag + syllable count.
                                    let kind_color = match suggestion.strength {
                                        RhymeStrength::Perfect => palette.accent,
                                        RhymeStrength::Slant => palette.text_muted,
                                    };
                                    let meta = format!(
                                        "{}  ·  {} syl",
                                        suggestion.kind_label, suggestion.syllables
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.max.x - 8.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        meta,
                                        FontId::monospace(11.0),
                                        kind_color,
                                    );

                                    if resp.clicked() {
                                        outcome = PopupOutcome::Accepted {
                                            word: suggestion.word.clone(),
                                            insert_mode: popup.insert_mode,
                                        };
                                    }
                                }
                            });
                    }

                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(
                        egui::RichText::new("↑↓ move · Enter/Tab insert · type to filter · Esc cancel")
                            .size(10.5)
                            .color(palette.text_muted),
                    );
                });
        });

    // Click outside the popup cancels cleanly.
    if !popup.opened_this_frame {
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area_resp.response.rect.contains(p))
        });
        if clicked_outside && matches!(outcome, PopupOutcome::None) {
            outcome = PopupOutcome::Cancelled;
        }
    }
    popup.opened_this_frame = false;

    outcome
}

/// Right-click context menu for any word in the document (never moves the caret).
#[derive(Debug, Clone)]
pub struct WordContextMenu {
    pub word_idx: usize,
    pub raw_word: String,
    pub syllables: usize,
    pub stress_display: Option<String>,
    pub screen_pos: Pos2,
    pub opened_this_frame: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum ContextMenuAction {
    None,
    SuggestRhymesAtCaret,
    TogglePin,
    Close,
}

pub fn show_word_context_menu(
    ctx: &egui::Context,
    menu: &mut WordContextMenu,
    is_pinned: bool,
    palette: &Palette,
) -> ContextMenuAction {
    let mut action = ContextMenuAction::None;
    let screen = ctx.content_rect();
    let menu_w = 240.0_f32;
    let mut pos = menu.screen_pos + Vec2::new(2.0, 2.0);
    if pos.x + menu_w > screen.max.x - 10.0 {
        pos.x = (screen.max.x - menu_w - 10.0).max(10.0);
    }
    if pos.y + 130.0 > screen.max.y - 30.0 {
        pos.y = (screen.max.y - 140.0).max(10.0);
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        return ContextMenuAction::Close;
    }

    let area_resp = Area::new(Id::new("syllarhyme_word_context_menu"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(palette.popup_bg)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(menu_w);

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(&menu.raw_word)
                                .strong()
                                .size(13.0)
                                .color(palette.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(format!("{} syl", menu.syllables))
                                .size(11.5)
                                .color(palette.accent),
                        );
                        if let Some(stress) = &menu.stress_display {
                            ui.label(
                                egui::RichText::new(stress)
                                    .size(11.0)
                                    .color(palette.text_muted),
                            );
                        }
                    });

                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);

                    let suggest_label =
                        format!("Suggest rhymes for \"{}\" (at cursor)", menu.raw_word);
                    if menu_row_button(ui, &suggest_label, palette) {
                        action = ContextMenuAction::SuggestRhymesAtCaret;
                    }

                    let pin_label = if is_pinned {
                        format!("Unpin \"{}\"", menu.raw_word)
                    } else {
                        format!("Pin \"{}\" as target (Ctrl+Space)", menu.raw_word)
                    };
                    if menu_row_button(ui, &pin_label, palette) {
                        action = ContextMenuAction::TogglePin;
                    }
                });
        });

    if !menu.opened_this_frame {
        let clicked_outside = ctx.input(|i| {
            (i.pointer.primary_clicked() || i.pointer.secondary_clicked())
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area_resp.response.rect.contains(p))
        });
        if clicked_outside && matches!(action, ContextMenuAction::None) {
            action = ContextMenuAction::Close;
        }
    }
    menu.opened_this_frame = false;

    action
}

fn menu_row_button(ui: &mut egui::Ui, label: &str, palette: &Palette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), palette.popup_selected_bg);
    }
    ui.painter().text(
        Pos2::new(rect.min.x + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        palette.text_primary,
    );
    resp.clicked()
}

/// Anchor helper to guarantee a valid screen rect even when caret rect is unavailable.
pub fn fallback_anchor(ctx: &egui::Context, caret_rect: Option<Rect>) -> Pos2 {
    if let Some(r) = caret_rect {
        Pos2::new(r.min.x, r.max.y)
    } else {
        let screen = ctx.content_rect();
        Pos2::new(screen.center().x - 150.0, screen.min.y + 120.0)
    }
}
