use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, FontId, Frame, Id, Key, Modifiers, ScrollArea, Stroke,
    TextureHandle, TextureOptions, Vec2, Window,
};

use crate::config::{AppConfig, EditorFontFamily};
use crate::theme::{LoadedEditorFonts, Palette, load_app_icon_rgba};

const REPO_URL: &str = "https://github.com/illutari/SyllaRhyme";
const CREATOR_URL: &str = "https://illutari.xyz/";
const UNLICENSE_URL: &str = "https://unlicense.org/";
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

/// Compute viewport-safe modal dimensions so popups NEVER overflow or clip their title bar
/// or Close button even when SyllaRhyme is tiled into a small corner window.
fn clamped_modal_bounds(ctx: &egui::Context, ideal_w: f32, ideal_h: f32) -> (f32, f32, f32, f32) {
    let screen = ctx.content_rect();
    let max_w = (screen.width() - 24.0).max(240.0);
    // Reserve room for the 32px bottom status bar plus clean top/bottom margins.
    let max_h = (screen.height() - 56.0).max(190.0);
    let target_w = ideal_w.min(max_w);
    let target_h = ideal_h.min(max_h);
    (target_w, target_h, max_w, max_h)
}

fn modal_frame(ctx: &egui::Context, palette: &Palette) -> Frame {
    Frame::window(&ctx.style())
        .fill(palette.popup_bg)
        .stroke(Stroke::new(1.0_f32, palette.hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(16))
}

/// Modal popup for persistent low-frequency preferences (editor font family & scroll speed).
/// Returns `true` if any configuration value changed.
pub fn show_settings_modal(
    ctx: &egui::Context,
    open: &mut bool,
    config: &mut AppConfig,
    loaded_fonts: &LoadedEditorFonts,
    palette: &Palette,
) -> bool {
    if !*open {
        return false;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
        return false;
    }

    let (win_w, win_h, max_w, max_h) = clamped_modal_bounds(ctx, 460.0, 500.0);
    let scroll_h = (win_h - 130.0).max(80.0);
    let mut changed = false;
    let mut close_clicked = false;

    Window::new("Settings")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -14.0])
        .constrain_to(ctx.content_rect().shrink(6.0))
        .max_width(max_w)
        .max_height(max_h)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width((win_w - 32.0).max(200.0));

            ui.label(
                egui::RichText::new("Editor Preferences")
                    .strong()
                    .size(15.0)
                    .color(palette.text_primary),
            );

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("syllarhyme_settings_scroll")
                .max_height(scroll_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // 1. Font Family (dropdown)
                    ui.label(
                        egui::RichText::new("Font Family")
                            .strong()
                            .size(13.0)
                            .color(palette.accent),
                    );
                    ui.add_space(4.0);

                    let selected_text = match loaded_fonts.loaded_label(config.font_family) {
                        Some(name) => format!("{} — {name}", config.font_family.label()),
                        None => config.font_family.label().to_string(),
                    };
                    egui::ComboBox::from_id_salt("syllarhyme_font_family_combo")
                        .width(ui.available_width())
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            for family in EditorFontFamily::ALL {
                                let detected = loaded_fonts.loaded_label(family);
                                let is_available = detected.is_some();
                                let entry_label = match detected {
                                    Some(name) => format!("{} — {name}", family.label()),
                                    None => format!("{} — not found on system", family.label()),
                                };
                                let resp = ui.add_enabled(
                                    is_available,
                                    egui::Button::selectable(
                                        config.font_family == family,
                                        entry_label,
                                    ),
                                );
                                if resp.clicked() && config.font_family != family {
                                    config.font_family = family;
                                    changed = true;
                                }
                            }
                        });

                    ui.add_space(10.0);

                    // 2. Font Size
                    ui.label(
                        egui::RichText::new("Font Size")
                            .strong()
                            .size(13.0)
                            .color(palette.accent),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Also adjustable anytime with Ctrl+= / Ctrl+- / Ctrl+Scroll (Ctrl+0 resets).",
                        )
                        .size(11.5)
                        .color(palette.text_muted),
                    );
                    ui.add_space(6.0);

                    if ui
                        .add(
                            egui::Slider::new(
                                &mut config.font_size,
                                AppConfig::MIN_FONT_SIZE..=AppConfig::MAX_FONT_SIZE,
                            )
                            .step_by(0.5)
                            .suffix(" px"),
                        )
                        .changed()
                    {
                        changed = true;
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Presets:")
                                .size(11.5)
                                .color(palette.text_muted),
                        );
                        for preset in [14.0_f32, 18.0, 20.0, 24.0, 30.0] {
                            let active = (config.font_size - preset).abs() < 0.3;
                            let btn = egui::Button::new(
                                egui::RichText::new(format!("{preset:.0} px"))
                                    .size(11.0)
                                    .color(if active {
                                        palette.text_primary
                                    } else {
                                        palette.text_muted
                                    }),
                            )
                            .fill(if active {
                                palette.popup_selected_bg
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(1.0_f32, palette.hairline))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() {
                                config.font_size = preset;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(8.0);
                    // Live font family & size preview card.
                    let preview_font = FontId::new(
                        config.font_size,
                        loaded_fonts.resolve_family(config.font_family),
                    );
                    Frame::new()
                        .fill(palette.canvas_bg)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new("Blood dripping on my face")
                                    .font(preview_font.clone())
                                    .color(palette.text_primary),
                            );
                            ui.label(
                                egui::RichText::new("Now slipping on my pace")
                                    .font(preview_font)
                                    .color(palette.text_primary),
                            );
                        });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // 3. Scroll Speed
                    ui.label(
                        egui::RichText::new("Scroll Speed")
                            .strong()
                            .size(13.0)
                            .color(palette.accent),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Multiplier for mouse-wheel & trackpad scrolling over the editor, minimap, and scrollbar.",
                        )
                        .size(11.5)
                        .color(palette.text_muted),
                    );
                    ui.add_space(6.0);

                    if ui
                        .add(
                            egui::Slider::new(
                                &mut config.scroll_speed,
                                AppConfig::MIN_SCROLL_SPEED..=AppConfig::MAX_SCROLL_SPEED,
                            )
                            .step_by(0.05)
                            .suffix("x"),
                        )
                        .changed()
                    {
                        changed = true;
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Presets:")
                                .size(11.5)
                                .color(palette.text_muted),
                        );
                        for preset in [0.5_f32, 1.0, 1.5, 2.0, 3.0] {
                            let active = (config.scroll_speed - preset).abs() < 0.03;
                            let btn = egui::Button::new(
                                egui::RichText::new(format!("{preset:.1}x"))
                                    .size(11.0)
                                    .color(if active {
                                        palette.text_primary
                                    } else {
                                        palette.text_muted
                                    }),
                            )
                            .fill(if active {
                                palette.popup_selected_bg
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(1.0_f32, palette.hairline))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() {
                                config.scroll_speed = preset;
                                changed = true;
                            }
                        }
                    });
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let reset_btn = egui::Button::new("Reset Defaults")
                    .min_size(Vec2::new(108.0, 26.0))
                    .corner_radius(CornerRadius::same(5));
                if ui
                    .add(reset_btn)
                    .on_hover_text("Restore Sans-Serif font, 20 px size, and 1.0x scroll speed")
                    .clicked()
                {
                    config.font_family = EditorFontFamily::SansSerif;
                    config.font_size = AppConfig::DEFAULT_FONT_SIZE;
                    config.scroll_speed = AppConfig::DEFAULT_SCROLL_SPEED;
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close_btn = egui::Button::new("Close")
                        .min_size(Vec2::new(108.0, 26.0))
                        .corner_radius(CornerRadius::same(5));
                    if ui.add(close_btn).clicked() {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked {
        *open = false;
    }

    changed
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
    let (win_w, _win_h, max_w, max_h) = clamped_modal_bounds(ctx, 410.0, 340.0);
    let content_max_h = (max_h - 92.0).max(80.0);
    let mut close_clicked = false;

    Window::new("About SyllaRhyme")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -14.0])
        .constrain_to(ctx.content_rect().shrink(6.0))
        .max_width(max_w)
        .max_height(max_h)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width((win_w - 32.0).max(200.0));

            ScrollArea::vertical()
                .max_height(content_max_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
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

                    ui.horizontal_wrapped(|ui| {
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
                    ui.horizontal_wrapped(|ui| {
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
                    ui.horizontal_wrapped(|ui| {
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
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new("License:")
                                .size(12.5)
                                .color(palette.text_muted),
                        );
                        ui.hyperlink_to(
                            egui::RichText::new("The Unlicense (Public Domain)")
                                .size(12.5)
                                .color(palette.accent),
                            UNLICENSE_URL,
                        );
                    });
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(Vec2::new(72.0, 26.0))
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

/// Modal popup documenting SyllaRhyme's features and workflows.
pub fn show_documentation_modal(ctx: &egui::Context, open: &mut bool, palette: &Palette) {
    if !*open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
        return;
    }

    let (win_w, win_h, max_w, max_h) = clamped_modal_bounds(ctx, 560.0, 480.0);
    let scroll_h = (win_h - 134.0).max(80.0);
    let mut close_clicked = false;

    Window::new("Documentation")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -14.0])
        .constrain_to(ctx.content_rect().shrink(6.0))
        .max_width(max_w)
        .max_height(max_h)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width((win_w - 32.0).max(200.0));

            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("SyllaRhyme Feature Guide")
                        .strong()
                        .size(15.0)
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("100% offline")
                            .size(11.0)
                            .color(palette.text_muted),
                    );
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("syllarhyme_docs_scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    doc_section(
                        ui,
                        "Syllable Counting & Section Tags",
                        &[
                            "Line totals appear in the left gutter (`Lines` toggle in the bottom bar).",
                            "Per-word syllable counts can be displayed **Inline** (under every word), on **Hover**, or **Off** (`Words` toggle).",
                            "Bracketed section headers like `[Verse 1]`, `[Chorus]`, or inline notes like `[whisper]` are automatically ignored from syllable and rhyme counts and act as stanza dividers.",
                            "Uses an embedded offline CMU Pronouncing Dictionary plus automatic prefix, contraction, colloquial (`drippin'`), and heuristic fallbacks.",
                        ],
                        palette,
                    );

                    doc_section(
                        ui,
                        "Live Rhyme & Phrase Highlighting",
                        &[
                            "Switch rhyme scope between **Stanza**, **Doc** (whole document), or **Off** (`Rhymes` toggle), and include or hide near/slant rhymes with the `Slant` toggle.",
                            "Rhyme families are differentiated by **10 colors** and **6 underline styles**: Solid, Double, and Wave for **perfect rhymes**; Dashed, Dotted, and Dash-Dot for **slant/near rhymes**.",
                            "Hovering over any rhyming word spotlights its entire rhyme family across the visible canvas.",
                        ],
                        palette,
                    );

                    doc_section(
                        ui,
                        "Rhyme Engine & Dictionary Options",
                        &[
                            "Open the **Engine** menu in the bottom bar to switch between **Phrase + Mosaic** (highlights multi-word phrases and mosaic rhymes like `got one` / `shotgun`) and **Classic (Word)**.",
                            "Toggle **Expanded Dictionary (173K)** to append rarer verified English words below everyday rhyme suggestions (works with both profiles).",
                            "Toggle **Highlight Same-Word Rhymes** to choose whether identical repeated words highlight together in the editor (same words are never suggested in popups).",
                        ],
                        palette,
                    );

                    doc_section(
                        ui,
                        "IntelliSense Suggestions & Pinning",
                        &[
                            "Press `Ctrl+Space` to open rhyme suggestions for your pinned word, the word at your cursor, a selected multi-word phrase (mosaic + phrase suggestions), or the previous line's ending word.",
                            "`Alt+Click` or `Middle-Click` any word to **pin** it as your active rhyme target without moving your typing cursor (press `Esc` to unpin).",
                            "`Right-Click` any word to suggest rhymes at your cursor (replacing a single word or any multi-word selection), pin/unpin, or **Add / Remove** a custom rhyme pair against your currently pinned word.",
                            "While the popup is open, type letters to live-filter results or click syllable chips (`All`, `1`, `2`, `3`, `4+`).",
                        ],
                        palette,
                    );

                    doc_section(
                        ui,
                        "Custom Ranking & JSON Overrides",
                        &[
                            "Promote or demote suggestions directly in the popup using the inline arrows or `Alt+Up` / `Alt+Down`, remove a word from a target with `Del`, or hide a word globally with `Shift+Del`.",
                            "All custom rhyme pairs, rankings, and removals persist automatically across sessions.",
                            "Use the **Engine** menu to **Export** overrides to JSON, **Import (Merge / Replace)** custom lists, **Restore Last Backup**, or **Reset to Default**.",
                        ],
                        palette,
                    );

                    doc_section(
                        ui,
                        "Navigation, Editing & Settings",
                        &[
                            "Use the **document minimap** beside the vertical scrollbar to click-to-jump, drag-scrub, or scroll through long songs.",
                            "Double-click (and optionally hold & drag) selects word-by-word across lines (preserving contractions like `don't` and hyphenated words like `twenty-six`); triple-click (+ drag) selects line-by-line.",
                            "Native Undo (`Ctrl+Z`) and Redo (`Ctrl+Y` / `Ctrl+Shift+Z`) track both typing and rhyme insertions and clear the unsaved indicator if you undo back to the saved state.",
                            "Open **Settings** in the bottom bar to choose an editor **Font Family** (built-in or system Serif/Sans/Monospace), adjust **Font Size** (`13–34 px`, also via `Ctrl+=` / `Ctrl+-` / `Ctrl+Scroll`), and tune **Scroll Speed** (`0.25x–4.0x`).",
                            "Hover over the compact **`L · W · S · R`** counters in the bottom-right corner to view full line, word, syllable, and active-profile underlined rhyme counts.",
                        ],
                        palette,
                    );
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(Vec2::new(72.0, 26.0))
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

/// Modal popup presenting a clean categorized table of keyboard & mouse shortcuts.
pub fn show_shortcuts_modal(ctx: &egui::Context, open: &mut bool, palette: &Palette) {
    if !*open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *open = false;
        return;
    }

    let (win_w, win_h, max_w, max_h) = clamped_modal_bounds(ctx, 500.0, 460.0);
    let scroll_h = (win_h - 134.0).max(80.0);
    let mut close_clicked = false;

    Window::new("Shortcuts")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -14.0])
        .constrain_to(ctx.content_rect().shrink(6.0))
        .max_width(max_w)
        .max_height(max_h)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width((win_w - 32.0).max(200.0));

            ui.label(
                egui::RichText::new("Keyboard & Mouse Shortcuts")
                    .strong()
                    .size(15.0)
                    .color(palette.text_primary),
            );

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("syllarhyme_shortcuts_scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    shortcut_section(
                        ui,
                        "Rhymes & Pinning",
                        &[
                            ("Ctrl + Space", "Open rhyme suggestions (word, pin, or selected phrase)"),
                            ("Alt + Click", "Pin / unpin word as target without moving cursor"),
                            ("Middle-Click", "Pin / unpin word as target without moving cursor"),
                            ("Right-Click", "Word menu: suggest, pin, or add/remove custom rhyme"),
                            ("Esc", "Clear pinned rhyme target / close active popup"),
                        ],
                        palette,
                    );

                    shortcut_section(
                        ui,
                        "Inside Suggestion Popup",
                        &[
                            ("Up / Down", "Move selection up or down"),
                            ("PgUp / PgDn", "Jump through suggestions"),
                            ("Enter / Tab", "Insert or replace with selected rhyme"),
                            ("Type letters", "Live-filter suggestions (Backspace clears)"),
                            ("Alt + Up / Down", "Rank selected rhyme higher / lower"),
                            ("Del", "Remove rhyme from this target word"),
                            ("Shift + Del", "Hide word globally from all rhyme lists"),
                        ],
                        palette,
                    );

                    shortcut_section(
                        ui,
                        "Editing & Selection",
                        &[
                            ("Ctrl + Z", "Undo"),
                            ("Ctrl + Y", "Redo"),
                            ("Ctrl + Shift + Z", "Redo (alternate)"),
                            ("Double-Click + Drag", "Select word-by-word across lines"),
                            ("Triple-Click + Drag", "Select line-by-line across lines"),
                        ],
                        palette,
                    );

                    shortcut_section(
                        ui,
                        "Display & Zoom",
                        &[
                            ("Ctrl + Shift + L", "Toggle line syllable gutter"),
                            ("Ctrl + Shift + W", "Cycle word syllables (Inline / Hover / Off)"),
                            ("Ctrl + Shift + R", "Cycle rhyme scope (Stanza / Doc / Off)"),
                            ("Ctrl + = / -", "Zoom font size in / out"),
                            ("Ctrl + Scroll", "Zoom font size in / out with mouse wheel"),
                            ("Ctrl + 0", "Reset font size to default"),
                        ],
                        palette,
                    );

                    shortcut_section(
                        ui,
                        "Files",
                        &[
                            ("Ctrl + N", "New note"),
                            ("Ctrl + O", "Open file..."),
                            ("Ctrl + S", "Save"),
                            ("Ctrl + Shift + S", "Save As..."),
                        ],
                        palette,
                    );
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(Vec2::new(72.0, 26.0))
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

    let (win_w, win_h, max_w, max_h) = clamped_modal_bounds(ctx, 540.0, 460.0);
    let scroll_h = (win_h - 134.0).max(80.0);
    let mut close_clicked = false;

    Window::new("Release Notes")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, -14.0])
        .constrain_to(ctx.content_rect().shrink(6.0))
        .max_width(max_w)
        .max_height(max_h)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width((win_w - 32.0).max(200.0));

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
                .id_salt("syllarhyme_changelog_scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    render_changelog_markdown(ui, CHANGELOG_MD, palette);
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("Close")
                    .min_size(Vec2::new(72.0, 26.0))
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

fn doc_section(ui: &mut egui::Ui, title: &str, bullets: &[&str], palette: &Palette) {
    ui.label(
        egui::RichText::new(title)
            .strong()
            .size(13.0)
            .color(palette.accent),
    );
    ui.add_space(3.0);
    for &item in bullets {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(
                egui::RichText::new("  •  ")
                    .size(12.0)
                    .color(palette.text_muted),
            );
            render_inline_formatted(ui, item, palette);
        });
        ui.add_space(2.5);
    }
    ui.add_space(8.0);
}

fn shortcut_section(ui: &mut egui::Ui, title: &str, rows: &[(&str, &str)], palette: &Palette) {
    ui.label(
        egui::RichText::new(title)
            .strong()
            .size(13.0)
            .color(palette.accent),
    );
    ui.add_space(4.0);
    let key_col_w = 148.0_f32.min(ui.available_width() * 0.42);
    for &(keys, desc) in rows {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(key_col_w, 18.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    Frame::new()
                        .fill(palette.bar_bg)
                        .stroke(Stroke::new(1.0_f32, palette.hairline))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(keys)
                                    .monospace()
                                    .size(11.0)
                                    .color(palette.pin_color),
                            );
                        });
                },
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(desc)
                    .size(12.0)
                    .color(palette.text_primary),
            );
        });
        ui.add_space(3.0);
    }
    ui.add_space(8.0);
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

/// Lightweight inline renderer supporting `**bold**` and `` `code` `` spans in docs/changelog bullets.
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
