use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use eframe::egui::{
    self, Color32, Event, ImageData, PointerButton, Pos2, RawInput, Rect, TextureId, Vec2,
    epaint::Primitive,
};

use crate::app::SyllaRhymeApp;
use crate::config::{EditorFontFamily, RhymeProfile, ThemeMode};

struct TextureStore {
    textures: HashMap<TextureId, (usize, usize, Vec<[u8; 4]>)>,
}

impl TextureStore {
    fn new() -> Self {
        Self {
            textures: HashMap::new(),
        }
    }

    fn apply_delta(&mut self, delta: &egui::TexturesDelta) {
        for (id, image_delta) in &delta.set {
            let (iw, ih, pixels): (usize, usize, Vec<[u8; 4]>) = match &image_delta.image {
                ImageData::Color(c) => (
                    c.size[0],
                    c.size[1],
                    c.pixels
                        .iter()
                        .map(|p| [p.r(), p.g(), p.b(), p.a()])
                        .collect(),
                ),
            };

            if let Some([ox, oy]) = image_delta.pos {
                if let Some((tw, th, existing)) = self.textures.get_mut(id) {
                    for y in 0..ih {
                        let dy = oy + y;
                        if dy >= *th {
                            continue;
                        }
                        for x in 0..iw {
                            let dx = ox + x;
                            if dx < *tw {
                                existing[dy * *tw + dx] = pixels[y * iw + x];
                            }
                        }
                    }
                }
            } else {
                self.textures.insert(*id, (iw, ih, pixels));
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    #[inline]
    fn sample_bilinear(&self, id: TextureId, u: f32, v: f32) -> [f32; 4] {
        let Some((tw, th, pix)) = self.textures.get(&id) else {
            return [1.0, 1.0, 1.0, 1.0];
        };
        if *tw == 0 || *th == 0 {
            return [1.0, 1.0, 1.0, 1.0];
        }
        let fx = (u.clamp(0.0, 1.0) * (*tw as f32) - 0.5).clamp(0.0, (*tw - 1) as f32);
        let fy = (v.clamp(0.0, 1.0) * (*th as f32) - 0.5).clamp(0.0, (*th - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(*tw - 1);
        let y1 = (y0 + 1).min(*th - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let p00 = pix[y0 * *tw + x0];
        let p10 = pix[y0 * *tw + x1];
        let p01 = pix[y1 * *tw + x0];
        let p11 = pix[y1 * *tw + x1];

        let mut out = [0.0_f32; 4];
        for c in 0..4 {
            let top = p00[c] as f32 * (1.0 - tx) + p10[c] as f32 * tx;
            let bot = p01[c] as f32 * (1.0 - tx) + p11[c] as f32 * tx;
            out[c] = (top * (1.0 - ty) + bot * ty) / 255.0;
        }
        out
    }
}

fn rasterize_primitives(
    primitives: &[egui::ClippedPrimitive],
    textures: &TextureStore,
    width: usize,
    height: usize,
    roi_px: (usize, usize, usize, usize),
    ppp: f32,
    clear_bg: Color32,
) -> Vec<u8> {
    let (rx0, ry0, rx1, ry1) = roi_px;
    let rw = rx1.saturating_sub(rx0).max(1);
    let rh = ry1.saturating_sub(ry0).max(1);
    let mut fb = vec![[0.0_f32; 4]; rw * rh];
    let bg = [
        clear_bg.r() as f32 / 255.0,
        clear_bg.g() as f32 / 255.0,
        clear_bg.b() as f32 / 255.0,
        1.0,
    ];
    fb.fill(bg);

    for cp in primitives {
        let Primitive::Mesh(mesh) = &cp.primitive else {
            continue;
        };
        let cx0 = ((cp.clip_rect.min.x * ppp).floor() as isize)
            .clamp(rx0 as isize, rx1 as isize) as usize;
        let cy0 = ((cp.clip_rect.min.y * ppp).floor() as isize)
            .clamp(ry0 as isize, ry1 as isize) as usize;
        let cx1 = ((cp.clip_rect.max.x * ppp).ceil() as isize)
            .clamp(rx0 as isize, rx1 as isize) as usize;
        let cy1 = ((cp.clip_rect.max.y * ppp).ceil() as isize)
            .clamp(ry0 as isize, ry1 as isize) as usize;
        let _ = (width, height);
        if cx0 >= cx1 || cy0 >= cy1 {
            continue;
        }

        for tri in mesh.indices.as_chunks::<3>().0 {
            let v0 = &mesh.vertices[tri[0] as usize];
            let v1 = &mesh.vertices[tri[1] as usize];
            let v2 = &mesh.vertices[tri[2] as usize];

            let x0 = v0.pos.x * ppp;
            let y0 = v0.pos.y * ppp;
            let x1 = v1.pos.x * ppp;
            let y1 = v1.pos.y * ppp;
            let x2 = v2.pos.x * ppp;
            let y2 = v2.pos.y * ppp;

            let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
            if area.abs() < 1e-6 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = (x0.min(x1).min(x2).floor() as isize).max(cx0 as isize) as usize;
            let max_x = (x0.max(x1).max(x2).ceil() as isize).min(cx1 as isize) as usize;
            let min_y = (y0.min(y1).min(y2).floor() as isize).max(cy0 as isize) as usize;
            let max_y = (y0.max(y1).max(y2).ceil() as isize).min(cy1 as isize) as usize;
            if min_x >= max_x || min_y >= max_y {
                continue;
            }

            let c0 = [
                v0.color.r() as f32 / 255.0,
                v0.color.g() as f32 / 255.0,
                v0.color.b() as f32 / 255.0,
                v0.color.a() as f32 / 255.0,
            ];
            let c1 = [
                v1.color.r() as f32 / 255.0,
                v1.color.g() as f32 / 255.0,
                v1.color.b() as f32 / 255.0,
                v1.color.a() as f32 / 255.0,
            ];
            let c2 = [
                v2.color.r() as f32 / 255.0,
                v2.color.g() as f32 / 255.0,
                v2.color.b() as f32 / 255.0,
                v2.color.a() as f32 / 255.0,
            ];

            let is_solid_white_uv = v0.uv == v1.uv && v1.uv == v2.uv;

            for py in min_y..max_y {
                let y = py as f32 + 0.5;
                let row_off = (py - ry0) * rw;
                for px in min_x..max_x {
                    let x = px as f32 + 0.5;
                    let w0 = ((x1 - x) * (y2 - y) - (x2 - x) * (y1 - y)) * inv_area;
                    let w1 = ((x2 - x) * (y0 - y) - (x0 - x) * (y2 - y)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }

                    let vc = [
                        (c0[0] * w0 + c1[0] * w1 + c2[0] * w2).clamp(0.0, 1.0),
                        (c0[1] * w0 + c1[1] * w1 + c2[1] * w2).clamp(0.0, 1.0),
                        (c0[2] * w0 + c1[2] * w1 + c2[2] * w2).clamp(0.0, 1.0),
                        (c0[3] * w0 + c1[3] * w1 + c2[3] * w2).clamp(0.0, 1.0),
                    ];

                    let src = if is_solid_white_uv {
                        vc
                    } else {
                        let u = v0.uv.x * w0 + v1.uv.x * w1 + v2.uv.x * w2;
                        let v = v0.uv.y * w0 + v1.uv.y * w1 + v2.uv.y * w2;
                        let tc = textures.sample_bilinear(mesh.texture_id, u, v);
                        [vc[0] * tc[0], vc[1] * tc[1], vc[2] * tc[2], vc[3] * tc[3]]
                    };

                    if src[3] <= 0.0 {
                        continue;
                    }
                    let dst = &mut fb[row_off + (px - rx0)];
                    let inv_a = 1.0 - src[3];
                    dst[0] = (src[0] + dst[0] * inv_a).clamp(0.0, 1.0);
                    dst[1] = (src[1] + dst[1] * inv_a).clamp(0.0, 1.0);
                    dst[2] = (src[2] + dst[2] * inv_a).clamp(0.0, 1.0);
                    dst[3] = (src[3] + dst[3] * inv_a).clamp(0.0, 1.0);
                }
            }
        }
    }

    let mut out = Vec::with_capacity(rw * rh * 4);
    for p in fb {
        out.push((p[0] * 255.0).round() as u8);
        out.push((p[1] * 255.0).round() as u8);
        out.push((p[2] * 255.0).round() as u8);
        out.push(255);
    }
    out
}

fn save_png(rgba: &[u8], width: usize, height: usize, out_png: &Path) {
    let tmp_rgba = out_png.with_extension("rgba");
    fs::write(&tmp_rgba, rgba).expect("write temp rgba");

    let status = Command::new("magick")
        .args([
            "-size",
            &format!("{width}x{height}"),
            "-depth",
            "8",
            &format!("rgba:{}", tmp_rgba.display()),
            "-strip",
            &out_png.display().to_string(),
        ])
        .status()
        .expect("magick convert failed");
    let _ = fs::remove_file(&tmp_rgba);
    assert!(status.success(), "magick failed for {}", out_png.display());
}

struct Harness {
    ctx: egui::Context,
    app: SyllaRhymeApp,
    textures: TextureStore,
    logical_size: Vec2,
    ppp: f32,
    time: f64,
}

impl Harness {
    fn new(song_path: PathBuf, logical_size: Vec2, ppp: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        let app = SyllaRhymeApp::new(&ctx, Some(song_path));
        Self {
            ctx,
            app,
            textures: TextureStore::new(),
            logical_size,
            ppp,
            time: 1.0,
        }
    }

    fn step(&mut self, events: Vec<Event>, dt: f64) -> egui::FullOutput {
        self.time += dt;
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.logical_size)),
            time: Some(self.time),
            focused: true,
            events,
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point =
            Some(self.ppp);
        let out = self.ctx.run(raw, |ctx| {
            self.app.update_ui(ctx);
        });
        self.textures.apply_delta(&out.textures_delta);
        out
    }

    fn capture(&mut self, hover: Option<Pos2>, crop: Option<Rect>, clear: Color32, out_path: &Path) {
        let evs = hover.map(|p| vec![Event::PointerMoved(p)]).unwrap_or_default();
        let out = self.step(evs, 0.016);
        let primitives = self.ctx.tessellate(out.shapes, self.ppp);
        let w = (self.logical_size.x * self.ppp).round() as usize;
        let h = (self.logical_size.y * self.ppp).round() as usize;
        let roi = if let Some(r) = crop {
            let x0 = ((r.min.x * self.ppp).floor() as isize).clamp(0, w as isize) as usize;
            let y0 = ((r.min.y * self.ppp).floor() as isize).clamp(0, h as isize) as usize;
            let x1 = ((r.max.x * self.ppp).ceil() as isize).clamp(0, w as isize) as usize;
            let y1 = ((r.max.y * self.ppp).ceil() as isize).clamp(0, h as isize) as usize;
            (x0, y0, x1, y1)
        } else {
            (0, 0, w, h)
        };
        let rgba = rasterize_primitives(&primitives, &self.textures, w, h, roi, self.ppp, clear);
        save_png(&rgba, roi.2 - roi.0, roi.3 - roi.1, out_path);
        eprintln!("Saved {}", out_path.display());
    }
}

#[test]
#[ignore = "Generates README screenshots into docs/screenshots/ from TestLyrics/The Perfect Woman.txt"]
fn generate_readme_screenshots() {
    let song_path = PathBuf::from("TestLyrics/The Perfect Woman.txt");
    assert!(song_path.exists(), "Expected TestLyrics/The Perfect Woman.txt");

    let out_dir = PathBuf::from("docs/screenshots");
    fs::create_dir_all(&out_dir).expect("create docs/screenshots");

    let logical = Vec2::new(1000.0, 680.0);
    let ppp = 2.0_f32;
    let dark_bg = Color32::from_rgb(22, 23, 27);
    let light_bg = Color32::from_rgb(250, 249, 245);

    let mut h = Harness::new(song_path, logical, ppp);
    h.app.configure_for_screenshot(
        ThemeMode::Dark,
        RhymeProfile::PhraseMosaic,
        EditorFontFamily::SystemSans,
        19.0,
        false,
    );
    for _ in 0..4 {
        h.step(vec![], 0.016);
    }

    // 1. Full window Dark Theme overview.
    h.capture(None, None, dark_bg, &out_dir.join("01_overview_dark.png"));

    // 2. Zoomed-in feature crop: Rhyme hover spotlight + underline patterns + inline syllables in Verse 1.
    let sight_pos = Pos2::new(268.0, 344.0);
    h.step(vec![Event::PointerMoved(sight_pos)], 0.016);
    h.capture(
        Some(sight_pos),
        Some(Rect::from_min_max(Pos2::new(30.0, 16.0), Pos2::new(455.0, 425.0))),
        dark_bg,
        &out_dir.join("02_rhyme_spotlight.png"),
    );

    // 3. Zoomed-in feature crop: Pinned target ("night") + IntelliSense rhyme popup with inline rank/remove icons.
    h.step(vec![Event::PointerMoved(Pos2::new(900.0, 50.0))], 0.016);
    h.app.pin_word_for_screenshot("night");
    h.app
        .open_popup_for_screenshot(&h.ctx.clone(), "night", Pos2::new(355.0, 75.0), 1);
    for _ in 0..3 {
        h.step(vec![], 0.016);
    }
    h.capture(
        None,
        Some(Rect::from_min_max(Pos2::new(35.0, 60.0), Pos2::new(750.0, 465.0))),
        dark_bg,
        &out_dir.join("03_rhyme_suggestions.png"),
    );

    // 4. Zoomed-in feature crop: Right-click context menu with active pin ("been") showing custom rhyme add option.
    h.app.clear_popups_for_screenshot();
    h.step(vec![Event::PointerMoved(Pos2::new(390.0, 368.0))], 0.016);
    h.app.pin_word_for_screenshot("been");
    h.app
        .open_context_menu_for_screenshot("night", Pos2::new(305.0, 240.0));
    for _ in 0..3 {
        h.step(vec![], 0.016);
    }
    h.capture(
        Some(Pos2::new(390.0, 368.0)),
        Some(Rect::from_min_max(Pos2::new(35.0, 70.0), Pos2::new(630.0, 430.0))),
        dark_bg,
        &out_dir.join("04_right_click_menu.png"),
    );

    // 5. Zoomed-in feature crop: Minimap (with viewport slider visible!) + scrollbar + hovered L/W/S/R tooltip.
    h.app.clear_popups_for_screenshot();
    let stats_hover = Pos2::new(925.0, 664.0);
    h.step(vec![Event::PointerMoved(stats_hover)], 0.05);
    for _ in 0..6 {
        h.step(vec![], 0.25);
    }
    h.capture(
        None,
        Some(Rect::from_min_max(Pos2::new(605.0, 0.0), Pos2::new(1000.0, 680.0))),
        dark_bg,
        &out_dir.join("05_minimap_and_stats.png"),
    );

    // 6. Zoomed-in feature crop: Engine menu open (profiles, 173K toggle, Same-Word toggle, JSON overrides).
    eprintln!("Preparing 06_engine_menu...");
    let engine_btn = Pos2::new(194.0, 664.0);
    h.step(vec![Event::PointerMoved(engine_btn)], 0.05);
    h.step(
        vec![Event::PointerButton {
            pos: engine_btn,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        0.02,
    );
    h.step(
        vec![Event::PointerButton {
            pos: engine_btn,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        0.05,
    );
    for _ in 0..2 {
        h.step(vec![], 0.02);
    }
    h.capture(
        None,
        Some(Rect::from_min_max(Pos2::new(0.0, 315.0), Pos2::new(470.0, 680.0))),
        dark_bg,
        &out_dir.join("06_engine_menu.png"),
    );

    // 7. Full window Light Theme + Settings popup open.
    eprintln!("Preparing 07_settings_light...");
    h.app.clear_popups_for_screenshot();
    h.step(
        vec![Event::PointerButton {
            pos: Pos2::new(500.0, 200.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        0.02,
    );
    h.step(
        vec![Event::PointerButton {
            pos: Pos2::new(500.0, 200.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        0.02,
    );
    h.app.configure_for_screenshot(
        ThemeMode::Light,
        RhymeProfile::PhraseMosaic,
        EditorFontFamily::SystemSans,
        19.0,
        false,
    );
    h.app.open_settings_for_screenshot(true);
    for _ in 0..4 {
        h.step(vec![], 0.02);
    }
    h.capture(None, None, light_bg, &out_dir.join("07_settings_light.png"));
}
