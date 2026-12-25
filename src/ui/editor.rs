use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Event, FontFamily, FontId, Galley, Id,
    PointerButton, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Vec2,
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
};

use crate::config::{AppConfig, WordSyllableMode};
use crate::phonetics::rhymes::RhymeStrength;
use crate::phonetics::tokenizer::bracket_byte_ranges;
use crate::phonetics::{AnalyzedWord, DocumentAnalysis};
use crate::theme::{LoadedEditorFonts, Palette};
use crate::ui::minimap::{MinimapInput, RIGHT_RAIL_WIDTH, show_minimap_and_scrollbar};

/// Events emitted by the editor canvas for the app state to handle.
#[derive(Debug, Clone)]
pub enum EditorAction {
    /// Right-clicked a word without moving the caret.
    OpenContextMenu { word_idx: usize, screen_pos: Pos2 },
    /// Alt+Clicked or Middle-Clicked a word to pin/unpin it without moving the caret.
    TogglePinWord(usize),
}

/// Visual layout geometry for a single word across one or more wrapped rows.
struct WordSpanRect {
    word_idx: usize,
    /// Full bounding rect(s) of the word's text on screen (usually 1 rect; >1 if mid-word wrapped).
    segments: Vec<WordSegment>,
}

struct WordSegment {
    rect: Rect,
    baseline_y: f32,
}

/// Output from rendering the editor canvas for one frame.
pub struct EditorFrameResult {
    pub editor_id: Id,
    pub editor_rect: Rect,
    pub text_changed: bool,
    pub caret_range: Option<CCursorRange>,
    pub caret_screen_rect: Option<Rect>,
    pub caret_moved: bool,
    pub actions: Vec<EditorAction>,
}

/// Render the distraction-free editor canvas, syllable gutter, word syllable badges,
/// rhyme underlines, and crisp glyph-height caret.
#[allow(clippy::too_many_arguments)]
pub fn show_editor(
    ui: &mut egui::Ui,
    text: &mut String,
    analysis: &DocumentAnalysis,
    config: &AppConfig,
    loaded_fonts: &LoadedEditorFonts,
    palette: &Palette,
    pinned_word_idx: Option<usize>,
    last_caret: Option<CCursorRange>,
    last_editor_rect: Option<Rect>,
    last_caret_activity: f64,
    pending_caret: &mut Option<CCursorRange>,
    request_focus: &mut bool,
    popup_open: bool,
) -> EditorFrameResult {
    let editor_id = ui.make_persistent_id("syllarhyme_main_editor");
    let mut actions = Vec::new();
    let mut text_changed = false;
    let mut caret_range = last_caret;
    let mut caret_screen_rect = None;
    let mut editor_rect = last_editor_rect.unwrap_or(Rect::NOTHING);

    let font_size = config.font_size;
    let font_id = FontId::new(font_size, loaded_fonts.resolve_family(config.font_family));
    let line_height = match config.word_syllable_mode {
        WordSyllableMode::Inline => (font_size * 1.98).round(),
        WordSyllableMode::Hover | WordSyllableMode::Off => (font_size * 1.56).round(),
    };

    // Centered Omawrite-style writing sheet with generous breathing room, leaving the right
    // edge clear for the VS Code / Kate style minimap + vertical scrollbar rail.
    let full_rect = ui.available_rect_before_wrap();
    let show_rail = full_rect.width() >= 420.0;
    let rail_width = if show_rail { RIGHT_RAIL_WIDTH } else { 0.0 };
    let editor_region_rect = Rect::from_min_max(
        full_rect.min,
        Pos2::new((full_rect.max.x - rail_width).max(full_rect.min.x), full_rect.max.y),
    );
    let rail_rect = Rect::from_min_max(
        Pos2::new(editor_region_rect.max.x, full_rect.min.y),
        full_rect.max,
    );

    let available_width = editor_region_rect.width();
    let max_sheet_width = 860.0_f32;
    let side_margin = ((available_width - max_sheet_width) * 0.5).max(20.0);
    let gutter_width = if config.show_line_syllables { 46.0 } else { 0.0 };
    let gutter_gap = if config.show_line_syllables { 14.0 } else { 0.0 };

    // Track active Alt+Click / Right-Click / Middle-Click pointer gestures across press->release
    // frames (even if Alt is released before the mouse button!) so TextEdit never moves the caret.
    let gesture_id = Id::new("syllarhyme_special_pointer_gesture");
    let mut special_gesture_active: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(gesture_id).unwrap_or(false));

    // Native multi-click tracker so double-clicking a word (including contractions like `don't`
    // and hyphenated words like `twenty-six`) and triple-clicking a line work 100% reliably
    // immediately on MouseDown without micro-drags cancelling the selection.
    let multi_click_id = Id::new("syllarhyme_multi_click_state");
    let mut multi_click: MultiClickState = ui
        .ctx()
        .data(|d| d.get_temp::<MultiClickState>(multi_click_id).unwrap_or_default());

    let mut intercepted_right_click: Option<Pos2> = None;
    let mut intercepted_pin_click: Option<Pos2> = None;
    let mut intercepted_multi_click: Option<(Pos2, u8)> = None;
    let mut pointer_caret_suppressed = false;
    let mut multi_click_suppress = false;
    let mut primary_still_down = false;

    if let Some(prev_rect) = last_editor_rect {
        let hit_zone = prev_rect.expand(12.0);
        ui.ctx().input_mut(|input| {
            let now = input.time;
            primary_still_down = input.pointer.primary_down();

            let holding_special = input.pointer.secondary_down()
                || input.pointer.button_down(PointerButton::Middle)
                || (input.modifiers.alt && input.pointer.primary_down());
            if holding_special
                && input
                    .pointer
                    .interact_pos()
                    .or(input.pointer.hover_pos())
                    .is_some_and(|p| hit_zone.contains(p))
            {
                pointer_caret_suppressed = true;
                special_gesture_active = true;
            }

            if special_gesture_active {
                pointer_caret_suppressed = true;
            }

            if multi_click.anchor_selection.is_some() {
                multi_click_suppress = true;
            }

            input.events.retain(|ev| match ev {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } if hit_zone.contains(*pos)
                    || special_gesture_active
                    || multi_click.anchor_selection.is_some() =>
                {
                    match button {
                        PointerButton::Secondary => {
                            if *pressed && hit_zone.contains(*pos) {
                                intercepted_right_click = Some(*pos);
                                special_gesture_active = true;
                                multi_click.click_count = 0;
                                multi_click.anchor_selection = None;
                            } else if !*pressed {
                                special_gesture_active = false;
                            }
                            pointer_caret_suppressed = true;
                            false
                        }
                        PointerButton::Middle if !popup_open => {
                            if *pressed && hit_zone.contains(*pos) {
                                intercepted_pin_click = Some(*pos);
                                special_gesture_active = true;
                                multi_click.click_count = 0;
                                multi_click.anchor_selection = None;
                            } else if !*pressed {
                                special_gesture_active = false;
                            }
                            pointer_caret_suppressed = true;
                            false
                        }
                        PointerButton::Primary
                            if (modifiers.alt || special_gesture_active) && !popup_open =>
                        {
                            if *pressed && modifiers.alt && hit_zone.contains(*pos) {
                                intercepted_pin_click = Some(*pos);
                                special_gesture_active = true;
                                multi_click.click_count = 0;
                                multi_click.anchor_selection = None;
                            } else if !*pressed {
                                special_gesture_active = false;
                            }
                            pointer_caret_suppressed = true;
                            false
                        }
                        PointerButton::Primary if !popup_open => {
                            if *pressed
                                && hit_zone.contains(*pos)
                                && !modifiers.shift
                                && !modifiers.ctrl
                                && !modifiers.command
                            {
                                let within_window = (now - multi_click.last_time) <= 0.45
                                    && pos.distance(multi_click.last_pos) <= 8.0;
                                multi_click.click_count = if within_window {
                                    if multi_click.click_count >= 3 {
                                        1
                                    } else {
                                        multi_click.click_count + 1
                                    }
                                } else {
                                    1
                                };
                                multi_click.last_time = now;
                                multi_click.last_pos = *pos;

                                if multi_click.click_count >= 2 {
                                    intercepted_multi_click =
                                        Some((*pos, multi_click.click_count));
                                    multi_click_suppress = true;
                                    return false;
                                }
                                multi_click.anchor_selection = None;
                                true
                            } else if !*pressed
                                && (multi_click.anchor_selection.is_some()
                                    || intercepted_multi_click.is_some())
                            {
                                // Swallow MouseUp of our native double/triple-click so TextEdit
                                // doesn't collapse or overwrite the word/line selection.
                                multi_click_suppress = true;
                                false
                            } else {
                                true
                            }
                        }
                        _ => true,
                    }
                }
                _ => true,
            });

            if !input.pointer.any_down() {
                special_gesture_active = false;
            }
        });
    } else {
        special_gesture_active = false;
        multi_click.anchor_selection = None;
    }

    ui.ctx()
        .data_mut(|d| d.insert_temp(gesture_id, special_gesture_active));

    let pointer_pos = ui
        .ctx()
        .input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));

    let top_padding = 28.0_f32;
    let mut laid_out_galley: Option<std::sync::Arc<Galley>> = None;
    let mut laid_out_editor_width = 160.0_f32;

    let mut editor_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(editor_region_rect)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    editor_ui.set_clip_rect(editor_region_rect);

    // Temporarily apply user's `scroll_speed` multiplier to vertical scroll inputs while
    // the main editor ScrollArea runs (whenever the pointer is directly over the editor canvas,
    // even if the Settings modal is open elsewhere on screen so users can live-test scroll speed!),
    // then restore them immediately so minimap/scrollbar/modals aren't double-scaled.
    let mut saved_scroll: Option<(Vec2, Vec2)> = None;
    let wheel_ptr = ui
        .ctx()
        .input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
    let editor_layer = ui.layer_id();
    let pointer_on_editor = wheel_ptr.is_some_and(|p| {
        editor_region_rect.contains(p)
            && ui.ctx().layer_id_at(p).is_none_or(|l| l == editor_layer)
    });
    if (config.scroll_speed - 1.0).abs() > 0.01 && pointer_on_editor {
        ui.ctx().input_mut(|i| {
            saved_scroll = Some((i.smooth_scroll_delta, i.raw_scroll_delta));
            i.smooth_scroll_delta.y *= config.scroll_speed;
            i.raw_scroll_delta.y *= config.scroll_speed;
        });
    }

    let scroll_out = ScrollArea::vertical()
        .id_salt("syllarhyme_editor_scroll")
        .auto_shrink([false, false])
        .scroll_bar_visibility(if show_rail {
            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        } else {
            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        })
        .show(&mut editor_ui, |ui| {
            ui.add_space(top_padding);

            let content_width = (ui.available_width() - side_margin * 2.0).max(220.0);
            let editor_width = (content_width - gutter_width - gutter_gap).max(160.0);
            laid_out_editor_width = editor_width;

            ui.horizontal_top(|ui| {
                ui.add_space(side_margin);

                // Reserve gutter strip on the left; we paint into it after layout using exact
                // Galley row Y coordinates so counts align even with soft wrapping.
                let gutter_rect = if config.show_line_syllables {
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(gutter_width, ui.available_height().max(400.0)),
                        Sense::hover(),
                    );
                    ui.add_space(gutter_gap);
                    Some(rect)
                } else {
                    None
                };

                // Custom layouter sets our exact font, color, valign::TOP, and line height,
                // while subtly muting `[...]` lyric section tags like `[Verse 1]` / `[Chorus]`.
                let text_color = palette.text_primary;
                let tag_color = palette.text_muted;
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = wrap_width;
                    let normal_fmt = TextFormat {
                        font_id: font_id.clone(),
                        color: text_color,
                        line_height: Some(line_height),
                        valign: Align::TOP,
                        ..Default::default()
                    };
                    let tag_fmt = TextFormat {
                        font_id: font_id.clone(),
                        color: tag_color,
                        line_height: Some(line_height),
                        valign: Align::TOP,
                        ..Default::default()
                    };

                    let full = buf.as_str();
                    for (idx, raw_line) in full.split('\n').enumerate() {
                        if idx > 0 {
                            job.append("\n", 0.0, normal_fmt.clone());
                        }
                        let brackets = bracket_byte_ranges(raw_line);
                        if brackets.is_empty() {
                            job.append(raw_line, 0.0, normal_fmt.clone());
                        } else {
                            let mut pos = 0usize;
                            for r in brackets {
                                if r.start > pos {
                                    job.append(&raw_line[pos..r.start], 0.0, normal_fmt.clone());
                                }
                                job.append(&raw_line[r.start..r.end], 0.0, tag_fmt.clone());
                                pos = r.end;
                            }
                            if pos < raw_line.len() {
                                job.append(&raw_line[pos..], 0.0, normal_fmt.clone());
                            }
                        }
                    }
                    ui.fonts_mut(|f| f.layout_job(job))
                };

                let min_rows = ((ui.available_height() / line_height).ceil() as usize).max(18);

                // Suppress TextEdit's built-in tall line_height cursor AND its internal blink
                // timer (so it never schedules background repaints while hidden on another
                // Wayland workspace!). We paint our own glyph-height caret below.
                // Also disable pointer interactivity on TextEdit during Right/Alt/Middle clicks or
                // while popups are open so TextEdit never moves the caret or flashes a selection.
                let editor_interactive =
                    !pointer_caret_suppressed && !multi_click_suppress && !popup_open;
                let mut output = ui
                    .scope(|ui| {
                        ui.visuals_mut().text_cursor.stroke = Stroke::NONE;
                        ui.visuals_mut().text_cursor.blink = false;
                        TextEdit::multiline(text)
                            .id(editor_id)
                            .interactive(editor_interactive)
                            .frame(false)
                            .margin(egui::Margin::ZERO)
                            .desired_width(editor_width)
                            .desired_rows(min_rows)
                            .hint_text(
                                egui::RichText::new("Start writing...")
                                    .font(font_id.clone())
                                    .color(palette.text_muted.gamma_multiply(0.55)),
                            )
                            .layouter(&mut layouter)
                            .show(ui)
                    })
                    .inner;

                editor_rect = output.response.rect;
                laid_out_galley = Some(output.galley.clone());

                if (pointer_caret_suppressed || multi_click_suppress) && !popup_open {
                    // Keep keyboard focus on the editor after Alt/Middle pin or double/triple-click.
                    *request_focus = true;
                }
                if *request_focus && editor_interactive {
                    output.response.request_focus();
                    *request_focus = false;
                }

                let mut state_modified = false;

                // Compute screen-space rects for every analyzed word from the laid-out Galley.
                let word_rects = compute_word_rects(&output.galley, output.galley_pos, analysis);

                // Apply any programmatically requested caret placement (e.g. after inserting a rhyme
                // or undo/redo), native double/triple-click (+ drag) selection, or pointer-pin lock.
                if let Some(target_range) = pending_caret.take() {
                    output.state.cursor.set_char_range(Some(target_range));
                    output.cursor_range = Some(target_range);
                    multi_click.anchor_selection = None;
                    multi_click.active_selection = None;
                    state_modified = true;
                } else if let Some((click_pos, count)) = intercepted_multi_click {
                    if let Some((start, end)) = select_bounds_for_multi_click(
                        &output.galley,
                        output.galley_pos,
                        &word_rects,
                        analysis,
                        click_pos,
                        count,
                        false,
                    ) {
                        let sel = CCursorRange::two(CCursor::new(start), CCursor::new(end));
                        output.state.cursor.set_char_range(Some(sel));
                        output.cursor_range = Some(sel);
                        state_modified = true;
                        if primary_still_down {
                            multi_click.anchor_selection = Some((start, end));
                            multi_click.active_selection = Some(sel);
                            multi_click.drag_granularity = count;
                        } else {
                            multi_click.anchor_selection = None;
                            multi_click.active_selection = None;
                        }
                        ui.ctx().request_repaint();
                    }
                } else if let Some(anchor) = multi_click.anchor_selection {
                    let drag_pos = ui
                        .ctx()
                        .input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()));
                    let extended = drag_pos
                        .and_then(|pos| {
                            select_bounds_for_multi_click(
                                &output.galley,
                                output.galley_pos,
                                &word_rects,
                                analysis,
                                pos,
                                multi_click.drag_granularity,
                                true,
                            )
                        })
                        .map(|cur| extend_multi_click_range(anchor, cur))
                        .or(multi_click.active_selection)
                        .unwrap_or_else(|| {
                            CCursorRange::two(CCursor::new(anchor.0), CCursor::new(anchor.1))
                        });

                    output.state.cursor.set_char_range(Some(extended));
                    output.cursor_range = Some(extended);
                    multi_click.active_selection = Some(extended);
                    state_modified = true;

                    // Keep the dragged selection endpoint scrolled into view across long docs.
                    if primary_still_down {
                        let head_rect = compute_glyph_caret_rect(
                            &output.galley,
                            output.galley_pos,
                            extended.primary,
                            font_size,
                        );
                        ui.scroll_to_rect(head_rect.expand(12.0), None);
                    } else {
                        multi_click.anchor_selection = None;
                        multi_click.active_selection = None;
                        ui.ctx().request_repaint();
                    }
                } else if pointer_caret_suppressed
                    && let Some(saved) = last_caret
                {
                    // Belt-and-suspenders: keep the prior caret locked during Right/Alt/Middle click.
                    output.state.cursor.set_char_range(Some(saved));
                    output.cursor_range = Some(saved);
                    state_modified = true;
                }

                if state_modified {
                    output.state.store(ui.ctx(), editor_id);
                }

                text_changed = output.response.changed();

                // Hit-test pointer against word rects.
                let hovered_word_idx = pointer_pos.and_then(|pos| {
                    if !output.text_clip_rect.expand(8.0).contains(pos) {
                        return None;
                    }
                    hit_test_word(&word_rects, pos)
                });

                // Handle intercepted Alt+Click / Middle-Click WITHOUT moving the caret!
                if let Some(click_pos) = intercepted_pin_click
                    && let Some(widx) = hit_test_word(&word_rects, click_pos)
                {
                    actions.push(EditorAction::TogglePinWord(widx));
                }

                // Handle intercepted Right-Click on any word WITHOUT moving the caret!
                if let Some(click_pos) = intercepted_right_click
                    && let Some(widx) = hit_test_word(&word_rects, click_pos)
                {
                    actions.push(EditorAction::OpenContextMenu {
                        word_idx: widx,
                        screen_pos: click_pos,
                    });
                }

                caret_range = if pointer_caret_suppressed {
                    last_caret.or(output.cursor_range)
                } else {
                    output.cursor_range.or(last_caret)
                };

                if let Some(cr) = caret_range {
                    let glyph_caret_rect = compute_glyph_caret_rect(
                        &output.galley,
                        output.galley_pos,
                        cr.primary,
                        font_size,
                    );
                    caret_screen_rect = Some(glyph_caret_rect);
                }

                // Paint overlays clipped cleanly to the visible scroll area.
                let clip_rect = ui.clip_rect();
                let painter = ui.painter_at(clip_rect);

                // 1. Line syllable gutter (aligned to each logical line's first visual row baseline).
                if let Some(g_rect) = gutter_rect {
                    paint_line_gutter(
                        &painter,
                        g_rect,
                        &output.galley,
                        output.galley_pos,
                        analysis,
                        font_size,
                        palette,
                    );
                }

                // 2. Hovered rhyme-family spotlight + pinned badge + rhyme underlines + inline syllables.
                let hovered_rhyme_group = hovered_word_idx
                    .and_then(|idx| analysis.words.get(idx))
                    .and_then(|w| w.rhyme_group);

                // While actively holding a double/triple-click drag, TextEdit is temporarily
                // non-interactive so it won't fight word/line selection, which suppresses
                // TextEdit's built-in focus-gated selection fill. Paint the exact live selection
                // immediately so the user sees every word/line highlight as they drag!
                if multi_click_suppress
                    && let Some(sel) = caret_range
                    && sel.primary != sel.secondary
                {
                    paint_selection_range(
                        &painter,
                        &output.galley,
                        output.galley_pos,
                        sel,
                        font_size,
                        palette.selection_bg,
                    );
                }

                paint_word_overlays(
                    &painter,
                    &word_rects,
                    analysis,
                    config,
                    palette,
                    hovered_rhyme_group,
                    pinned_word_idx,
                );

                // 3. Paint our crisp glyph-height caret (never extends down into syllable numbers).
                // Only blink / schedule repaints when the OS window itself is focused and visible
                // so switching Wayland/Hyprland workspaces never triggers background swap waits.
                let (window_focused, window_minimized) = ui.ctx().input(|i| {
                    (i.focused, i.viewport().minimized.unwrap_or(false))
                });
                if let Some(c_rect) = caret_screen_rect
                    && window_focused
                    && !window_minimized
                    && (output.response.has_focus() || popup_open)
                {
                    paint_glyph_caret(
                        ui.ctx(),
                        &painter,
                        c_rect,
                        palette,
                        last_caret_activity,
                        popup_open,
                    );
                }

                // 4. Subtle hover tooltip when WordSyllableMode::Hover.
                if !popup_open
                    && let Some(widx) = hovered_word_idx
                    && config.word_syllable_mode == WordSyllableMode::Hover
                {
                    show_word_tooltip(ui.ctx(), analysis, widx, palette);
                }
            });

            ui.add_space(64.0);
        });

    if let Some((orig_smooth, orig_raw)) = saved_scroll {
        ui.ctx().input_mut(|i| {
            i.smooth_scroll_delta = orig_smooth;
            i.raw_scroll_delta = orig_raw;
        });
    }

    ui.ctx()
        .data_mut(|d| d.insert_temp(multi_click_id, multi_click));

    // Render the VS Code / Kate style minimap + vertical scrollbar rail on the right edge,
    // synced bidirectionally with the editor ScrollArea.
    if show_rail
        && let Some(galley) = laid_out_galley.as_deref()
    {
        let mut rail_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rail_rect)
                .layout(egui::Layout::top_down(Align::Min)),
        );
        let minimap_input = MinimapInput {
            galley,
            analysis,
            palette,
            editor_width: laid_out_editor_width,
            line_height,
            top_padding,
            content_height: scroll_out.content_size.y,
            viewport_height: scroll_out.inner_rect.height(),
            scroll_y: scroll_out.state.offset.y,
            scroll_speed: config.scroll_speed,
            caret_char: caret_range.map(|cr| cr.primary.index),
            popup_open,
        };
        if let Some(new_scroll_y) = show_minimap_and_scrollbar(&mut rail_ui, rail_rect, &minimap_input) {
            let mut state = scroll_out.state;
            state.offset.y = new_scroll_y;
            state.store(ui.ctx(), scroll_out.id);
            ui.ctx().request_repaint();
        }
    }

    let caret_moved = caret_range != last_caret;

    EditorFrameResult {
        editor_id,
        editor_rect,
        text_changed,
        caret_range,
        caret_screen_rect,
        caret_moved,
        actions,
    }
}

/// Compute a 0-width vertical rect matching the actual text glyph height (NOT the inflated
/// `line_height` that holds inline syllable badges beneath the text).
fn compute_glyph_caret_rect(
    galley: &Galley,
    galley_pos: Pos2,
    cursor: CCursor,
    font_size: f32,
) -> Rect {
    let total_chars = galley.text().chars().count();
    let clamped = CCursor::new(cursor.index.min(total_chars));
    let lc = galley.layout_from_cursor(clamped);

    if let Some(placed_row) = galley.rows.get(lc.row) {
        let col = lc.column.min(placed_row.glyphs.len());
        let x = galley_pos.x + placed_row.pos.x + placed_row.x_offset(col);

        let (top_y, bottom_y) = if let Some(g) = placed_row.glyphs.first() {
            let baseline_y = galley_pos.y + placed_row.pos.y + g.pos.y;
            let top = baseline_y - g.font_ascent;
            let bottom = top + g.font_height;
            (top, bottom)
        } else {
            // Empty row: match natural glyph height anchored at top of row (`Align::TOP`).
            let top = galley_pos.y + placed_row.pos.y + 1.0;
            let bottom = top + (font_size * 1.18).round();
            (top, bottom)
        };

        return Rect::from_min_max(Pos2::new(x, top_y), Pos2::new(x, bottom_y));
    }

    let fallback = galley.pos_from_cursor(clamped).translate(galley_pos.to_vec2());
    Rect::from_min_max(
        fallback.min,
        Pos2::new(fallback.min.x, fallback.min.y + (font_size * 1.18).round()),
    )
}

fn paint_glyph_caret(
    ctx: &egui::Context,
    painter: &egui::Painter,
    caret_rect: Rect,
    palette: &Palette,
    last_caret_activity: f64,
    popup_open: bool,
) {
    // While popup or context menu is open, keep a steady accented caret at the exact insertion point.
    if popup_open {
        let stroke = Stroke::new(1.8_f32, palette.accent.gamma_multiply(0.9));
        painter.line_segment([caret_rect.center_top(), caret_rect.center_bottom()], stroke);
        return;
    }

    let now = ctx.input(|i| i.time);
    let elapsed = (now - last_caret_activity).max(0.0);
    let period = 1.06_f64;
    let on_time = 0.53_f64;
    let phase = elapsed % period;
    let visible = phase < on_time;

    if visible {
        let stroke = Stroke::new(1.8_f32, palette.text_primary);
        painter.line_segment([caret_rect.center_top(), caret_rect.center_bottom()], stroke);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((on_time - phase).max(0.02)));
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((period - phase).max(0.02)));
    }
}

/// Paint a live translucent selection highlight across one or more Galley rows (matching
/// exact glyph height rather than inflated inline-syllable line height).
fn paint_selection_range(
    painter: &egui::Painter,
    galley: &Galley,
    galley_pos: Pos2,
    range: CCursorRange,
    font_size: f32,
    fill: Color32,
) {
    let [min_c, max_c] = range.sorted_cursors();
    if min_c.index >= max_c.index {
        return;
    }
    let total_chars = galley.text().chars().count();
    let start_lc = galley.layout_from_cursor(CCursor::new(min_c.index.min(total_chars)));
    let end_lc = galley.layout_from_cursor(CCursor::new(max_c.index.min(total_chars)));

    for row_idx in start_lc.row..=end_lc.row {
        let Some(placed_row) = galley.rows.get(row_idx) else {
            continue;
        };
        let row_len = placed_row.glyphs.len();
        let col_start = if row_idx == start_lc.row {
            start_lc.column.min(row_len)
        } else {
            0
        };
        let col_end = if row_idx == end_lc.row {
            end_lc.column.min(row_len)
        } else {
            row_len
        };

        let x0 = galley_pos.x + placed_row.pos.x + placed_row.x_offset(col_start);
        let mut x1 = galley_pos.x + placed_row.pos.x + placed_row.x_offset(col_end);
        if row_idx < end_lc.row && placed_row.ends_with_newline {
            x1 = x1.max(x0 + font_size * 0.35);
        }
        if x1 <= x0 {
            continue;
        }

        let (top_y, bottom_y) = if let Some(g) = placed_row.glyphs.first() {
            let baseline_y = galley_pos.y + placed_row.pos.y + g.pos.y;
            let top = baseline_y - g.font_ascent;
            (top, top + g.font_height)
        } else {
            let top = galley_pos.y + placed_row.pos.y + 1.0;
            (top, top + (font_size * 1.18).round())
        };

        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, top_y), Pos2::new(x1, bottom_y)),
            CornerRadius::same(2),
            fill,
        );
    }
}

/// Extract screen-space bounding boxes and baselines for every word token from `Galley`.
fn compute_word_rects(
    galley: &Galley,
    galley_pos: Pos2,
    analysis: &DocumentAnalysis,
) -> Vec<WordSpanRect> {
    let mut result = Vec::with_capacity(analysis.words.len());
    let total_chars = galley.text().chars().count();

    for (idx, aw) in analysis.words.iter().enumerate() {
        let c_start = aw.token.char_start.min(total_chars);
        let c_end = aw.token.char_end.min(total_chars);
        if c_start >= c_end {
            result.push(WordSpanRect {
                word_idx: idx,
                segments: Vec::new(),
            });
            continue;
        }

        let start_lc = galley.layout_from_cursor(CCursor::new(c_start));
        let end_lc = galley.layout_from_cursor(CCursor::new(c_end));

        let mut segments = Vec::new();
        for row_idx in start_lc.row..=end_lc.row {
            let Some(placed_row) = galley.rows.get(row_idx) else {
                continue;
            };
            let row_glyph_len = placed_row.glyphs.len();
            if row_glyph_len == 0 {
                continue;
            }
            let col_start = if row_idx == start_lc.row {
                start_lc.column.min(row_glyph_len)
            } else {
                0
            };
            let col_end = if row_idx == end_lc.row {
                end_lc.column.min(row_glyph_len)
            } else {
                row_glyph_len
            };
            if col_start >= col_end {
                continue;
            }

            let x0 = placed_row.x_offset(col_start);
            let x1 = placed_row.x_offset(col_end);
            let first_glyph = &placed_row.glyphs[col_start];
            let baseline_y = galley_pos.y + placed_row.pos.y + first_glyph.pos.y;
            let top_y = baseline_y - first_glyph.font_ascent;
            let bottom_y = top_y + first_glyph.font_height;

            let rect = Rect::from_min_max(
                Pos2::new(galley_pos.x + placed_row.pos.x + x0, top_y),
                Pos2::new(galley_pos.x + placed_row.pos.x + x1, bottom_y),
            );
            segments.push(WordSegment { rect, baseline_y });
        }

        result.push(WordSpanRect {
            word_idx: idx,
            segments,
        });
    }

    result
}

fn hit_test_word(word_rects: &[WordSpanRect], pos: Pos2) -> Option<usize> {
    for wr in word_rects {
        for seg in &wr.segments {
            let hit_rect = Rect::from_min_max(
                Pos2::new(seg.rect.min.x - 2.0, seg.rect.min.y - 2.0),
                Pos2::new(seg.rect.max.x + 2.0, seg.rect.max.y + 14.0),
            );
            if hit_rect.contains(pos) {
                return Some(wr.word_idx);
            }
        }
    }
    None
}

fn paint_line_gutter(
    painter: &egui::Painter,
    gutter_rect: Rect,
    galley: &Galley,
    galley_pos: Pos2,
    analysis: &DocumentAnalysis,
    font_size: f32,
    palette: &Palette,
) {
    let total_chars = galley.text().chars().count();
    let gutter_font = FontId::new((font_size * 0.68).clamp(11.0, 16.0), FontFamily::Monospace);

    let divider_x = gutter_rect.max.x + 4.0;
    let divider_top = galley_pos.y;
    let divider_bottom = (galley_pos.y + galley.size().y).max(gutter_rect.min.y + 120.0);
    painter.line_segment(
        [
            Pos2::new(divider_x, divider_top),
            Pos2::new(divider_x, divider_bottom),
        ],
        Stroke::new(1.0_f32, palette.hairline.gamma_multiply(0.65)),
    );

    for line in &analysis.lines {
        if line.span.is_blank || line.syllable_total == 0 {
            continue;
        }
        let c_start = line.span.char_start.min(total_chars);
        let lc = galley.layout_from_cursor(CCursor::new(c_start));
        let Some(placed_row) = galley.rows.get(lc.row) else {
            continue;
        };

        let baseline_y = if let Some(g) = placed_row.glyphs.first() {
            galley_pos.y + placed_row.pos.y + g.pos.y
        } else {
            galley_pos.y + placed_row.pos.y + font_size * 0.85
        };

        let anchor = Pos2::new(gutter_rect.max.x - 4.0, baseline_y);
        painter.text(
            anchor,
            Align2::RIGHT_BOTTOM,
            line.syllable_total.to_string(),
            gutter_font.clone(),
            palette.gutter_text,
        );
    }
}

fn paint_word_overlays(
    painter: &egui::Painter,
    word_rects: &[WordSpanRect],
    analysis: &DocumentAnalysis,
    config: &AppConfig,
    palette: &Palette,
    hovered_rhyme_group: Option<usize>,
    pinned_word_idx: Option<usize>,
) {
    let syl_font = FontId::new(
        (config.font_size * 0.56).clamp(9.5, 14.0),
        FontFamily::Monospace,
    );

    // Track words covered by a continuous multi-word phrase underline so we draw one unified
    // unbroken underline across the phrase instead of disjoint word-by-word dashes.
    let mut in_phrase_span = vec![false; analysis.words.len()];
    for span in &analysis.phrase_spans {
        let color = palette.rhyme_color(span.color_index);
        let is_spotlighted = hovered_rhyme_group == Some(span.group_id);

        // Group segments belonging to words in this phrase by visual row (`baseline_y`) so
        // soft-wrapped phrases still draw one clean continuous line per visual row.
        let mut row_spans: Vec<(f32, f32, f32, f32, f32)> = Vec::new(); // (min_x, max_x, min_y, max_y, baseline_y)
        for widx in span.first_word_idx..=span.last_word_idx {
            if widx < in_phrase_span.len() {
                in_phrase_span[widx] = true;
            }
            let Some(wr) = word_rects.get(widx) else {
                continue;
            };
            for seg in &wr.segments {
                if let Some(existing) = row_spans
                    .iter_mut()
                    .find(|(_, _, _, _, by)| (*by - seg.baseline_y).abs() < 2.0)
                {
                    existing.0 = existing.0.min(seg.rect.min.x);
                    existing.1 = existing.1.max(seg.rect.max.x);
                    existing.2 = existing.2.min(seg.rect.min.y);
                    existing.3 = existing.3.max(seg.rect.max.y);
                } else {
                    row_spans.push((
                        seg.rect.min.x,
                        seg.rect.max.x,
                        seg.rect.min.y,
                        seg.rect.max.y,
                        seg.baseline_y,
                    ));
                }
            }
        }

        for (x0, x1, y0, y1, baseline_y) in row_spans {
            if is_spotlighted {
                let pill = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
                    .expand2(Vec2::new(3.5, 1.5));
                painter.rect_filled(
                    pill,
                    CornerRadius::same(4),
                    palette.rhyme_tint(span.color_index),
                );
            }
            let underline_y = baseline_y + 3.5;
            paint_rhyme_underline(
                painter,
                x0,
                x1,
                underline_y,
                color,
                span.color_index,
                span.strength,
            );
        }
    }

    for wr in word_rects {
        let Some(word) = analysis.words.get(wr.word_idx) else {
            continue;
        };
        if wr.segments.is_empty() {
            continue;
        }

        let is_pinned = pinned_word_idx == Some(wr.word_idx);
        let is_spotlighted =
            hovered_rhyme_group.is_some() && word.rhyme_group == hovered_rhyme_group;
        let covered_by_phrase = in_phrase_span.get(wr.word_idx).copied().unwrap_or(false);

        for seg in &wr.segments {
            if !covered_by_phrase
                && is_spotlighted
                && let Some(group_id) = word.rhyme_group
                && let Some(group) = analysis.rhyme_groups.get(group_id)
            {
                let pill = seg.rect.expand2(Vec2::new(3.0, 1.5));
                painter.rect_filled(
                    pill,
                    CornerRadius::same(4),
                    palette.rhyme_tint(group.color_index),
                );
            }

            if is_pinned {
                let pill = seg.rect.expand2(Vec2::new(3.5, 2.0));
                painter.rect_filled(pill, CornerRadius::same(4), palette.pin_tint());
                painter.rect_stroke(
                    pill,
                    CornerRadius::same(4),
                    Stroke::new(1.2_f32, palette.pin_color.gamma_multiply(0.85)),
                    StrokeKind::Outside,
                );
            }

            if !covered_by_phrase
                && let (Some(group_id), Some(strength)) = (word.rhyme_group, word.rhyme_strength)
                && let Some(group) = analysis.rhyme_groups.get(group_id)
            {
                let color = palette.rhyme_color(group.color_index);
                let underline_y = seg.baseline_y + 3.5;
                paint_rhyme_underline(
                    painter,
                    seg.rect.min.x,
                    seg.rect.max.x,
                    underline_y,
                    color,
                    group.color_index,
                    strength,
                );
            }
        }

        if config.word_syllable_mode == WordSyllableMode::Inline {
            let seg = &wr.segments[0];
            let center_x = seg.rect.center().x;
            let badge_y = seg.baseline_y + 7.5;
            let label_color = if word.estimated {
                palette.syllable_text.gamma_multiply(0.75)
            } else {
                palette.syllable_text
            };
            painter.text(
                Pos2::new(center_x, badge_y),
                Align2::CENTER_TOP,
                word.syllables.to_string(),
                syl_font.clone(),
                label_color,
            );
        }
    }
}

/// Paint a distinct rhyme underline combining color AND pattern so adjacent rhyme families
/// stay visually distinguishable even in dense verses:
/// - **Perfect rhymes** (continuous strokes): Solid, Double, Wave/Squiggle (`color_index % 3`)
/// - **Slant / near rhymes** (broken strokes): Dashed, Dotted, Dash-Dot (`color_index % 3`)
fn paint_rhyme_underline(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    color: Color32,
    color_index: usize,
    strength: RhymeStrength,
) {
    let pattern = color_index % 3;
    match (strength, pattern) {
        // Continuous patterns -> Perfect rhymes
        (RhymeStrength::Perfect, 0) => {
            // Solid line
            painter.line_segment(
                [Pos2::new(x_start, y), Pos2::new(x_end, y)],
                Stroke::new(2.0_f32, color),
            );
        }
        (RhymeStrength::Perfect, 1) => {
            // Double parallel line
            let stroke = Stroke::new(1.05_f32, color);
            painter.line_segment(
                [Pos2::new(x_start, y - 1.0), Pos2::new(x_end, y - 1.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x_start, y + 1.3), Pos2::new(x_end, y + 1.3)],
                stroke,
            );
        }
        (RhymeStrength::Perfect, _) => {
            // Smooth wave / squiggle
            draw_wave_line(painter, x_start, x_end, y, 7.0, 1.15, Stroke::new(1.6_f32, color));
        }
        // Broken patterns -> Slant / Near rhymes
        (RhymeStrength::Slant, 0) => {
            // Dashed
            draw_dashed_line(
                painter,
                x_start,
                x_end,
                y,
                4.8,
                3.0,
                Stroke::new(1.8_f32, color.gamma_multiply(0.9)),
            );
        }
        (RhymeStrength::Slant, 1) => {
            // Dotted
            draw_dotted_line(painter, x_start, x_end, y, 4.2, 1.15, color.gamma_multiply(0.92));
        }
        (RhymeStrength::Slant, _) => {
            // Dash-Dot
            draw_dash_dot_line(painter, x_start, x_end, y, color.gamma_multiply(0.9));
        }
    }
}

fn draw_dashed_line(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    dash_len: f32,
    gap_len: f32,
    stroke: Stroke,
) {
    let mut x = x_start;
    while x < x_end {
        let next_x = (x + dash_len).min(x_end);
        painter.line_segment([Pos2::new(x, y), Pos2::new(next_x, y)], stroke);
        x += dash_len + gap_len;
    }
}

fn draw_dotted_line(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    spacing: f32,
    radius: f32,
    color: Color32,
) {
    let mut x = x_start + radius;
    while x <= x_end - radius * 0.5 {
        painter.circle_filled(Pos2::new(x, y), radius, color);
        x += spacing;
    }
}

fn draw_dash_dot_line(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    color: Color32,
) {
    let stroke = Stroke::new(1.7_f32, color);
    let mut x = x_start;
    while x < x_end {
        let dash_end = (x + 5.2).min(x_end);
        painter.line_segment([Pos2::new(x, y), Pos2::new(dash_end, y)], stroke);
        let dot_x = dash_end + 3.0;
        if dot_x <= x_end - 0.8 {
            painter.circle_filled(Pos2::new(dot_x, y), 1.1, color);
        }
        x = dot_x + 3.0;
    }
}

fn draw_wave_line(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    wavelength: f32,
    amplitude: f32,
    stroke: Stroke,
) {
    let width = x_end - x_start;
    if width <= 2.0 {
        painter.line_segment([Pos2::new(x_start, y), Pos2::new(x_end, y)], stroke);
        return;
    }
    let step = 1.75_f32;
    let steps = (width / step).ceil() as usize;
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let dx = (i as f32 * step).min(width);
        let angle = (dx / wavelength) * std::f32::consts::TAU;
        points.push(Pos2::new(x_start + dx, y + angle.sin() * amplitude));
    }
    painter.add(egui::Shape::line(points, stroke));
}

fn show_word_tooltip(
    ctx: &egui::Context,
    analysis: &DocumentAnalysis,
    word_idx: usize,
    palette: &Palette,
) {
    let Some(word) = analysis.words.get(word_idx) else {
        return;
    };
    egui::Tooltip::always_open(
        ctx.clone(),
        egui::LayerId::new(egui::Order::Tooltip, Id::new("word_syllable_tooltip")),
        Id::new("word_syllable_tooltip_content"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        render_word_info_line(ui, word, analysis, palette);
    });
}

fn render_word_info_line(
    ui: &mut egui::Ui,
    word: &AnalyzedWord,
    analysis: &DocumentAnalysis,
    palette: &Palette,
) {
    ui.horizontal(|ui| {
        ui.strong(&word.token.raw);
        let syl_text = if word.estimated {
            format!("~{} syl", word.syllables)
        } else if word.syllables == 1 {
            "1 syl".to_string()
        } else {
            format!("{} syl", word.syllables)
        };
        ui.colored_label(palette.accent, syl_text);
        if let Some(stress) = &word.stress_display {
            ui.colored_label(palette.text_muted, stress);
        }
    });

    if let Some(group_id) = word.rhyme_group
        && let Some(group) = analysis.rhyme_groups.get(group_id)
    {
        let mut partners: Vec<&str> = Vec::new();
        for &idx in &group.word_indices {
            let other = &analysis.words[idx];
            if other.token.normalized != word.token.normalized
                && !partners.contains(&other.token.raw.as_str())
            {
                partners.push(&other.token.raw);
            }
        }
        if !partners.is_empty() {
            let kind = match word.rhyme_strength {
                Some(RhymeStrength::Perfect) => "Rhymes with:",
                Some(RhymeStrength::Slant) => "Near rhyme:",
                None => "Rhymes with:",
            };
            ui.colored_label(
                palette.rhyme_color(group.color_index),
                format!("{kind} {}", partners.join(", ")),
            );
        }
    }
}

/// Helper to draw a subtle color indicator dot.
pub fn color_swatch(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

#[derive(Debug, Clone, Copy, Default)]
struct MultiClickState {
    last_time: f64,
    last_pos: Pos2,
    click_count: u8,
    drag_granularity: u8,
    /// Original word or line char bounds `(start, end)` captured on the 2nd/3rd click press.
    anchor_selection: Option<(usize, usize)>,
    /// Most recent extended range while holding & dragging.
    active_selection: Option<CCursorRange>,
}

/// Combine the initial double/triple-click anchor bounds `(a_start, a_end)` with the current
/// dragged-to word/line bounds `(c_start, c_end)` directionally (just like VS Code & Kate):
/// the anchor unit always stays fully selected while selection expands word-by-word or line-by-line
/// forward or backward across lines.
fn extend_multi_click_range(anchor: (usize, usize), current: (usize, usize)) -> CCursorRange {
    let (a_start, a_end) = anchor;
    let (c_start, c_end) = current;
    if c_start < a_start {
        // Dragging backward: keep anchor end fixed, move active head to start of dragged-to unit.
        CCursorRange::two(CCursor::new(a_end), CCursor::new(c_start))
    } else if c_end > a_end {
        // Dragging forward: keep anchor start fixed, move active head to end of dragged-to unit.
        CCursorRange::two(CCursor::new(a_start), CCursor::new(c_end))
    } else {
        CCursorRange::two(CCursor::new(a_start), CCursor::new(a_end))
    }
}

/// Resolve the char bounds `(start, end)` for a native double-click (word) or triple-click (line).
/// When `is_drag_extend` is true, newlines/blank lines still return a sensible boundary so
/// dragging across blank lines or stanza breaks extends smoothly.
fn select_bounds_for_multi_click(
    galley: &Galley,
    galley_pos: Pos2,
    word_rects: &[WordSpanRect],
    analysis: &DocumentAnalysis,
    click_pos: Pos2,
    click_count: u8,
    is_drag_extend: bool,
) -> Option<(usize, usize)> {
    let text = galley.text();
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }

    if click_count >= 3 {
        let cursor = galley.cursor_from_pos(click_pos - galley_pos);
        let cidx = cursor.index.min(chars.len());
        if let Some(line) = analysis
            .lines
            .iter()
            .find(|l| cidx >= l.span.char_start && cidx <= l.span.char_end)
        {
            return Some((line.span.char_start, line.span.char_end));
        }
        let mut start = cidx.min(chars.len().saturating_sub(1));
        while start > 0 && chars[start - 1] != '\n' {
            start -= 1;
        }
        let mut end = cidx;
        while end < chars.len() && chars[end] != '\n' {
            end += 1;
        }
        return Some((start, end));
    }

    // Double-click: prefer tokenized word hit-test so contractions (`don't`, `she's`),
    // hyphenated words (`twenty-six`), and clicks near inline syllables select cleanly!
    if let Some(widx) = hit_test_word(word_rects, click_pos)
        && let Some(aw) = analysis.words.get(widx)
    {
        return Some((aw.token.char_start, aw.token.char_end));
    }

    // Fallback for text outside analyzed words (e.g. inside `[Verse 1]`, numbers, whitespace, or blank lines).
    let cursor = galley.cursor_from_pos(click_pos - galley_pos);
    let mut idx = cursor.index.min(chars.len().saturating_sub(1));
    if !is_drag_extend && idx > 0 && chars[idx].is_whitespace() && !chars[idx - 1].is_whitespace() {
        idx -= 1;
    }

    let is_word_ch = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}' || c == '-';
    if is_word_ch(chars[idx]) {
        let mut start = idx;
        while start > 0 && is_word_ch(chars[start - 1]) {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && is_word_ch(chars[end]) {
            end += 1;
        }
        Some((start, end))
    } else if chars[idx] == '\n' {
        if is_drag_extend {
            Some((idx, idx))
        } else {
            None
        }
    } else if chars[idx].is_whitespace() {
        let mut start = idx;
        while start > 0 && chars[start - 1].is_whitespace() && chars[start - 1] != '\n' {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && chars[end].is_whitespace() && chars[end] != '\n' {
            end += 1;
        }
        Some((start, end))
    } else {
        Some((idx, idx + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_click_drag_extends_forward_and_backward_preserving_anchor() {
        // Anchor word spans chars 10..15 ("light")
        let anchor = (10, 15);

        // Dragging forward to word at 20..26 ("bright") selects 10..26.
        let fwd = extend_multi_click_range(anchor, (20, 26));
        assert_eq!(fwd.secondary.index, 10);
        assert_eq!(fwd.primary.index, 26);

        // Dragging backward to word at 0..4 ("soft") selects 15..0 (covering chars 0..15).
        let bwd = extend_multi_click_range(anchor, (0, 4));
        assert_eq!(bwd.secondary.index, 15);
        assert_eq!(bwd.primary.index, 0);

        // Returning pointer inside anchor restores exact anchor 10..15.
        let same = extend_multi_click_range(anchor, (10, 15));
        assert_eq!(same.secondary.index, 10);
        assert_eq!(same.primary.index, 15);
    }

    #[test]
    fn scroll_speed_scales_scroll_area_offset() {
        let run_with_speed = |speed: f32| -> f32 {
            let ctx = egui::Context::default();
            let mut last_offset = 0.0_f32;
            for frame in 0..3 {
                let mut raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(600.0, 400.0))),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                };
                raw.events.push(Event::PointerMoved(Pos2::new(200.0, 200.0)));
                if frame == 1 {
                    raw.events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, -3.0),
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let region = ui.available_rect_before_wrap();
                        let mut saved = None;
                        ctx.input_mut(|i| {
                            saved = Some((i.smooth_scroll_delta, i.raw_scroll_delta));
                            i.smooth_scroll_delta.y *= speed;
                            i.raw_scroll_delta.y *= speed;
                        });
                        let out = ScrollArea::vertical()
                            .id_salt("test_scroll_speed")
                            .show(ui, |ui| {
                                ui.allocate_exact_size(
                                    Vec2::new(region.width(), 3000.0),
                                    Sense::hover(),
                                );
                            });
                        if let Some((s, r)) = saved {
                            ctx.input_mut(|i| {
                                i.smooth_scroll_delta = s;
                                i.raw_scroll_delta = r;
                            });
                        }
                        last_offset = out.state.offset.y;
                    });
                });
            }
            last_offset
        };

        let normal = run_with_speed(1.0);
        let fast = run_with_speed(3.0);
        assert!(normal > 0.0, "expected positive scroll offset at 1.0x, got {normal}");
        assert!(
            fast > normal * 2.2,
            "expected 3.0x scroll speed ({fast}) to be much larger than 1.0x ({normal})"
        );
    }
}
