# SyllaRhyme

A minimalist, distraction-free Rust notepad editor designed for songwriting and poetry — with live syllable tracking, internal & end-rhyme highlighting, and caret-preserving offline rhyme suggestions.

Built with pure Rust (`eframe` / `egui` + `phonetik` + `rfd`) for **Linux** (Wayland & X11) and **Windows**.

## Features

- **Distraction-Free Canvas**: Calm, paper-like writing view with automatic/toggleable Dark & Light themes and a slim bottom status bar.
- **Line & Word Syllable Tracking**:
  - **Line gutter**: Displays each line's syllable total in place of line numbers (aligned accurately even across soft-wrapped lines).
  - **Word syllables**: Choose between small numbers rendered cleanly below each word (`Inline`), hover tooltips (`Hover`), or `Off`.
  - **Section tag awareness**: Bracketed lyric headers and cues like `[Verse 1]`, `[Chorus]`, or inline `[whisper]` are automatically muted and excluded from syllable counts and rhyme detection (with tag-only lines acting as stanza breaks).
- **Internal & End-Rhyme Detection**:
  - Highlights both end rhymes (`face` / `pace`) and internal rhymes (`dripping` / `slipping`) across lines, plus strong slant/near rhymes (`down` / `inbound` with a dashed underline).
  - Hovering any rhyming word softly spotlights all of its rhyme partners.
  - Configurable scope: per-stanza (blank-line separated), full-document, or off.
- **Caret-Preserving Rhyme Suggestions (100% Offline)**:
  - **Right-click any word** → *Suggest rhymes (at cursor)* to pick a rhyme and insert it at your current caret position without losing your place.
  - **Alt+Click** or **Middle-Click** any word (or right-click → *Pin*) to lock it as your active rhyme target, then press **`Ctrl+Space`** while typing to get ranked suggestions (`perfect` → `near` → `slant`) filtered by text or syllable count.
  - **Custom Rhyme Ranking & Filtering**: Rank any suggested rhyme higher (`↑` / `Alt+↑`) or lower (`↓` / `Alt+↓`), or remove unwanted matches (`×` / `Del` for the current target word, or `Shift+Click` / `Shift+Del` to hide globally). Overrides persist across sessions in `rhyme_overrides.json`.
  - With nothing pinned, **`Ctrl+Space`** suggests rhymes for the word under the cursor (or falls back to the previous line's end word when on whitespace).

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+Space` | Open rhyme suggestions (pinned target, word at cursor, or previous line's end word) |
| `Alt+Click` / `Middle-Click` word | Pin or unpin word as rhyme target without moving caret |
| `Right-Click` word | Context menu: Suggest rhymes at cursor / Pin target |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` | New / Open / Save / Save As |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Increase / Decrease / Reset font size |
| `Ctrl+Shift+L` | Toggle line syllable gutter |
| `Ctrl+Shift+W` | Cycle word syllables (`Inline` → `Hover` → `Off`) |
| `Ctrl+Shift+R` | Cycle rhyme scope (`Stanza` → `Doc` → `Off`) |
| `Esc` | Cancel popup / clear pinned target |

## Building & Running

```bash
# Run in debug mode (optionally opening a file)
cargo run -- path/to/lyrics.txt

# Build optimized native release binary
cargo build --release

# Run unit tests
cargo test
```

The offline CMU Pronouncing Dictionary (~126K words) is embedded directly in the binary — no internet connection or external dictionary files are required at runtime.
