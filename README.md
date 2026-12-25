<p align="center">
  <img src="assets/icons/syllarhyme_256.png" alt="SyllaRhyme Icon" width="96" />
</p>

<h1 align="center">SyllaRhyme</h1>

<p align="center">
  A minimalist, distraction-free Rust notepad editor designed for songwriting and poetry — featuring live syllable tracking, multi-word phrase &amp; rhyme highlighting, a document minimap, and 100% offline caret-preserving rhyme suggestions.
</p>

<p align="center">
  Built with pure Rust (<code>eframe</code> / <code>egui</code> + <code>phonetik</code> + <code>rfd</code>) for <strong>Linux</strong> (Wayland &amp; X11) and <strong>Windows</strong>.<br/>
  Created by <strong>Illutari</strong> — <a href="https://illutari.xyz/">illutari.xyz</a> · <a href="https://github.com/illutari/SyllaRhyme">GitHub</a> · <a href="https://unlicense.org/">The Unlicense</a>
</p>

![SyllaRhyme Dark Theme Overview](docs/screenshots/01_overview_dark.png)

## Feature Showcase

| Live Syllables, Underline Patterns & Hover Spotlight | Offline IntelliSense Rhyme Suggestions & Ranking |
| :---: | :---: |
| ![Rhyme Spotlight and Inline Syllables](docs/screenshots/02_rhyme_spotlight.png) | ![IntelliSense Rhyme Suggestions Popup](docs/screenshots/03_rhyme_suggestions.png) |
| *Line totals in the gutter, inline word syllables, muted `[Section]` headers, 6 underline styles (perfect vs. slant), and hover rhyme-family spotlighting.* | *`Ctrl+Space` or right-click popup with live typing filter, syllable chips (`All`, `1`, `2`, `3`, `4+`), pinned targets, and inline `↑` / `↓` / `×` ranking & removal.* |

| Zero-Caret-Movement Right-Click & Custom Rhymes | Rhyme Profiles, 173K Dictionary & JSON Overrides |
| :---: | :---: |
| ![Right-Click Context Menu with Active Pin](docs/screenshots/04_right_click_menu.png) | ![Engine Menu Profiles and Overrides](docs/screenshots/06_engine_menu.png) |
| *Pin a target with `Alt+Click` and right-click any word to suggest rhymes at your cursor or add/remove custom rhyme pairs on the fly without moving your caret.* | *Switch between **Phrase + Mosaic** and **Classic (Word)**, toggle the **173K Expanded Dictionary** or **Same-Word Rhymes**, and export/import JSON overrides.* |

| Document Minimap, Scrollbar & Live Counters | Light Theme & Persistent Settings |
| :---: | :---: |
| <img src="docs/screenshots/05_minimap_and_stats.png" alt="Document Minimap and Live Stats Tooltip" height="360" /> | ![Light Theme and Settings Dialog](docs/screenshots/07_settings_light.png) |
| *VS Code / Kate style minimap with rhyme-tinted micro-text alongside the vertical scrollbar, plus compact `L · W · S · R` counters with a full-word hover tooltip.* | *Warm paper Light Theme and Settings modal for Font Family (built-in & system fonts), Font Size (`13–34 px`), live preview, and Scroll Speed (`0.25x–4.0x`).* |

## Features

- **Distraction-Free Canvas & Minimap**:
  - Calm, centered writing view with **Auto / Dark / Light** themes, live zoom (`Ctrl+=` / `Ctrl+-` / `Ctrl+Scroll` / `Ctrl+0`), and a persistent **Settings** dialog (built-in & system Font Family selector, Font Size slider/presets, and `0.25x`–`4.0x` Scroll Speed multiplier).
  - VS Code / Kate style **document minimap** alongside the vertical scrollbar with click-to-jump, drag scrubbing, wheel scrolling, and a cursor-position tick.
  - Compact bottom-right **`L · W · S · R`** live counters (lines, words, syllables, and active-profile underlined rhymes) with a full-word hover tooltip.
- **Line & Word Syllable Tracking**:
  - **Line gutter**: Displays each line's syllable total aligned accurately even across soft-wrapped lines.
  - **Word syllables**: Switch between **Inline** numerals below each word, **Hover** tooltips, or **Off**.
  - **Section tag awareness**: Bracketed headers and cues like `[Verse 1]`, `[Chorus]`, or inline `[whisper]` are automatically muted and excluded from syllable/rhyme counts, with tag-only lines acting as stanza dividers.
- **Rhyme & Multi-Word Phrase Highlighting**:
  - **10 colors × 6 underline styles**: Solid, Double, and Wave for **perfect rhymes**; Dashed, Dotted, and Dash-Dot for **slant/near rhymes**, with hover spotlighting across an entire rhyme family.
  - **Two Rhyme Profiles** in the `Engine` menu: **Phrase + Mosaic** (continuous multi-word phrases and mosaic cadences like `got one` / `shotgun`) and **Classic (Word)**, plus independent **Expanded Dictionary (173K)** and **Highlight Same-Word Rhymes** toggles.
  - Configurable rhyme scope (**Stanza**, **Doc**, or **Off**) and **Slant** toggle.
- **Offline IntelliSense Suggestions & Custom Overrides**:
  - **`Ctrl+Space`** opens ranked suggestions (`perfect` → `near` → `slant`) for your pinned word, the word at the cursor, a selected multi-word phrase (mosaic + phrase suggestions), or the previous line's end word—with live typing filter and syllable-count chips.
  - **`Alt+Click`** or **`Middle-Click`** any word to pin/unpin it without moving your cursor.
  - **`Right-Click`** any word to suggest rhymes at your cursor (replacing a single word or any multi-word selection), pin/unpin, or add/remove custom rhyme pairs relative to your pinned word.
  - Persistent per-word ranking (`Alt+Up`/`Alt+Down`), removal (`Del`), and global hiding (`Shift+Del`), plus JSON **Export**, **Import (Merge / Replace)**, **Restore Last Backup**, and **Reset to Default**.
- **Native Editing Ergonomics**:
  - Native **Undo (`Ctrl+Z`)** and **Redo (`Ctrl+Y` / `Ctrl+Shift+Z`)** with word-aware coalescing and saved-state tracking.
  - Reliable **double-click (+ drag)** word-by-word selection (preserving contractions like `don't` and hyphenated words like `twenty-six`) and **triple-click (+ drag)** line-by-line selection.
  - Keyboard-navigable Unsaved Changes dialog auto-focused on **Save**.

## Keyboard & Mouse Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+Space` | Open rhyme suggestions (pinned word, word at cursor, selected phrase, or previous line's end word) |
| `Alt+Click` / `Middle-Click` | Pin or unpin word as rhyme target without moving caret |
| `Right-Click` word | Word menu: suggest rhymes at cursor, pin/unpin, or add/remove custom rhyme pair |
| `Alt+Up` / `Alt+Down` *(popup)* | Rank selected rhyme suggestion higher / lower |
| `Del` / `Shift+Del` *(popup)* | Remove rhyme for target word / hide word globally |
| `Ctrl+Z` / `Ctrl+Y` (`Ctrl+Shift+Z`) | Undo / Redo |
| `Double-Click (+ Drag)` / `Triple-Click (+ Drag)` | Select word-by-word / line-by-line across lines |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` | New / Open / Save / Save As |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+Scroll` / `Ctrl+0` | Zoom font size in / out / reset |
| `Ctrl+Shift+L` | Toggle line syllable gutter |
| `Ctrl+Shift+W` | Cycle word syllables (`Inline` → `Hover` → `Off`) |
| `Ctrl+Shift+R` | Cycle rhyme scope (`Stanza` → `Doc` → `Off`) |
| `Esc` | Close active popup / clear pinned target |

## Building & Running

```bash
# Run in debug mode (optionally opening a file)
cargo run -- path/to/lyrics.txt

# Build optimized native release binary
cargo build --release

# Run unit tests
cargo test
```

All phonetic dictionaries (126K+ CMU Pronouncing Dictionary, 22.8K common English word list, and 150K+ expanded `enable1` dictionary) are embedded directly in the compiled binary — no internet connection or external files are required at runtime.
