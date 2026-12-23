# SyllaRhyme — Architecture & Implementation Plan

## 1. Vision & Goals

**SyllaRhyme** is a minimalist, distraction-free, cross-platform Rust note editor designed for lyricists, songwriters, and poets. Inspired by the clean, uncluttered aesthetic of [Omawrite](https://github.com/omacom/omawrite), SyllaRhyme keeps the writing canvas quiet and paper-like while weaving live phonetic intelligence directly into the text:

- **Real-time syllable tracking** at both the **line level** (a clean left gutter displaying each line's syllable total instead of line numbers) and the **word level** (subtle syllable count badges rendered directly underneath each word, or shown on hover, or toggled off).
- **Internal & end-rhyme detection** across lines — highlighting not just line-ending rhymes, but also internal rhymes within lines (e.g., *dripping* / *slipping*, *face* / *pace*, and strong slant rhymes like *down* / *inbound*) using a harmonious color-coded underline/accent scheme.
- **Caret-preserving rhyme suggestions** — allowing a writer to request rhyme suggestions for *any* word in the document without losing their current cursor position, via right-click or a pinned target word paired with `Ctrl+Space`.
- **100% offline phonetic engine** embedded directly into the native Rust binary with sub-millisecond lookups.
- **Cross-platform native binary** supporting **Linux** (Wayland & X11, primary development target) and **Windows** (Win32) from a single pure-Rust codebase.

---

## 2. Technology Stack

| Layer | Crate / Technology | Rationale |
|---|---|---|
| **GUI & Rendering** | `eframe` + `egui` | Pure Rust native GUI with strong Linux (Wayland/X11) and Windows support. Crucially, `TextEditOutput` exposes the laid-out `Galley` and `galley_pos`, giving exact per-glyph pixel rects for drawing inline word syllable numbers underneath words, custom rhyme underlines (solid vs. dashed/dotted for perfect vs. slant), line-gutter alignment, and pointer hit-testing without disturbing the editor caret. |
| **Offline Phonetics** | `phonetik` | Embeds a compact binary representation of the ~126K-word CMU Pronouncing Dictionary (~3.6 MB total) directly in the binary. Provides sub-millisecond word lookup (syllables, phonemes, stress), ranked rhyme search (perfect & near/slant), and pairwise phonetic comparison. |
| **Native File Dialogs** | `rfd` | Cross-platform native Open/Save dialogs (XDG Desktop Portal / GTK on Linux, Win32 Common Item Dialog on Windows). |
| **Persistence / Config** | `serde` + `serde_json` + `directories` | Lightweight saving of user preferences (theme, font size, syllable display modes, rhyme scope, slant rhyme toggle) to standard XDG / `%APPDATA%` paths. |

### Offline Binary Size Assessment
Embedding the ~126K-word CMU Pronouncing Dictionary via `phonetik`'s compact binary tables adds roughly **3.5–4 MB** to the release binary. Combined with `eframe`/`egui`, the full self-contained native release binary stays compact (~10–18 MB stripped) with zero external data files or network calls required.

---

## 3. Phonetic, Syllable & Rhyme Engine (`src/phonetics/`)

### 3.1 Tokenization & Span Tracking
- Parse the document text into logical lines (`\n` and `\r\n` normalized cleanly on save/load while preserving exact byte/char offsets in the live buffer).
- Extract word tokens with exact `(char_start, char_end, byte_start, byte_end, line_idx, stanza_idx, raw_text, normalized_text)`.
- Handle apostrophes/contractions (`don't`, `ain't`, `fallin'`), hyphenated compounds (`mid-air` → sum parts if compound isn't in dictionary), and trailing/leading punctuation cleanly.

### 3.2 Syllable Counting
1. **Primary lookup:** Query `phonetik` (CMUdict) for the normalized lowercase word (plus contraction/dropped-`g` normalization like `drippin'` → `dripping` when needed).
2. **Compound fallback:** For hyphenated words not in CMUdict, split on `-` and sum component syllables.
3. **Heuristic fallback (OOV words, slang, proper nouns):**
   - Count vowel groups (`[aeiouy]+`), adjust for silent trailing `-e` (except `-le` after a consonant like *table*), handle `-ed` / `-es` endings and common diphthongs/hiatuses (`ia`, `io`, `eo`), clamping to `>= 1` for alphabetic words.
   - Mark fallback counts as estimated (optionally noted in hover tooltip).
4. **Line totals:** Sum all word syllable counts per logical line. Blank lines display no count (clean gutter).

### 3.3 Rhyme Detection (Internal + End Rhymes, Perfect + Strong Slant)
The engine analyzes words across **both internal positions and line endings**:

1. **Scope:**
   - **Default: Per-stanza** (contiguous non-blank lines separated by one or more blank lines), preventing unrelated verses far apart from turning the whole document into a rainbow.
   - **Toggleable: Full-document scope** for shorter poems or continuous lyrics.
2. **Noise Filtering:**
   - Ignore single-character words (`a`, `I`) and a curated list of high-frequency unstressed function/stop words (`the`, `to`, `of`, `in`, `on`, `my`, `and`, `for`, `is`, `it`, `at`, `by`, `or`, `as`, `be`, `an`, `of`) for **automatic document-wide rhyme highlighting** so phrases like *"on my ... / on my ..."* don't drown out real rhymes.
   - Never form a rhyme group solely out of identical repeated words (e.g., *my* / *my* alone is not a rhyme, though if *sky* rhymes with *my* and *my* appears twice, or if the user explicitly requests suggestions for any word, suggestions still work for all words).
   - Require a rhyme group to connect words across **at least two distinct lines** by default (matching the cross-line rhyme goal, while still coloring all matching occurrences including internal repeats across those lines).
3. **Matching Tiers:**
   - **Perfect rhyme:** Identical stressed vowel nucleus + identical trailing phonemes from the last primary-stressed syllable onward, with differing preceding onset (e.g., `face` / `pace`, `dripping` / `slipping`).
   - **Strong slant / near rhyme:** Same stressed vowel nucleus with phonetically close coda (e.g., `down` `[AW1 N]` / `inbound` `[AW1 N D]`, where coda edit distance ≤ 1 or shared nasal/stop coda class), evaluated via `phonetik::compare` and phonetic feature similarity.
4. **Grouping & Color Assignment:**
   - Build connected rhyme clusters per scope (prioritizing perfect-rhyme clusters first, then attaching strong slant matches that meet the confidence threshold without merging unrelated clusters transitively).
   - Assign each active rhyme group a distinct color from a carefully tuned, accessible palette (separate palettes tuned for Dark and Light themes) so 8–10+ simultaneous rhyme families stay visually legible.
   - Visually differentiate **perfect rhymes** (clean solid colored underline + subtle tinted background/accent) from **slant rhymes** (dashed or softer underline in the group's color) so the writer can tell rhyme tightness at a glance.

### 3.4 Performance & Caching
- Cache word phonetic lookups (`HashMap<String, CachedWordInfo>`) so repeated words across edits cost O(1).
- Re-run document analysis only when the buffer version changes (incremented on text edits or scope/slant setting changes), keeping idle frame rendering near zero CPU.

---

## 4. Editor Canvas & Distraction-Free UI (`src/ui/`)

### 4.1 Omawrite-Inspired Aesthetic
- Generous centered writing column (comfortable max line width with soft horizontal margins on wide windows, dynamically adapting on narrower windows).
- Clean, calm typography (proportional serif or clean sans/mono choice, comfortable 18–20px default editor font size with generous line height when inline word syllables are enabled).
- Minimal chrome:
  - Subtle, slim **bottom status & toggle bar** (collapsible / unobtrusive) showing:
    - Filename & unsaved dot (`•`), quick File menu (New / Open / Save / Save As)
    - Pinned rhyme target indicator (if any, with one-click clear)
    - Compact toggles: `Line #` (gutter), `Word #` (`Inline` / `Hover` / `Off`), `Rhymes` (`Stanza` / `Doc` / `Off`), `Slant`, `Theme` (`System` / `Dark` / `Light`)
    - Total lines / words / syllables summary
  - No heavy ribbon, no bulky toolbars, no visual clutter.

### 4.2 Line Syllable Gutter
- Sectioned-off left margin beside the text canvas, subtly separated by whitespace or a hairline divider.
- Uses the laid-out `Galley` row positions so each logical line's syllable count aligns precisely with the first visual row of that line—even when long lines soft-wrap!
- Blank lines remain empty to preserve visual quiet.

### 4.3 Word Syllable Display Modes
1. **Inline below each word (Default):**
   - Increase `TextFormat::line_height` cleanly to leave breathing room beneath every line.
   - Query the `Galley` for the pixel bounding box of each word span and paint a small, low-contrast muted numeral centered right underneath the word (e.g., `1`, `2`, `3`).
2. **Hover-only:**
   - Standard compact line height; hovering over any word shows a crisp, minimal tooltip with word, syllable count, stress pattern, and rhyme group info.
3. **Off:**
   - Pure text canvas (line gutter can still remain active independently).

### 4.4 Rhyme Highlighting Overlay
- Drawn directly using each word's exact `Galley` rect(s) (even if a word spans or sits on a wrapped line):
  - **Perfect rhyme member:** Smooth colored underline beneath the word (placed just above the inline syllable numeral so the two never collide) plus an optional very subtle background tint on hover of any word in the same rhyme family (hovering one rhyming word softly spotlights all its rhyming partners!).
  - **Slant rhyme member:** Dashed/dotted underline in the same rhyme family color.
  - **Pinned target word:** Distinct subtle pill outline / bookmark underline so the user always knows which word `Ctrl+Space` is currently targeting.

---

## 5. Rhyme Suggestions & Caret-Preserving Targeting

Addressing the core workflow from `human_plan.md`:
> If the user has typed `"I see the light "` and wants rhymes for `"down"` on an earlier line, they should be able to trigger suggestions for `"down"` **without losing their caret position** after `"light "`.

### 5.1 Three Seamless Trigger Flows
1. **Right-Click Any Word (Zero Caret Movement):**
   - Hit-test the pointer position against laid-out word rects in the `Galley` **without** clicking/focusing the text cursor there.
   - Show a compact context menu for the clicked word:
     - **Suggest rhymes for `"<word>"`** (opens the rhyme suggestion popup; choosing a suggestion **inserts at the current caret**!)
     - **Pin `"<word>"` as rhyme target** (pins it for `Ctrl+Space` reuse)
     - **Unpin target** (if pinned)
     - Standard editor actions (Cut / Copy / Paste) when applicable.
2. **Alt+Click Any Word to Pin/Unpin Target (Zero Caret Movement):**
   - `Alt+Left-Click` on any word pins it as the active rhyme target (indicated visually on the word and in the status bar) without moving the caret.
   - `Alt+Click` the pinned word again (or press `Alt+Esc` / click clear in status bar) to unpin it.
3. **`Ctrl+Space` IntelliSense-Style Trigger:**
   - If a **target word is pinned**, immediately opens the rhyme suggestion popup targeting the pinned word, anchored right near the **current caret**.
   - If **no word is pinned**:
     - If the caret is inside or immediately touching a word, suggests rhymes for that word (and selecting a suggestion **replaces** that word, or if the user starts typing a prefix, filters rhymes!).
     - If the caret is on whitespace/end of line with no pinned target, falls back intelligently to suggesting rhymes for the **previous non-empty line's end word** (showing `"Rhymes for 'down' (prev line)"` in the popup header so it's always explicit and transparent!).

### 5.2 Rhyme Suggestion Popup UX
- Floating card anchored near the caret (clamped inside window bounds).
- Header shows: `Rhymes for "<target>"` (with syllable count & stress hint) + optional filter box / live typing filter + syllable filter tabs (`All`, `1`, `2`, `3+`).
- Results sorted **best → worst**:
  1. Perfect rhymes (sorted by quality/commonness & frequency/confidence)
  2. Strong slant / near rhymes (clearly badged as `slant` alongside their syllable count)
- **Keyboard-first control:**
  - `Up` / `Down`: move selection
  - `Enter` or `Tab`: accept and insert (replacing the active word if editing a word, or inserting cleanly at the caret if triggered from a pinned/right-clicked word) and restore focus to the editor
  - Typing characters while open: narrows the suggestion list in real time
  - `Esc` or clicking outside: cancels cleanly and keeps the caret untouched

---

## 6. File Workflow, Shortcuts & Portability

### 6.1 File Operations & CLI
- Support launching with an optional file path: `syllarhyme [path/to/file.txt]`
- Plain UTF-8 text / Markdown (`.txt`, `.md`, or any text file).
- Preserve or normalize `\r\n` vs `\n` cleanly across Windows and Linux.
- Unsaved-changes tracking (`is_dirty`) shown in window title (`SyllaRhyme — lyrics.txt •`) and prompt confirmation before discarding unsaved work on New/Open/Close.

### 6.2 Keyboard Shortcuts
| Shortcut | Action |
|---|---|
| `Ctrl+Space` | Open rhyme suggestions (for pinned target, word at caret, or previous line's end word) |
| `Alt+Click` word | Pin / unpin word as rhyme target without moving caret |
| `Right-Click` word | Context menu: Suggest rhymes / Pin target |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` | New / Open / Save / Save As |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Increase / Decrease / Reset editor font size |
| `Ctrl+Shift+L` | Toggle line syllable gutter |
| `Ctrl+Shift+W` | Cycle word syllable mode (Inline → Hover → Off) |
| `Ctrl+Shift+R` | Cycle rhyme scope (Stanza → Document → Off) |
| `Esc` | Close suggestion popup / context menu / clear pinned target |

### 6.3 Cross-Platform Compatibility (Linux Primary, Windows First-Class)
- Pure Rust dependencies with zero platform-specific C shims in our code.
- `eframe` with default `glow` backend works out of the box on Linux Wayland/X11 and Windows (WGL/OpenGL), with crisp HiDPI scaling on both.
- `rfd` handles XDG Desktop Portal on Linux and native Win32 dialogs on Windows.
- `directories` maps settings to `$XDG_CONFIG_HOME/syllarhyme/` on Linux and `%APPDATA%\SyllaRhyme\` on Windows.
- All file I/O uses `std::path::PathBuf` and handles `\r\n` transparently.

---

## 7. Project Module Layout

```text
SyllaRhyme/
├── Cargo.toml
├── human_plan.md
├── plan.md
└── src/
    ├── main.rs              # CLI arg parsing, eframe window setup, icon/app bootstrap
    ├── app.rs               # SyllaRhymeApp state, keyboard shortcuts, file lifecycle, layout orchestration
    ├── config.rs            # Persistent settings (theme, display modes, font size)
    ├── theme.rs             # Omawrite-inspired Dark & Light palettes + accessible rhyme group colors
    ├── phonetics/
    │   ├── mod.rs           # PhoneticEngine wrapper around phonetik + caching + OOV fallback
    │   ├── tokenizer.rs     # Line/stanza/word span extraction (char & byte offsets)
    │   ├── syllables.rs     # Dictionary + compound + heuristic English syllable counter
    │   └── rhymes.rs        # Internal & end-rhyme grouping, perfect + slant matching, ranked suggestions
    └── ui/
        ├── mod.rs
        ├── editor.rs        # Custom TextEdit integration, Galley coordinate queries, gutter, word syllables, rhyme underlines, pointer hit-testing
        ├── popup.rs         # IntelliSense-style rhyme suggestion popup & word context menu
        └── status_bar.rs    # Minimal Omawrite-style bottom status & quick-toggle bar
```

---

## 8. Implementation Milestones

1. **Milestone 1 — Project Scaffold & Dependency Verification:**
   Initialize `Cargo.toml`, verify `eframe`, `phonetik`, `rfd`, `serde`, and `directories` compile cleanly on Linux.
2. **Milestone 2 — Phonetic, Syllable & Rhyme Engine (with Unit Tests):**
   Implement tokenizer, syllable counter (CMUdict + heuristic fallback), rhyme analyzer (stanza/doc scope, internal + end rhymes, perfect + slant rhymes, stop-word filtering), and ranked suggestion engine. Verify with unit tests including the exact 4-line poem from `human_plan.md` (`dripping`/`slipping`, `face`/`pace`, `down`/`inbound`).
3. **Milestone 3 — Core Distraction-Free Editor & Overlays:**
   Build the Omawrite-inspired `eframe` canvas, Dark/Light themes, custom `TextEdit` + `Galley` geometry pass for the line-syllable gutter, inline/hover word syllable indicators, and colored solid/dashed rhyme underlines with partner hover-spotlight.
4. **Milestone 4 — Caret-Preserving Targeting & Rhyme Suggestions:**
   Implement word hit-testing on right-click and `Alt+Click` without moving the caret, target word pinning, `Ctrl+Space` trigger logic, and the keyboard-navigable IntelliSense suggestion popup with live filtering and clean text insertion/replacement.
5. **Milestone 5 — File Workflow, Preferences & Polish:**
   Wire New/Open/Save/Save As (`rfd`), CLI file argument, unsaved-change confirmation dialog, persistent config, font zoom, and keyboard shortcuts.
6. **Milestone 6 — Verification & Portability Audit:**
   Run full unit test suite, `cargo clippy`, release build check (verifying binary size), and verify Windows cross-platform cleanliness (no Linux-only assumptions).
