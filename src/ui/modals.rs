use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, Frame, Id, Key, Modifiers, ScrollArea, Stroke,
    TextureHandle, TextureOptions, Vec2, Window,
};

use crate::theme::{Palette, load_app_icon_rgba};

const REPO_URL: &str = "https://github.com/illutari/SyllaRhyme";
const CREATOR_URL: &str = "https://illutari.xyz/";
const CHANGELOG_MD: &str = include_str!("../../CHANGELOG.md");

fn about_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let tex_id = Id::new("syllarhyme_about_icon_texture");
    if let Some(existing) = ctx.data(|d| d.get_temp::<TextureHandle>(tex_id)) {
        return Some(existing);
    }
    let (rgba, width, height) = load_app_icon_rgba()?;
    let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    let handle = ctx.load_texture("syllarhyme_app_icon", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp::<TextureHandle>(tex_id, handle.clone()));
    Some(handle)
}

/// Modal popup displaying app details, author credits, and clickable project links.
pub fn show_about_modal(ctx: &egui::Context, open: &mut bool, palette: &Palette) {
    if !*open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
        return;
    }

    let icon_tex = about_icon_texture(ctx);
    let mut close_clicked = false;

    Window::new("About SyllaRhyme")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            Frame::window(&ctx.style())
                .fill(palette.popup_bg)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.set_min_width(370.0);
            ui.set_max_width(410.0);

            ui.horizontal(|ui| {
                if let Some(tex) = &icon_tex {
                    ui.add(
                        egui::Image::from_texture((tex.id(), Vec2::splat(56.0)))
                            .fit_to_exact_size(Vec2::splat(56.0)),
                    );
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("SyllaRhyme")
                                .strong()
                                .size(21.0)
                                .color(palette.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .monospace()
                                .size(12.5)
                                .color(palette.accent),
                        );
                    });
                    ui.label(
                        egui::RichText::new("Songwriting & poetry notepad")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                });
            });

            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(
                    "A distraction-free offline songwriting & poetry editor with live syllable counting, phonetic rhyme & phrase highlighting, and IntelliSense rhyme suggestions.",
                )
                .size(12.5)
                .color(palette.text_muted),
            );

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Created by:")
                        .size(12.5)
                        .color(palette.text_muted),
                );
                ui.label(
                    egui::RichText::new("Illutari")
                        .strong()
                        .size(12.5)
                        .color(palette.text_primary),
                );
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("GitHub Repository:")
                        .size(12.5)
                        .color(palette.text_muted),
                );
                ui.hyperlink_to(
                    egui::RichText::new("github.com/illutari/SyllaRhyme")
                        .size(12.5)
                        .color(palette.accent),
                    REPO_URL,
                );
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Other creations:")
                        .size(12.5)
                        .color(palette.text_muted),
                );
                ui.hyperlink_to(
                    egui::RichText::new("illutari.xyz")
                        .size(12.5)
                        .color(palette.accent),
                    CREATOR_URL,
                );
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("License:")
                        .size(12.5)
                        .color(palette.text_muted),
                );
                ui.label(
                    egui::RichText::new("The Unlicense (Public Domain)")
                        .size(12.5)
                        .color(palette.text_primary),
                );
            });

            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(egui::Vec2::new(72.0, 26.0))
                    .corner_radius(CornerRadius::same(5));
                if ui.add(btn).clicked() {
                    close_clicked = true;
                }
            });
        });

    if close_clicked {
        *open = false;
    }
}

/// Modal popup rendering the embedded `CHANGELOG.md` release history.
pub fn show_release_notes_modal(ctx: &egui::Context, open: &mut bool, palette: &Palette) {
    if !*open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
        return;
    }

    let mut close_clicked = false;

    Window::new("Release Notes")
        .collapsible(false)
        .resizable(true)
        .default_size([520.0, 440.0])
        .min_size([360.0, 260.0])
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            Frame::window(&ctx.style())
                .fill(palette.popup_bg)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("SyllaRhyme Updates")
                        .strong()
                        .size(15.0)
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("Current: v{}", env!("CARGO_PKG_VERSION")))
                            .monospace()
                            .size(11.5)
                            .color(palette.accent),
                    );
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            ScrollArea::vertical()
                .max_height((ui.available_height() - 40.0).max(160.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    render_changelog_markdown(ui, CHANGELOG_MD, palette);
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(egui::Vec2::new(72.0, 26.0))
                    .corner_radius(CornerRadius::same(5));
                if ui.add(btn).clicked() {
                    close_clicked = true;
                }
            });
        });

    if close_clicked {
        *open = false;
    }
}

fn render_changelog_markdown(ui: &mut egui::Ui, md: &str, palette: &Palette) {
    let mut first_version = true;
    for raw_line in md.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("# ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("## ") {
            if !first_version {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
            }
            first_version = false;
            ui.label(
                egui::RichText::new(rest)
                    .strong()
                    .size(14.5)
                    .color(palette.accent),
            );
            ui.add_space(4.0);
        } else if let Some(rest) = line.strip_prefix("### ") {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(rest)
                    .strong()
                    .size(12.5)
                    .color(palette.text_primary),
            );
            ui.add_space(2.0);
        } else if let Some(rest) = line.strip_prefix("- ") {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label(
                    egui::RichText::new("  •  ")
                        .size(12.0)
                        .color(palette.text_muted),
                );
                render_inline_formatted(ui, rest, palette);
            });
            ui.add_space(2.0);
        } else {
            ui.label(
                egui::RichText::new(line)
                    .size(12.0)
                    .color(palette.text_muted),
            );
        }
    }
}

/// Lightweight inline renderer supporting `**bold**` and `` `code` `` spans in CHANGELOG bullets.
fn render_inline_formatted(ui: &mut egui::Ui, text: &str, palette: &Palette) {
    let mut rest = text;
    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_code = rest.find('`');
        let pick_bold = match (next_bold, next_code) {
            (Some(b), Some(c)) => Some((true, b <= c, b, c)),
            (Some(b), None) => Some((true, true, b, 0)),
            (None, Some(c)) => Some((false, false, 0, c)),
            (None, None) => None,
        };
        match pick_bold {
            Some((_, true, b, _)) => {
                if b > 0 {
                    ui.label(
                        egui::RichText::new(&rest[..b])
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                }
                let after = &rest[b + 2..];
                if let Some(end) = after.find("**") {
                    ui.label(
                        egui::RichText::new(&after[..end])
                            .strong()
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                    rest = &after[end + 2..];
                } else {
                    ui.label(
                        egui::RichText::new(&rest[b..])
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                    break;
                }
            }
            Some((_, false, _, c)) => {
                if c > 0 {
                    ui.label(
                        egui::RichText::new(&rest[..c])
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                }
                let after = &rest[c + 1..];
                if let Some(end) = after.find('`') {
                    ui.label(
                        egui::RichText::new(&after[..end])
                            .monospace()
                            .size(11.5)
                            .color(palette.pin_color),
                    );
                    rest = &after[end + 1..];
                } else {
                    ui.label(
                        egui::RichText::new(&rest[c..])
                            .size(12.0)
                            .color(palette.text_primary),
                    );
                    break;
                }
            }
            None => {
                ui.label(
                    egui::RichText::new(rest)
                        .size(12.0)
                        .color(palette.text_primary),
                );
                break;
            }
        }
    }
}
