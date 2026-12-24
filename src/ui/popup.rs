use eframe::egui::{
    self, Align, Area, Color32, CornerRadius, Event, FontId, Frame, Id, Key, Layout, Modifiers,
    Order, Pos2, Rect, ScrollArea, Sense, Stroke, Vec2,
};

use crate::phonetics::overrides::CustomRhymeKind;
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
    pub target_normalized: String,
    pub is_phrase: bool,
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
    pub scroll_to_selected: bool,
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
    AdjustRank {
        word: String,
        delta: i32,
    },
    RemoveWord {
        word: String,
        global: bool,
    },
    ResetTargetOverrides,
    Cancelled,
}

/// Process keyboard navigation, live filtering, and ranking/removal shortcuts BEFORE `TextEdit`
/// runs so keys never leak into the editor buffer while open.
pub fn handle_popup_keyboard(ctx: &egui::Context, popup: &mut RhymePopupState) -> PopupOutcome {
    let filtered = popup.filtered_indices();
    let count = filtered.len();
    if count > 0 && popup.selected_idx >= count {
        popup.selected_idx = count - 1;
    }

    let selected_word = filtered
        .get(popup.selected_idx)
        .map(|&idx| popup.all_suggestions[idx].word.clone());

    let mut outcome = PopupOutcome::None;
    let mut filter_changed = false;

    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Escape) {
            outcome = PopupOutcome::Cancelled;
            return;
        }

        // User ranking shortcuts: Alt+Up ranks higher, Alt+Down ranks lower.
        if input.consume_key(Modifiers::ALT, Key::ArrowUp) {
            if let Some(word) = selected_word.clone() {
                outcome = PopupOutcome::AdjustRank { word, delta: 1 };
            }
            return;
        }
        if input.consume_key(Modifiers::ALT, Key::ArrowDown) {
            if let Some(word) = selected_word.clone() {
                outcome = PopupOutcome::AdjustRank { word, delta: -1 };
            }
            return;
        }

        // Delete removes word for this target; Shift+Delete hides word globally.
        if input.consume_key(Modifiers::SHIFT, Key::Delete) {
            if let Some(word) = selected_word.clone() {
                outcome = PopupOutcome::RemoveWord { word, global: true };
            }
            return;
        }
        if input.consume_key(Modifiers::NONE, Key::Delete) {
            if let Some(word) = selected_word.clone() {
                outcome = PopupOutcome::RemoveWord {
                    word,
                    global: false,
                };
            }
            return;
        }

        if input.consume_key(Modifiers::NONE, Key::ArrowDown) && count > 0 {
            popup.selected_idx = (popup.selected_idx + 1) % count;
            popup.scroll_to_selected = true;
        }
        if input.consume_key(Modifiers::NONE, Key::ArrowUp) && count > 0 {
            popup.selected_idx = (popup.selected_idx + count - 1) % count;
            popup.scroll_to_selected = true;
        }
        if input.consume_key(Modifiers::NONE, Key::PageDown) && count > 0 {
            popup.selected_idx = (popup.selected_idx + 6).min(count - 1);
            popup.scroll_to_selected = true;
        }
        if input.consume_key(Modifiers::NONE, Key::PageUp) && count > 0 {
            popup.selected_idx = popup.selected_idx.saturating_sub(6);
            popup.scroll_to_selected = true;
        }

        let accept = input.consume_key(Modifiers::NONE, Key::Enter)
            || input.consume_key(Modifiers::NONE, Key::Tab);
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

        if input.consume_key(Modifiers::NONE, Key::Backspace) && !popup.filter_text.is_empty() {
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
    target_override_count: usize,
    palette: &Palette,
) -> PopupOutcome {
    let mut outcome = PopupOutcome::None;
    let shift_held = ctx.input(|i| i.modifiers.shift);

    let popup_width = 348.0_f32;
    let est_height = 344.0_f32;
    let screen = ctx.content_rect();

    // Clamp popup position cleanly inside the viewport (flip above caret if near bottom).
    let mut pos = popup.anchor_pos + Vec2::new(0.0, 10.0);
    if pos.x + popup_width > screen.max.x - 12.0 {
        pos.x = (screen.max.x - popup_width - 12.0).max(12.0);
    }
    if pos.y + est_height > screen.max.y - 36.0 {
        pos.y = (popup.anchor_pos.y - est_height - 20.0).max(12.0);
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

                    // Header row: Target word + syllable count + source/reset + close button.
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
                            if target_override_count > 0
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(format!(
                                                "Reset ({target_override_count})"
                                            ))
                                            .size(10.5)
                                            .color(palette.pin_color),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(format!(
                                        "Restore custom ranks and removed rhymes for \"{}\"",
                                        popup.target_word
                                    ))
                                    .clicked()
                            {
                                outcome = PopupOutcome::ResetTargetOverrides;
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
                            .max_height(226.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (row_i, &orig_idx) in filtered.iter().enumerate() {
                                    let suggestion = &popup.all_suggestions[orig_idx];
                                    let is_selected = row_i == popup.selected_idx;

                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 27.0),
                                        Sense::hover(),
                                    );

                                    let visible_row_rect = row_rect.intersect(ui.clip_rect());
                                    let pointer_in_row = visible_row_rect.is_positive()
                                        && ui.ctx().input(|i| {
                                            i.pointer
                                                .hover_pos()
                                                .is_some_and(|p| visible_row_rect.contains(p))
                                        });
                                    if pointer_in_row && !popup.opened_this_frame {
                                        popup.selected_idx = row_i;
                                    }

                                    if is_selected {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            CornerRadius::same(5),
                                            palette.popup_selected_bg,
                                        );
                                        if popup.scroll_to_selected {
                                            if row_rect.min.y < ui.clip_rect().min.y
                                                || row_rect.max.y > ui.clip_rect().max.y
                                            {
                                                row_resp.scroll_to_me(None);
                                            }
                                            popup.scroll_to_selected = false;
                                        }
                                    }

                                    // Reserve right-side slot for inline ranking/remove controls when
                                    // hovered or selected, leaving the main left zone clickable to insert.
                                    let show_controls = is_selected || pointer_in_row;
                                    let controls_w = if show_controls { 66.0 } else { 0.0 };
                                    let accept_rect = Rect::from_min_max(
                                        row_rect.min,
                                        Pos2::new(row_rect.max.x - controls_w, row_rect.max.y),
                                    );
                                    let accept_resp = ui.interact(
                                        accept_rect,
                                        Id::new(("rhyme_row_accept", row_i)),
                                        Sense::click(),
                                    );

                                    // Word label (dimmed slightly if user-demoted, crisp vector diamond if boosted).
                                    let word_color = if suggestion.user_boost < 0 {
                                        palette.text_muted
                                    } else {
                                        palette.text_primary
                                    };
                                    let mut text_x = row_rect.min.x + 8.0;
                                    if suggestion.user_boost > 0 {
                                        let cx = text_x + 4.0;
                                        let cy = row_rect.center().y;
                                        let r = 3.5_f32;
                                        ui.painter().add(egui::Shape::convex_polygon(
                                            vec![
                                                Pos2::new(cx, cy - r),
                                                Pos2::new(cx + r, cy),
                                                Pos2::new(cx, cy + r),
                                                Pos2::new(cx - r, cy),
                                            ],
                                            palette.pin_color,
                                            Stroke::NONE,
                                        ));
                                        text_x += 12.0;
                                    }
                                    ui.painter().text(
                                        Pos2::new(text_x, row_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &suggestion.word,
                                        FontId::proportional(14.0),
                                        word_color,
                                    );

                                    // Meta badge: rhyme type + syllable count (shifted left of controls).
                                    let kind_color = if suggestion.user_boost > 0 {
                                        palette.pin_color
                                    } else {
                                        match suggestion.strength {
                                            RhymeStrength::Perfect => palette.accent,
                                            RhymeStrength::Slant => palette.text_muted,
                                        }
                                    };
                                    let meta = if suggestion.user_boost > 0 {
                                        format!(
                                            "+{} · {} · {} syl",
                                            suggestion.user_boost,
                                            suggestion.kind_label,
                                            suggestion.syllables
                                        )
                                    } else if suggestion.user_boost < 0 {
                                        format!(
                                            "{} · {} · {} syl",
                                            suggestion.user_boost,
                                            suggestion.kind_label,
                                            suggestion.syllables
                                        )
                                    } else {
                                        format!(
                                            "{} · {} syl",
                                            suggestion.kind_label, suggestion.syllables
                                        )
                                    };
                                    ui.painter().text(
                                        Pos2::new(
                                            row_rect.max.x - controls_w - 8.0,
                                            row_rect.center().y,
                                        ),
                                        egui::Align2::RIGHT_CENTER,
                                        meta,
                                        FontId::monospace(10.5),
                                        kind_color,
                                    );

                                    if accept_resp.clicked() {
                                        outcome = PopupOutcome::Accepted {
                                            word: suggestion.word.clone(),
                                            insert_mode: popup.insert_mode,
                                        };
                                    }

                                    // Inline mini buttons: ↑ (rank higher), ↓ (rank lower), × (remove).
                                    if show_controls {
                                        let btn_w = 20.0;
                                        let btn_h = 20.0;
                                        let cy = row_rect.center().y;
                                        let base_x = row_rect.max.x - 64.0;

                                        let up_rect = Rect::from_center_size(
                                            Pos2::new(base_x + 10.0, cy),
                                            Vec2::new(btn_w, btn_h),
                                        );
                                        let dn_rect = Rect::from_center_size(
                                            Pos2::new(base_x + 31.0, cy),
                                            Vec2::new(btn_w, btn_h),
                                        );
                                        let rm_rect = Rect::from_center_size(
                                            Pos2::new(base_x + 52.0, cy),
                                            Vec2::new(btn_w, btn_h),
                                        );

                                        if tiny_row_action(
                                            ui,
                                            up_rect,
                                            Id::new(("rhyme_up", row_i)),
                                            RowIcon::UpArrow,
                                            palette.pin_color,
                                            palette,
                                            "Rank higher (Alt+Up)",
                                        ) {
                                            outcome = PopupOutcome::AdjustRank {
                                                word: suggestion.word.clone(),
                                                delta: 1,
                                            };
                                        }
                                        if tiny_row_action(
                                            ui,
                                            dn_rect,
                                            Id::new(("rhyme_dn", row_i)),
                                            RowIcon::DownArrow,
                                            palette.accent,
                                            palette,
                                            "Rank lower (Alt+Down)",
                                        ) {
                                            outcome = PopupOutcome::AdjustRank {
                                                word: suggestion.word.clone(),
                                                delta: -1,
                                            };
                                        }
                                        let rm_tip = format!(
                                            "Remove \"{}\" from \"{}\" (Del)\nShift+Click or Shift+Del to hide globally",
                                            suggestion.word, popup.target_word
                                        );
                                        if tiny_row_action(
                                            ui,
                                            rm_rect,
                                            Id::new(("rhyme_rm", row_i)),
                                            RowIcon::CloseX,
                                            Color32::from_rgb(232, 118, 112),
                                            palette,
                                            &rm_tip,
                                        ) {
                                            outcome = PopupOutcome::RemoveWord {
                                                word: suggestion.word.clone(),
                                                global: shift_held,
                                            };
                                        }
                                    }
                                }
                            });
                    }

                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(
                        egui::RichText::new(
                            "Enter insert · Alt+Up/Down rank · Del remove · Shift+Del hide all",
                        )
                        .size(10.0)
                        .color(palette.text_muted),
                    );
                });
        });

    // Press outside the popup cancels cleanly (checking press, not release, avoids stray MouseUp dismissal).
    if !popup.opened_this_frame {
        let pressed_outside = ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area_resp.response.rect.contains(p))
        });
        if pressed_outside && matches!(outcome, PopupOutcome::None) {
            outcome = PopupOutcome::Cancelled;
        }
    }
    popup.opened_this_frame = false;

    outcome
}

#[derive(Clone, Copy)]
enum RowIcon {
    UpArrow,
    DownArrow,
    CloseX,
}

fn tiny_row_action(
    ui: &mut egui::Ui,
    rect: Rect,
    id: Id,
    icon: RowIcon,
    hover_color: Color32,
    palette: &Palette,
    tooltip: &str,
) -> bool {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_text(tooltip);
    let color = if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            palette.canvas_bg.gamma_multiply(0.85),
        );
        hover_color
    } else {
        palette.text_muted
    };

    let c = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    match icon {
        RowIcon::UpArrow => {
            // Crisp upward arrow: stem + chevron head (never depends on font Unicode glyphs).
            ui.painter()
                .line_segment([Pos2::new(c.x, c.y + 4.0), Pos2::new(c.x, c.y - 4.0)], stroke);
            ui.painter()
                .line_segment([Pos2::new(c.x - 3.5, c.y - 0.5), Pos2::new(c.x, c.y - 4.0)], stroke);
            ui.painter()
                .line_segment([Pos2::new(c.x + 3.5, c.y - 0.5), Pos2::new(c.x, c.y - 4.0)], stroke);
        }
        RowIcon::DownArrow => {
            // Crisp downward arrow: stem + chevron head.
            ui.painter()
                .line_segment([Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)], stroke);
            ui.painter()
                .line_segment([Pos2::new(c.x - 3.5, c.y + 0.5), Pos2::new(c.x, c.y + 4.0)], stroke);
            ui.painter()
                .line_segment([Pos2::new(c.x + 3.5, c.y + 0.5), Pos2::new(c.x, c.y + 4.0)], stroke);
        }
        RowIcon::CloseX => {
            let r = 3.5_f32;
            ui.painter().line_segment(
                [Pos2::new(c.x - r, c.y - r), Pos2::new(c.x + r, c.y + r)],
                stroke,
            );
            ui.painter().line_segment(
                [Pos2::new(c.x + r, c.y - r), Pos2::new(c.x - r, c.y + r)],
                stroke,
            );
        }
    }

    resp.clicked()
}

/// Relationship between the right-clicked word and the currently pinned target word.
#[derive(Debug, Clone)]
pub struct PinnedWordRelation {
    pub pinned_raw: String,
    pub currently_rhymes: bool,
    pub suggested_kind: CustomRhymeKind,
}

/// Right-click context menu for any word in the document (never moves the caret).
#[derive(Debug, Clone)]
pub struct WordContextMenu {
    pub word_idx: usize,
    pub raw_word: String,
    pub syllables: usize,
    pub stress_display: Option<String>,
    pub pinned_relation: Option<PinnedWordRelation>,
    pub screen_pos: Pos2,
    pub opened_this_frame: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum ContextMenuAction {
    None,
    SuggestRhymesAtCaret,
    TogglePin,
    AddCustomRhyme(CustomRhymeKind),
    RemoveRhymePair,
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
    let menu_w = if menu.pinned_relation.is_some() {
        288.0_f32
    } else {
        256.0_f32
    };
    let est_h = if menu.pinned_relation.is_some() {
        166.0_f32
    } else {
        130.0_f32
    };
    let mut pos = menu.screen_pos + Vec2::new(2.0, 2.0);
    if pos.x + menu_w > screen.max.x - 10.0 {
        pos.x = (screen.max.x - menu_w - 10.0).max(10.0);
    }
    if pos.y + est_h > screen.max.y - 30.0 {
        pos.y = (screen.max.y - est_h - 10.0).max(10.0);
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
                    if menu_row_button(ui, &suggest_label, palette.text_primary, palette) {
                        action = ContextMenuAction::SuggestRhymesAtCaret;
                    }

                    let pin_label = if is_pinned {
                        format!("Unpin \"{}\" (Alt+Click)", menu.raw_word)
                    } else {
                        format!("Pin \"{}\" as target (Alt+Click)", menu.raw_word)
                    };
                    if menu_row_button(ui, &pin_label, palette.text_primary, palette) {
                        action = ContextMenuAction::TogglePin;
                    }

                    if let Some(rel) = &menu.pinned_relation {
                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);
                        if rel.currently_rhymes {
                            let label = format!(
                                "Remove \"{}\" from \"{}\" rhymes",
                                menu.raw_word, rel.pinned_raw
                            );
                            if menu_row_button(
                                ui,
                                &label,
                                Color32::from_rgb(232, 118, 112),
                                palette,
                            ) {
                                action = ContextMenuAction::RemoveRhymePair;
                            }
                        } else {
                            let label = format!(
                                "Add \"{}\" as {} rhyme for \"{}\"",
                                menu.raw_word,
                                rel.suggested_kind.label(),
                                rel.pinned_raw
                            );
                            if menu_row_button(ui, &label, palette.pin_color, palette) {
                                action = ContextMenuAction::AddCustomRhyme(rel.suggested_kind);
                            }
                        }
                    }
                });
        });

    if !menu.opened_this_frame {
        // Dismiss only on a *new* mouse press outside the menu, never on the MouseUp release
        // of the right-click that just opened it!
        let pressed_outside = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed())
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area_resp.response.rect.contains(p))
        });
        if pressed_outside && matches!(action, ContextMenuAction::None) {
            action = ContextMenuAction::Close;
        }
    }
    menu.opened_this_frame = false;

    action
}

fn menu_row_button(
    ui: &mut egui::Ui,
    label: &str,
    text_color: Color32,
    palette: &Palette,
) -> bool {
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
        text_color,
    );
    resp.clicked()
}

/// Anchor helper to guarantee a valid screen rect even when caret rect is unavailable.
pub fn fallback_anchor(ctx: &egui::Context, caret_rect: Option<Rect>) -> Pos2 {
    if let Some(r) = caret_rect {
        Pos2::new(r.min.x, r.max.y)
    } else {
        let screen = ctx.content_rect();
        Pos2::new(screen.center().x - 160.0, screen.min.y + 120.0)
    }
}
