use eframe::egui::{
    self, Color32, CornerRadius, Galley, Id, Pos2, Rect, Sense, Stroke, text::CCursor,
};

use crate::phonetics::DocumentAnalysis;
use crate::phonetics::tokenizer::bracket_byte_ranges;
use crate::theme::Palette;

pub const MINIMAP_WIDTH: f32 = 94.0;
pub const SCROLLBAR_WIDTH: f32 = 12.0;
pub const RIGHT_RAIL_WIDTH: f32 = MINIMAP_WIDTH + SCROLLBAR_WIDTH;

/// Inputs needed to render and interact with the VS Code / Kate style minimap + vertical scrollbar.
pub struct MinimapInput<'a> {
    pub galley: &'a Galley,
    pub analysis: &'a DocumentAnalysis,
    pub palette: &'a Palette,
    pub editor_width: f32,
    pub line_height: f32,
    pub top_padding: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub scroll_y: f32,
    pub scroll_speed: f32,
    pub caret_char: Option<usize>,
    pub popup_open: bool,
}

/// Render the document minimap immediately to the left of a normal vertical scrollbar.
/// Returns `Some(new_scroll_y)` when the user clicks, drags, or scrolls either rail.
pub fn show_minimap_and_scrollbar(
    ui: &mut egui::Ui,
    rail_rect: Rect,
    input: &MinimapInput<'_>,
) -> Option<f32> {
    let minimap_rect = Rect::from_min_max(
        rail_rect.min,
        Pos2::new((rail_rect.max.x - SCROLLBAR_WIDTH).max(rail_rect.min.x), rail_rect.max.y),
    );
    let scrollbar_rect = Rect::from_min_max(
        Pos2::new(minimap_rect.max.x, rail_rect.min.y),
        rail_rect.max,
    );

    let doc_h = input.content_height.max(1.0);
    let view_h = input.viewport_height.max(1.0);
    let max_scroll = (doc_h - view_h).max(0.0);
    let scroll_y = input.scroll_y.clamp(0.0, max_scroll);
    let scroll_frac = if max_scroll > 0.5 {
        (scroll_y / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // Compute caret vertical position in document coordinates (for subtle cursor line marker).
    let caret_doc_y = input.caret_char.and_then(|c| {
        let total = input.galley.text().chars().count();
        let lc = input.galley.layout_from_cursor(CCursor::new(c.min(total)));
        input
            .galley
            .rows
            .get(lc.row)
            .map(|r| input.top_padding + r.pos.y)
    });

    let mut new_scroll_y = render_minimap(
        ui,
        minimap_rect,
        input,
        doc_h,
        view_h,
        max_scroll,
        scroll_y,
        scroll_frac,
        caret_doc_y,
    );

    if let Some(sb_y) = render_scrollbar(
        ui,
        scrollbar_rect,
        input.palette,
        doc_h,
        view_h,
        max_scroll,
        scroll_y,
        scroll_frac,
        caret_doc_y,
        input.scroll_speed,
        input.popup_open,
    ) {
        new_scroll_y = Some(sb_y);
    }

    new_scroll_y
}

#[allow(clippy::too_many_arguments)]
fn render_minimap(
    ui: &mut egui::Ui,
    rect: Rect,
    input: &MinimapInput<'_>,
    doc_h: f32,
    view_h: f32,
    max_scroll: f32,
    scroll_y: f32,
    scroll_frac: f32,
    caret_doc_y: Option<f32>,
) -> Option<f32> {
    let palette = input.palette;
    let sense = if input.popup_open {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let resp = ui.interact(rect, Id::new("syllarhyme_minimap"), sense);

    // Subtle background & hairline divider separating minimap from writing canvas.
    let painter = ui.painter_at(rect);
    let bg = if palette.is_dark {
        Color32::from_rgba_unmultiplied(15, 16, 20, 120)
    } else {
        Color32::from_rgba_unmultiplied(238, 236, 229, 140)
    };
    painter.rect_filled(rect, CornerRadius::ZERO, bg);
    painter.line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0_f32, palette.hairline.gamma_multiply(0.55)),
    );

    // Proportional VS Code / Kate minimap vertical mapping.
    let geom = compute_minimap_geometry(rect, doc_h, view_h, input.line_height, scroll_frac);
    let scale = geom.scale;
    let mini_scroll_y = geom.mini_scroll_y;
    let slider_h = geom.slider_h;
    let slider_travel = geom.slider_travel;
    let slider_top = geom.slider_top;
    let slider_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 2.0, slider_top),
        Pos2::new(rect.max.x - 2.0, (slider_top + slider_h).min(rect.max.y)),
    );

    // Handle click, drag (preserving grab offset on slider), and wheel scroll.
    let drag_id = Id::new("syllarhyme_minimap_drag_offset");
    let mut drag_offset = load_drag_offset(ui.ctx(), drag_id);
    let mut requested_scroll: Option<f32> = None;

    let (primary_pressed, primary_down, interact_pos, hover_pos, smooth_y, raw_y) =
        ui.ctx().input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos().or(i.pointer.latest_pos()),
                i.pointer.hover_pos(),
                i.smooth_scroll_delta.y,
                i.raw_scroll_delta.y,
            )
        });
    let wheel_y = if smooth_y.abs() > 0.01 { smooth_y } else { raw_y };
    let rail_layer = ui.layer_id();
    let pointer_directly_over_rail = hover_pos.is_some_and(|p| {
        rect.contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == rail_layer)
    });

    if !input.popup_open {
        if primary_pressed
            && let Some(pos) = interact_pos
            && rect.contains(pos)
            && max_scroll > 0.5
        {
            if slider_rect.contains(pos) {
                drag_offset = Some(pos.y - slider_rect.min.y);
            } else {
                drag_offset = Some(slider_h * 0.5);
                let target_top =
                    (pos.y - slider_h * 0.5).clamp(rect.min.y, rect.min.y + slider_travel);
                let frac = if slider_travel > 0.5 {
                    (target_top - rect.min.y) / slider_travel
                } else {
                    0.0
                };
                requested_scroll = Some(frac * max_scroll);
            }
        }

        if primary_down
            && let Some(offset) = drag_offset
            && let Some(pos) = interact_pos
            && max_scroll > 0.5
        {
            let target_top = (pos.y - offset).clamp(rect.min.y, rect.min.y + slider_travel);
            let frac = if slider_travel > 0.5 {
                (target_top - rect.min.y) / slider_travel
            } else {
                0.0
            };
            requested_scroll = Some(frac * max_scroll);
        } else if !primary_down {
            drag_offset = None;
        }
    } else {
        drag_offset = None;
    }

    if pointer_directly_over_rail && wheel_y.abs() > 0.01 && max_scroll > 0.5 {
        requested_scroll =
            Some((scroll_y - wheel_y * input.scroll_speed).clamp(0.0, max_scroll));
    }

    save_drag_offset(ui.ctx(), drag_id, drag_offset);

    // Paint viewport slider box behind miniature text so text stays crisp on top.
    let slider_hovered = !input.popup_open
        && ui
            .ctx()
            .input(|i| i.pointer.hover_pos().is_some_and(|p| slider_rect.contains(p)));
    let slider_alpha = if drag_offset.is_some() {
        if palette.is_dark { 46 } else { 38 }
    } else if slider_hovered || resp.hovered() {
        if palette.is_dark { 30 } else { 24 }
    } else if palette.is_dark {
        18
    } else {
        14
    };
    let slider_fill = Color32::from_rgba_unmultiplied(
        palette.text_primary.r(),
        palette.text_primary.g(),
        palette.text_primary.b(),
        slider_alpha,
    );
    painter.rect_filled(slider_rect, CornerRadius::same(4), slider_fill);

    // Paint subtle caret row highlight inside the minimap.
    if let Some(cy_doc) = caret_doc_y {
        let cy_mini = rect.min.y + cy_doc * scale - mini_scroll_y;
        if cy_mini >= rect.min.y && cy_mini <= rect.max.y {
            let line_rect = Rect::from_min_max(
                Pos2::new(rect.min.x + 2.0, cy_mini),
                Pos2::new(rect.max.x - 2.0, (cy_mini + 3.2).min(rect.max.y)),
            );
            painter.rect_filled(
                line_rect,
                CornerRadius::ZERO,
                palette.accent.gamma_multiply(0.18),
            );
        }
    }

    // Render crisp character-level micro-text mapped 1:1 from the editor's laid-out Galley rows.
    paint_minimap_text(
        &painter,
        rect,
        input,
        scale,
        mini_scroll_y,
    );

    requested_scroll
}

fn paint_minimap_text(
    painter: &egui::Painter,
    rect: Rect,
    input: &MinimapInput<'_>,
    scale: f32,
    mini_scroll_y: f32,
) {
    let palette = input.palette;
    let inner_pad_x = 6.0_f32;
    let inner_left = rect.min.x + inner_pad_x;
    let inner_right = rect.max.x - inner_pad_x;
    let inner_w = (inner_right - inner_left).max(16.0);
    let x_scale = (inner_w / input.editor_width.max(120.0)).min(0.24);

    let full_text = input.galley.text();
    let total_chars = full_text.chars().count();

    // Build lightweight per-char bracket flag for `[Verse]` / `[Chorus]` section muting.
    let mut is_bracket_char = vec![false; total_chars];
    {
        let mut char_pos = 0usize;
        for (line_idx, raw_line) in full_text.split('\n').enumerate() {
            if line_idx > 0 {
                char_pos += 1;
            }
            let brackets = bracket_byte_ranges(raw_line);
            if !brackets.is_empty() {
                for (byte_i, _) in raw_line.char_indices() {
                    if brackets.iter().any(|r| r.contains(&byte_i))
                        && char_pos < is_bracket_char.len()
                    {
                        is_bracket_char[char_pos] = true;
                    }
                    char_pos += 1;
                }
            } else {
                char_pos += raw_line.chars().count();
            }
        }
    }

    let base_text_color = palette.text_primary.gamma_multiply(if palette.is_dark {
        0.58
    } else {
        0.52
    });
    let tag_color = palette.text_muted.gamma_multiply(0.62);

    // Track exact char index across Galley rows so every glyph knows its word/rhyme color.
    let mut row_char_start = 0usize;
    let mut word_cursor = 0usize;
    let words = &input.analysis.words;

    for placed_row in &input.galley.rows {
        let glyph_count = placed_row.glyphs.len();
        let row_y = rect.min.y + (input.top_padding + placed_row.pos.y) * scale - mini_scroll_y;

        if row_y + 4.0 >= rect.min.y && row_y <= rect.max.y && glyph_count > 0 {
            // Advance word cursor to the first word that could overlap this row.
            while word_cursor < words.len() && words[word_cursor].token.char_end <= row_char_start {
                word_cursor += 1;
            }
            let mut local_word = word_cursor;

            for (col_i, glyph) in placed_row.glyphs.iter().enumerate() {
                let ch = glyph.chr;
                if ch.is_whitespace() {
                    continue;
                }
                let cidx = row_char_start + col_i;

                let x0 = inner_left + (placed_row.pos.x + placed_row.x_offset(col_i)) * x_scale;
                if x0 >= inner_right {
                    break;
                }
                let x1_raw =
                    inner_left + (placed_row.pos.x + placed_row.x_offset(col_i + 1)) * x_scale;
                let gw = (x1_raw - x0).clamp(0.85, 1.9);
                let x1 = (x0 + gw).min(inner_right);

                // Subtle vertical character-profile shaping so lines read as authentic micro-text.
                let (y_off, h) = micro_glyph_metrics(ch);

                // Resolve color: section tag > subtle rhyme-tinted text > crisp base text.
                let color = if is_bracket_char.get(cidx).copied().unwrap_or(false) {
                    tag_color
                } else {
                    while local_word < words.len() && words[local_word].token.char_end <= cidx {
                        local_word += 1;
                    }
                    if let Some(aw) = words.get(local_word)
                        && cidx >= aw.token.char_start
                        && cidx < aw.token.char_end
                        && let Some(gid) = aw.rhyme_group
                        && let Some(grp) = input.analysis.rhyme_groups.get(gid)
                    {
                        blend_color(
                            base_text_color,
                            palette.rhyme_color(grp.color_index),
                            0.42,
                        )
                    } else {
                        base_text_color
                    }
                };

                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(x0, row_y + y_off), Pos2::new(x1, row_y + y_off + h)),
                    CornerRadius::ZERO,
                    color,
                );
            }
        }

        row_char_start += glyph_count + usize::from(placed_row.ends_with_newline);
    }
}

fn micro_glyph_metrics(ch: char) -> (f32, f32) {
    if ch.is_ascii_uppercase()
        || ch.is_ascii_digit()
        || matches!(ch, '[' | ']' | '(' | ')' | 'b' | 'd' | 'f' | 'h' | 'k' | 'l' | 't' | '!' | '?')
    {
        (0.2, 2.3)
    } else if matches!(ch, 'g' | 'j' | 'p' | 'q' | 'y') {
        (0.85, 2.1)
    } else if ch.is_ascii_punctuation() {
        (1.55, 0.9)
    } else {
        (0.85, 1.65)
    }
}

fn blend_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        a.a().max(175),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_scrollbar(
    ui: &mut egui::Ui,
    rect: Rect,
    palette: &Palette,
    doc_h: f32,
    view_h: f32,
    max_scroll: f32,
    scroll_y: f32,
    scroll_frac: f32,
    caret_doc_y: Option<f32>,
    scroll_speed: f32,
    popup_open: bool,
) -> Option<f32> {
    let sense = if popup_open {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let resp = ui.interact(rect, Id::new("syllarhyme_vertical_scrollbar"), sense);

    let painter = ui.painter_at(rect);
    let track_bg = if palette.is_dark {
        Color32::from_rgba_unmultiplied(18, 19, 24, 180)
    } else {
        Color32::from_rgba_unmultiplied(234, 232, 224, 180)
    };
    painter.rect_filled(rect, CornerRadius::ZERO, track_bg);
    painter.line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0_f32, palette.hairline.gamma_multiply(0.55)),
    );

    let track_h = rect.height().max(1.0);
    let thumb_h = if max_scroll > 0.5 {
        ((view_h / doc_h) * track_h).clamp(26.0, track_h)
    } else {
        track_h
    };
    let thumb_travel = (track_h - thumb_h).max(0.0);
    let thumb_top = rect.min.y + scroll_frac * thumb_travel;
    let thumb_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 2.0, thumb_top + 1.0),
        Pos2::new(rect.max.x - 2.0, (thumb_top + thumb_h - 1.0).max(thumb_top + 6.0)),
    );

    let drag_id = Id::new("syllarhyme_scrollbar_drag_offset");
    let mut drag_offset = load_drag_offset(ui.ctx(), drag_id);
    let mut requested_scroll: Option<f32> = None;

    let (primary_pressed, primary_down, interact_pos, hover_pos, smooth_y, raw_y) =
        ui.ctx().input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos().or(i.pointer.latest_pos()),
                i.pointer.hover_pos(),
                i.smooth_scroll_delta.y,
                i.raw_scroll_delta.y,
            )
        });
    let wheel_y = if smooth_y.abs() > 0.01 { smooth_y } else { raw_y };
    let rail_layer = ui.layer_id();
    let pointer_directly_over_rail = hover_pos.is_some_and(|p| {
        rect.contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == rail_layer)
    });

    if !popup_open {
        if primary_pressed
            && let Some(pos) = interact_pos
            && rect.contains(pos)
            && max_scroll > 0.5
        {
            if thumb_rect.contains(pos) {
                drag_offset = Some(pos.y - thumb_top);
            } else {
                drag_offset = Some(thumb_h * 0.5);
                let target_top =
                    (pos.y - thumb_h * 0.5).clamp(rect.min.y, rect.min.y + thumb_travel);
                let frac = if thumb_travel > 0.5 {
                    (target_top - rect.min.y) / thumb_travel
                } else {
                    0.0
                };
                requested_scroll = Some(frac * max_scroll);
            }
        }

        if primary_down
            && let Some(offset) = drag_offset
            && let Some(pos) = interact_pos
            && max_scroll > 0.5
        {
            let target_top = (pos.y - offset).clamp(rect.min.y, rect.min.y + thumb_travel);
            let frac = if thumb_travel > 0.5 {
                (target_top - rect.min.y) / thumb_travel
            } else {
                0.0
            };
            requested_scroll = Some(frac * max_scroll);
        } else if !primary_down {
            drag_offset = None;
        }
    } else {
        drag_offset = None;
    }

    if pointer_directly_over_rail && wheel_y.abs() > 0.01 && max_scroll > 0.5 {
        requested_scroll = Some((scroll_y - wheel_y * scroll_speed).clamp(0.0, max_scroll));
    }

    save_drag_offset(ui.ctx(), drag_id, drag_offset);

    // Paint scrollbar thumb (subtle when idle, brighter on hover/drag — matches VS Code / Kate).
    if max_scroll > 0.5 {
        let thumb_hovered = !popup_open
            && ui
                .ctx()
                .input(|i| i.pointer.hover_pos().is_some_and(|p| thumb_rect.contains(p)));
        let alpha = if drag_offset.is_some() {
            110
        } else if thumb_hovered || resp.hovered() {
            78
        } else {
            46
        };
        let thumb_color = Color32::from_rgba_unmultiplied(
            palette.text_muted.r(),
            palette.text_muted.g(),
            palette.text_muted.b(),
            alpha,
        );
        painter.rect_filled(thumb_rect, CornerRadius::same(4), thumb_color);
    }

    // Paint subtle horizontal cursor-position tick across the scrollbar track (as in VS Code).
    if let Some(cy_doc) = caret_doc_y {
        let frac = (cy_doc / doc_h).clamp(0.0, 1.0);
        let tick_y = rect.min.y + frac * track_h;
        painter.line_segment(
            [
                Pos2::new(rect.min.x + 1.5, tick_y),
                Pos2::new(rect.max.x - 1.5, tick_y),
            ],
            Stroke::new(1.5_f32, palette.text_primary.gamma_multiply(0.55)),
        );
    }

    requested_scroll
}

fn load_drag_offset(ctx: &egui::Context, id: Id) -> Option<f32> {
    ctx.data(|d| d.get_temp::<f32>(id))
}

fn save_drag_offset(ctx: &egui::Context, id: Id, value: Option<f32>) {
    ctx.data_mut(|d| match value {
        Some(v) => d.insert_temp::<f32>(id, v),
        None => {
            let _ = d.remove_temp::<f32>(id);
        }
    });
}

#[derive(Debug, Clone, Copy)]
struct MinimapGeometry {
    scale: f32,
    mini_scroll_y: f32,
    slider_h: f32,
    slider_travel: f32,
    slider_top: f32,
}

fn compute_minimap_geometry(
    rect: Rect,
    doc_h: f32,
    view_h: f32,
    line_height: f32,
    scroll_frac: f32,
) -> MinimapGeometry {
    let target_mini_row_h = 4.2_f32;
    let scale = (target_mini_row_h / line_height.max(12.0)).clamp(0.06, 0.22);
    let mini_content_h = doc_h * scale;
    let mini_view_h = rect.height().max(1.0);
    let mini_max_scroll = (mini_content_h - mini_view_h).max(0.0);
    let mini_scroll_y = scroll_frac * mini_max_scroll;

    let effective_track_h = mini_content_h.min(mini_view_h).max(24.0).min(mini_view_h);
    let slider_h = (view_h * scale)
        .clamp(24.0, effective_track_h)
        .min(mini_view_h);
    let slider_travel = (effective_track_h - slider_h).max(0.0);
    let slider_top = rect.min.y + scroll_frac * slider_travel;

    MinimapGeometry {
        scale,
        mini_scroll_y,
        slider_h,
        slider_travel,
        slider_top,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimap_geometry_handles_fit_and_overflow_documents() {
        let rect = Rect::from_min_max(Pos2::new(800.0, 0.0), Pos2::new(894.0, 600.0));

        // Medium doc: entire mini-doc fits inside minimap (no minimap self-scrolling needed).
        let top = compute_minimap_geometry(rect, 2400.0, 600.0, 40.0, 0.0);
        let bot = compute_minimap_geometry(rect, 2400.0, 600.0, 40.0, 1.0);
        assert_eq!(top.mini_scroll_y, 0.0);
        assert_eq!(bot.mini_scroll_y, 0.0);
        assert_eq!(top.slider_top, 0.0);
        assert!((bot.slider_top + bot.slider_h - 2400.0 * top.scale).abs() < 0.01);

        // Long doc: mini-doc overflows minimap height, so both slider and mini-content scroll.
        let long_top = compute_minimap_geometry(rect, 12_000.0, 600.0, 40.0, 0.0);
        let long_mid = compute_minimap_geometry(rect, 12_000.0, 600.0, 40.0, 0.5);
        let long_bot = compute_minimap_geometry(rect, 12_000.0, 600.0, 40.0, 1.0);
        assert_eq!(long_top.mini_scroll_y, 0.0);
        assert!(long_mid.mini_scroll_y > 0.0);
        assert!((long_bot.slider_top + long_bot.slider_h - rect.max.y).abs() < 0.01);
        assert!(
            (long_bot.mini_scroll_y + rect.height() - 12_000.0 * long_bot.scale).abs() < 0.01
        );
    }
}
