use std::ops::Range;

/// A single word extracted from the document with exact byte and char offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordToken {
    pub index: usize,
    pub line_idx: usize,
    pub stanza_idx: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    /// UTF-8 char index (matches `egui::text::CCursor::index`).
    pub char_start: usize,
    /// Exclusive UTF-8 char index.
    pub char_end: usize,
    /// Exact slice from the document.
    pub raw: String,
    /// Lowercase normalized form used for dictionary lookup.
    pub normalized: String,
    /// True if this is the last word on its logical line.
    pub is_line_end: bool,
}

/// Metadata for a logical line in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSpan {
    pub line_idx: usize,
    pub stanza_idx: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub word_range: Range<usize>,
    pub is_blank: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentTokens {
    pub lines: Vec<LineSpan>,
    pub words: Vec<WordToken>,
}

fn is_word_core_char(c: char) -> bool {
    c.is_alphabetic()
}

fn is_word_internal_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '\u{2019}' || c == '-'
}

/// Normalize a raw word token for phonetic lookup.
pub fn normalize_word(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '\u{2019}' | '\u{2018}' => '\'',
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Return byte ranges of `[...]` bracketed tags on a single line.
/// Also includes an unclosed `[...` at the end of the line so typing `[Verse 1]`
/// doesn't flicker syllables/rhymes before the closing `]` is typed.
pub fn bracket_byte_ranges(line: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut open_start: Option<usize> = None;

    for (byte_idx, ch) in line.char_indices() {
        match ch {
            '[' if open_start.is_none() => {
                open_start = Some(byte_idx);
            }
            ']' => {
                if let Some(start) = open_start.take() {
                    ranges.push(start..byte_idx + ch.len_utf8());
                }
            }
            _ => {}
        }
    }

    if let Some(start) = open_start {
        ranges.push(start..line.len());
    }

    ranges
}

fn is_only_whitespace_and_brackets(line: &str, brackets: &[Range<usize>]) -> bool {
    let mut pos = 0usize;
    for r in brackets {
        if !line[pos..r.start].trim().is_empty() {
            return false;
        }
        pos = r.end;
    }
    line[pos..].trim().is_empty()
}

/// Tokenize a full document into logical lines, stanzas, and word spans.
///
/// Bracketed metadata tags like `[Verse 1]` or `[Chorus]` are ignored for syllable
/// counting and rhyme detection. Lines containing only bracketed tags act as blank
/// section/stanza dividers.
/// Char offsets are counted across the exact input string (including `\n` / `\r`).
pub fn tokenize_document(text: &str) -> DocumentTokens {
    let mut lines = Vec::new();
    let mut words = Vec::new();

    let mut stanza_idx = 0usize;
    let mut seen_non_blank_in_stanza = false;

    let mut byte_cursor = 0usize;
    let mut char_cursor = 0usize;

    // Split preserving empty trailing line after a final '\n'.
    let raw_lines: Vec<&str> = if text.is_empty() {
        vec![""]
    } else {
        text.split('\n').collect()
    };

    for (line_idx, raw_line) in raw_lines.iter().enumerate() {
        let has_newline = line_idx + 1 < raw_lines.len();
        let line_no_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line_byte_start = byte_cursor;
        let line_char_start = char_cursor;

        let line_chars_no_cr = line_no_cr.chars().count();
        let line_byte_end = line_byte_start + line_no_cr.len();
        let line_char_end = line_char_start + line_chars_no_cr;

        let brackets = bracket_byte_ranges(line_no_cr);
        let is_blank = is_only_whitespace_and_brackets(line_no_cr, &brackets);
        if is_blank {
            if seen_non_blank_in_stanza {
                stanza_idx += 1;
                seen_non_blank_in_stanza = false;
            }
        } else {
            seen_non_blank_in_stanza = true;
        }

        let word_start_idx = words.len();
        if !is_blank {
            extract_line_words(
                line_no_cr,
                &brackets,
                line_idx,
                stanza_idx,
                line_byte_start,
                line_char_start,
                &mut words,
            );
            if words.len() > word_start_idx
                && let Some(last) = words.last_mut()
            {
                last.is_line_end = true;
            }
        }
        let word_end_idx = words.len();

        lines.push(LineSpan {
            line_idx,
            stanza_idx,
            byte_start: line_byte_start,
            byte_end: line_byte_end,
            char_start: line_char_start,
            char_end: line_char_end,
            word_range: word_start_idx..word_end_idx,
            is_blank,
        });

        byte_cursor += raw_line.len() + usize::from(has_newline);
        char_cursor += raw_line.chars().count() + usize::from(has_newline);
    }

    DocumentTokens { lines, words }
}

fn byte_in_ranges(byte_pos: usize, ranges: &[Range<usize>]) -> bool {
    ranges.iter().any(|r| byte_pos >= r.start && byte_pos < r.end)
}

fn extract_line_words(
    line: &str,
    brackets: &[Range<usize>],
    line_idx: usize,
    stanza_idx: usize,
    line_byte_start: usize,
    line_char_start: usize,
    out: &mut Vec<WordToken>,
) {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let len = chars.len();
    let mut i = 0usize;

    while i < len {
        // Skip anything inside `[...]` tags.
        if byte_in_ranges(chars[i].0, brackets) {
            i += 1;
            continue;
        }

        // Advance until a potential word start (alphabetic).
        if !is_word_core_char(chars[i].1) {
            i += 1;
            continue;
        }

        let start = i;
        let mut end = i + 1;
        while end < len
            && !byte_in_ranges(chars[end].0, brackets)
            && is_word_internal_char(chars[end].1)
        {
            end += 1;
        }

        // Trim trailing hyphens or multiple punctuation, but keep a single trailing
        // apostrophe for colloquial dropped-g forms like "drippin'".
        while end > start {
            let ch = chars[end - 1].1;
            if ch == '-' {
                end -= 1;
            } else if ch == '\'' || ch == '\u{2019}' {
                // Keep trailing apostrophe only if preceded by 'n'/'N' (e.g. "runnin'")
                let keep = end >= start + 2
                    && matches!(chars[end - 2].1, 'n' | 'N')
                    && !(end >= start + 3
                        && matches!(chars[end - 3].1, '\'' | '\u{2019}'));
                if keep {
                    break;
                }
                end -= 1;
            } else {
                break;
            }
        }

        if end > start {
            let b_start = chars[start].0;
            let b_end = if end < len { chars[end].0 } else { line.len() };
            let raw = &line[b_start..b_end];
            if raw.chars().any(is_word_core_char) {
                let idx = out.len();
                out.push(WordToken {
                    index: idx,
                    line_idx,
                    stanza_idx,
                    byte_start: line_byte_start + b_start,
                    byte_end: line_byte_start + b_end,
                    char_start: line_char_start + start,
                    char_end: line_char_start + end,
                    raw: raw.to_string(),
                    normalized: normalize_word(raw),
                    is_line_end: false,
                });
            }
        }

        i = end.max(start + 1);
    }
}
