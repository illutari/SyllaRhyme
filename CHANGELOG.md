# Release Notes

## v1.0.0 — Initial Release

### Core Architecture & Platform
- Built as a single self-contained native Rust binary (`eframe` / `egui` + `phonetik` + `rfd`) targeting **Linux** (Wayland & X11) and **Windows** with zero runtime network or external asset dependencies.
- Embedded 126K+ CMU Pronouncing Dictionary, 22.8K frequency-ranked common English lexicon, 150K+ lazily unpacked `enable1` literary dictionary, and compressed 128×128 RGBA application icon.
- Wayland/Hyprland compositor stability: disabled Linux EGL swap-blocking vsync, suppressed unfocused background caret repaints, cached theme `Visuals` transitions, and added native display refresh-rate pacing (`hyprctl` / `swaymsg` / 60 Hz fallback) to prevent GPU coil whine.

### Phonetic & Rhyme Analysis Engine
- Live line and word syllable resolution combining CMUdict lookup, productive prefix-stem stripping, colloquial dropped-`g` normalization, compound hyphenation, contraction coverage, and English heuristic estimation.
- Bracketed section-tag parser excluding `[Verse]`, `[Chorus]`, and inline `[...]` cues from syllable and rhyme analysis while treating tag-only lines as stanza boundaries.
- Dual engine profiles: **Phrase + Mosaic** (multi-word phrase extension, mosaic cadence matching, refrain tracking, and orphan-partner merging) and **Classic (Word)**, plus independent **Expanded Dictionary (173K)** and **Highlight Same-Word Rhymes** toggles.
- Multi-phase phonetic matching supporting pre-liquid schwa equivalence (`cruel`/`tool`), compound unreduced final vowels (`rewind`/`find`), post-vocalic `R` guards (`got`/`heart` excluded; `spark`/`heart` matched), r-colored feminine matches (`worry`/`bury`), feminine flap clustering, and a lazy feminine/polysyllabic vocabulary index for 2+ syllable near and dactylic suffix rhymes (`visually`, `musical`, `mixing`, `doesn't`).

### Editor, Navigation & Input
- Native platform-independent Undo (`Ctrl+Z`) and Redo (`Ctrl+Y` / `Ctrl+Shift+Z`) stack with word-boundary/pause coalescing, discrete programmatic edit checkpoints, caret restoration, and saved-revision dirty tracking.
- Custom glyph-height caret rendering and native multi-click selection engine supporting double-click (+ drag) word-by-word selection (preserving contractions and hyphenated tokens) and triple-click (+ drag) line-by-line selection with live drag highlighting.
- Pointer gesture interception for zero-caret-movement `Alt+Click` / `Middle-Click` word pinning and `Right-Click` word context menus, with full single-word and multi-word selection replacement on suggestion acceptance.
- VS Code / Kate style right-edge document minimap paired with a custom vertical scrollbar featuring 1:1 Galley-mapped micro-text rendering, click-to-jump, drag scrubbing, cursor-line marker, and configurable wheel scroll speed.

### UI, Settings & Customization
- Calm Omawrite-inspired Dark, Light, and System themes with 10 rhyme colors across 6 underline styles (Solid, Double, Wave for perfect rhymes; Dashed, Dotted, Dash-Dot for slant/near rhymes) and hover rhyme-family spotlighting.
- IntelliSense-style rhyme suggestion popup (`Ctrl+Space` or right-click) with live text filtering, syllable-count chips, phrase/mosaic synthesis for multi-word selections, and keyboard-gated scrolling.
- Persistent **Settings** dialog (Font Family dropdown with cross-platform system Serif/Sans/Monospace discovery and live preview, Font Size slider/presets, Scroll Speed `0.25x`–`4.0x` multiplier, and Reset Defaults) plus `Ctrl+=` / `Ctrl+-` / `Ctrl+Scroll` / `Ctrl+0` zoom.
- Compact bottom-right `L · W · S · R` live counters (lines, words, syllables, and active-profile underlined rhymes) with a full pluralized hover tooltip.
- Responsive viewport-clamped modals for **Settings**, **Documentation**, **Shortcuts**, **Release Notes**, **About SyllaRhyme**, **Reset Overrides**, and keyboard-navigable **Unsaved Changes** confirmation.

### Data & Persistence
- Persistent JSON user configuration (`config.json`) and custom rhyme overrides (`rhyme_overrides.json`) storing per-word rank boosts/demotions, custom rhyme pairs, per-target removals, and global blocks.
- Built-in JSON Export, Merge/Replace Import, automatic pre-reset/pre-import backup (`Restore Last Backup`), and Reset to Default.
