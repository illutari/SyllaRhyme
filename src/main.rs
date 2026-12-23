#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod phonetics;
mod theme;
mod ui;

use std::path::PathBuf;

use eframe::egui;

use crate::app::SyllaRhymeApp;

fn main() -> eframe::Result<()> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).and_then(|a| a.to_str()) == Some("--analyze")
        && let Some(path) = args.get(2)
    {
        run_cli_analyze(PathBuf::from(path));
        return Ok(());
    }

    let initial_file = args.get(1).cloned().map(PathBuf::from);

    let native_options = eframe::NativeOptions {
        // On Linux/Wayland (e.g. Hyprland/Omarchy), the compositor already presents tear-free,
        // whereas EGL vsync (`eglSwapInterval(1)`) can block `eglSwapBuffers()` indefinitely
        // when a window is moved to an invisible workspace, causing compositor ping timeouts.
        // Keep vsync enabled on Windows/macOS.
        vsync: cfg!(not(target_os = "linux")),
        viewport: egui::ViewportBuilder::default()
            .with_app_id("syllarhyme")
            .with_title("SyllaRhyme")
            .with_inner_size([920.0, 720.0])
            .with_min_inner_size([480.0, 360.0]),
        ..Default::default()
    };

    eframe::run_native(
        "SyllaRhyme",
        native_options,
        Box::new(move |_cc| Ok(Box::new(SyllaRhymeApp::new(initial_file)))),
    )
}

fn run_cli_analyze(path: PathBuf) {
    let Ok(raw) = std::fs::read_to_string(&path) else {
        eprintln!("Could not read {}", path.display());
        return;
    };
    let text = raw.replace("\r\n", "\n");
    let mut engine = phonetics::PhoneticEngine::new();
    let overrides = phonetics::overrides::RhymeOverrides::default();
    let analysis = engine.analyze_document(
        &text,
        &overrides,
        phonetics::rhymes::RhymeScope::Stanza,
        true,
        false,
        config::RhymeProfile::PhraseMosaic,
    );
    println!(
        "=== {} ({} lines, {} words, {} syl, {} groups, {} phrases) ===",
        path.display(),
        analysis.lines.len(),
        analysis.words.len(),
        analysis.total_syllables,
        analysis.rhyme_groups.len(),
        analysis.phrase_spans.len()
    );
    for (gid, grp) in analysis.rhyme_groups.iter().enumerate() {
        if grp.word_indices.is_empty() {
            continue;
        }
        let items: Vec<String> = grp
            .word_indices
            .iter()
            .map(|&idx| {
                let w = &analysis.words[idx];
                let tag = match w.rhyme_strength {
                    Some(phonetics::rhymes::RhymeStrength::Perfect) => "P",
                    Some(phonetics::rhymes::RhymeStrength::Slant) => "S",
                    None => "?",
                };
                format!("{}(L{},{})", w.token.raw, w.token.line_idx + 1, tag)
            })
            .collect();
        println!("  G{gid:02}: {}", items.join(", "));
    }
    if !analysis.phrase_spans.is_empty() {
        println!("  -- Phrases --");
        for sp in &analysis.phrase_spans {
            let txt: Vec<&str> = (sp.first_word_idx..=sp.last_word_idx)
                .map(|i| analysis.words[i].token.raw.as_str())
                .collect();
            println!(
                "  G{:02} L{}: \"{}\" ({:?})",
                sp.group_id,
                analysis.words[sp.first_word_idx].token.line_idx + 1,
                txt.join(" "),
                sp.strength
            );
        }
    }
}
