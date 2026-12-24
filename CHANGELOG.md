# Release Notes

## v0.1.0 — Initial Release

### Writing & Layout
- Distraction-free, Omawrite-inspired writing canvas with automatic Dark, Light, and System themes.
- Centered text sheet with live zoom (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`) and persistent settings.
- VS Code / Kate style document minimap alongside the vertical scrollbar with click-to-jump, drag scrubbing, mouse-wheel scrolling, and cursor position marker.
- Native Undo (`Ctrl+Z`) and Redo (`Ctrl+Y` / `Ctrl+Shift+Z`) with word-aware typing coalescing and saved-state tracking.
- Reliable double-click word selection (preserving contractions like `don't` and hyphenated words like `twenty-six`) and triple-click line selection.
- Keyboard-navigable Unsaved Changes prompt auto-focused on Save.

### Syllables & Structure
- Live line syllable counts in the left gutter (`Ctrl+Shift+L`).
- Per-word syllable counts with Inline, Hover, and Off display modes (`Ctrl+Shift+W`).
- Automatic ignoring of `[Verse 1]`, `[Chorus]`, and inline `[...]` section tags (treated as stanza dividers).
- Offline CMU Pronouncing Dictionary lookup plus prefix-stem, contraction, colloquial (`drippin'`), and English heuristic syllable fallback.

### Rhyme Highlighting & Multi-Word Phrases
- Stanza-scoped and Document-scoped rhyme highlighting (`Ctrl+Shift+R`) with Slant/Near rhyme toggle.
- 10 distinct colors combined with 6 underline patterns (Solid, Double, Wave for perfect rhymes; Dashed, Dotted, Dash-Dot for slant rhymes).
- Two selectable Rhyme Profiles: **Phrase + Mosaic** (continuous multi-word phrase & mosaic rhyme matching) and **Classic (Word)**.
- Optional **Highlight Same-Word Rhymes** toggle and independent **Expanded Dictionary (173K)** toggle.
- Refined phonetic matching including pre-liquid schwa equivalence (`cruel`/`tool`), compound unreduced finals (`rewind`/`find`), American English r-colored feminine matches (`worry`/`bury`), and feminine flap clustering.

### Rhyme Suggestions & Custom Overrides
- IntelliSense-style rhyme popup (`Ctrl+Space` or right-click) with live typing filter, syllable-count chips, and mosaic/phrase suggestions when a multi-word phrase is selected.
- Zero-caret-movement **Alt+Click** / **Middle-Click** word pinning and **Right-Click** context menu to suggest, pin, or add/remove custom rhyme pairs on the fly.
- Persistent per-word ranking (`Alt+Up`/`Alt+Down`), removal (`Del`), and global hiding (`Shift+Del`), plus JSON Export, Merge/Replace Import, automatic backup restore, and Reset to Default.
