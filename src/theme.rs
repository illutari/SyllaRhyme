use std::io::Read;

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};
use flate2::read::GzDecoder;

use crate::config::ThemeMode;

const APP_ICON_RGBA_GZ: &[u8] = include_bytes!("../assets/icons/syllarhyme_128_rgba.gz");
pub const APP_ICON_SIZE: u32 = 128;

/// Decode the embedded 128×128 RGBA SyllaRhyme app icon (for OS window icon and About modal).
pub fn load_app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let expected = (APP_ICON_SIZE as usize) * (APP_ICON_SIZE as usize) * 4;
    let mut decoder = GzDecoder::new(APP_ICON_RGBA_GZ);
    let mut rgba = Vec::with_capacity(expected);
    decoder.read_to_end(&mut rgba).ok()?;
    if rgba.len() == expected {
        Some((rgba, APP_ICON_SIZE, APP_ICON_SIZE))
    } else {
        None
    }
}

/// Calm, Omawrite-inspired color palette for SyllaRhyme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub canvas_bg: Color32,
    pub bar_bg: Color32,
    pub popup_bg: Color32,
    pub popup_selected_bg: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub gutter_text: Color32,
    pub syllable_text: Color32,
    pub hairline: Color32,
    pub accent: Color32,
    pub pin_color: Color32,
    pub selection_bg: Color32,
    pub rhyme_colors: [Color32; 10],
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            canvas_bg: Color32::from_rgb(22, 23, 27),
            bar_bg: Color32::from_rgb(17, 18, 22),
            popup_bg: Color32::from_rgb(29, 31, 37),
            popup_selected_bg: Color32::from_rgb(47, 53, 68),
            text_primary: Color32::from_rgb(232, 232, 226),
            text_muted: Color32::from_rgb(138, 143, 156),
            gutter_text: Color32::from_rgb(104, 109, 122),
            syllable_text: Color32::from_rgb(112, 118, 134),
            hairline: Color32::from_rgb(40, 43, 52),
            accent: Color32::from_rgb(122, 162, 247),
            pin_color: Color32::from_rgb(240, 192, 92),
            selection_bg: Color32::from_rgba_unmultiplied(122, 162, 247, 62),
            rhyme_colors: [
                Color32::from_rgb(122, 168, 250), // sky blue
                Color32::from_rgb(242, 139, 130), // coral
                Color32::from_rgb(129, 201, 149), // sage green
                Color32::from_rgb(253, 214, 99),  // warm gold
                Color32::from_rgb(197, 138, 249), // soft violet
                Color32::from_rgb(120, 217, 236), // cyan
                Color32::from_rgb(252, 173, 112), // apricot
                Color32::from_rgb(255, 139, 203), // rose pink
                Color32::from_rgb(168, 218, 120), // lime
                Color32::from_rgb(159, 168, 218), // periwinkle
            ],
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            canvas_bg: Color32::from_rgb(250, 249, 245),
            bar_bg: Color32::from_rgb(242, 240, 234),
            popup_bg: Color32::from_rgb(255, 255, 252),
            popup_selected_bg: Color32::from_rgb(230, 237, 248),
            text_primary: Color32::from_rgb(31, 33, 38),
            text_muted: Color32::from_rgb(118, 116, 108),
            gutter_text: Color32::from_rgb(148, 145, 136),
            syllable_text: Color32::from_rgb(138, 135, 126),
            hairline: Color32::from_rgb(224, 221, 212),
            accent: Color32::from_rgb(47, 107, 214),
            pin_color: Color32::from_rgb(198, 128, 16),
            selection_bg: Color32::from_rgba_unmultiplied(47, 107, 214, 48),
            rhyme_colors: [
                Color32::from_rgb(37, 99, 214),   // cobalt
                Color32::from_rgb(209, 69, 69),   // crimson
                Color32::from_rgb(30, 142, 86),   // emerald
                Color32::from_rgb(196, 126, 12),  // ochre
                Color32::from_rgb(138, 66, 204),  // plum
                Color32::from_rgb(14, 138, 162),  // teal
                Color32::from_rgb(208, 102, 34),  // burnt orange
                Color32::from_rgb(194, 49, 126),  // magenta
                Color32::from_rgb(92, 146, 36),   // olive green
                Color32::from_rgb(76, 86, 178),   // indigo
            ],
        }
    }

    pub fn rhyme_color(&self, color_index: usize) -> Color32 {
        self.rhyme_colors[color_index % self.rhyme_colors.len()]
    }

    pub fn rhyme_tint(&self, color_index: usize) -> Color32 {
        let c = self.rhyme_color(color_index);
        let alpha = if self.is_dark { 42 } else { 32 };
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }

    pub fn pin_tint(&self) -> Color32 {
        let c = self.pin_color;
        let alpha = if self.is_dark { 36 } else { 28 };
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }
}

/// Resolve the active [`Palette`] for `mode`, and only push `egui::Visuals` to `ctx`
/// when the effective dark/light state has changed (avoiding per-frame style churn).
pub fn apply_theme(
    ctx: &egui::Context,
    mode: ThemeMode,
    applied_dark: &mut Option<bool>,
) -> Palette {
    let use_dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx.system_theme().is_none_or(|t| t == egui::Theme::Dark),
    };

    let palette = if use_dark {
        Palette::dark()
    } else {
        Palette::light()
    };

    if *applied_dark != Some(use_dark) {
        let mut visuals = if use_dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };

        visuals.panel_fill = palette.canvas_bg;
        visuals.window_fill = palette.popup_bg;
        visuals.extreme_bg_color = palette.canvas_bg;
        visuals.faint_bg_color = palette.bar_bg;
        visuals.override_text_color = Some(palette.text_primary);
        visuals.selection.bg_fill = palette.selection_bg;
        visuals.selection.stroke = Stroke::new(1.5_f32, palette.accent);
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.window_stroke = Stroke::new(1.0_f32, palette.hairline);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.hairline);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
        visuals.widgets.active.corner_radius = CornerRadius::same(5);

        ctx.set_visuals(visuals);
        *applied_dark = Some(use_dark);
    }

    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_app_icon_decodes_with_transparent_corners() {
        let (rgba, w, h) = load_app_icon_rgba().expect("embedded icon should decode");
        assert_eq!(w, APP_ICON_SIZE);
        assert_eq!(h, APP_ICON_SIZE);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // Top-left corner pixel is transparent, center pixel is opaque.
        assert_eq!(rgba[3], 0);
        let center_alpha = rgba[((h / 2) * w + (w / 2)) as usize * 4 + 3];
        assert_eq!(center_alpha, 255);
    }
}
