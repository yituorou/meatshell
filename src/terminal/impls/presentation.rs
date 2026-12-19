use std::cell::RefCell;
use std::collections::HashMap;

use super::glyph_fallback::{active_glyph_fallback, GlyphFallback};
use super::scheme::SchemeColors;
use crate::terminal::{CompiledOutputRule, HistSpan, OutputHighlightPreset};
use crate::ui::TermSpan;

/// Highlight the first recognisable log-level token in each otherwise unstyled
/// terminal run. Uppercase standalone levels cover conventional text logs;
/// lowercase values are accepted only in a structured `level=...` / JSON field
/// to avoid colouring ordinary prose that happens to contain words like "error".
pub(crate) fn highlight_plain_output(
    runs: Vec<HistSpan>,
    preset: OutputHighlightPreset,
    custom_rules: &[CompiledOutputRule],
) -> Vec<HistSpan> {
    if preset == OutputHighlightPreset::Off {
        return runs;
    }
    let runs = highlight_custom_output(runs, custom_rules);
    const SEARCH_COLS: i32 = 96;

    let mut out = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        let eligible = run.col < SEARCH_COLS
            && matches!(run.fg, vt100::Color::Default)
            && matches!(run.bg, vt100::Color::Default)
            && !run.bold
            && !run.inverse
            && !run.underline;
        let max_chars = SEARCH_COLS.saturating_sub(run.col) as usize;
        let Some((start, end, ansi_index)) = eligible
            .then(|| output_highlight_marker(&run.text, max_chars, preset))
            .flatten()
        else {
            out.push(run);
            continue;
        };

        let before = run.text[..start].to_string();
        let marker = run.text[start..end].to_string();
        let after = run.text[end..].to_string();
        let before_cells = before.chars().count() as i32;
        let marker_cells = marker.chars().count() as i32;

        if !before.is_empty() {
            let mut part = run.clone();
            part.text = before;
            part.cells = before_cells;
            out.push(part);
        }

        let mut level = run.clone();
        level.text = marker;
        level.fg = vt100::Color::Idx(ansi_index);
        level.bold = true;
        level.col += before_cells;
        level.cells = marker_cells;
        out.push(level);

        if !after.is_empty() {
            let mut part = run;
            part.text = after;
            part.col += before_cells + marker_cells;
            part.cells = part.cells.saturating_sub(before_cells + marker_cells);
            out.push(part);
        }
    }
    out
}

fn highlight_custom_output(mut runs: Vec<HistSpan>, rules: &[CompiledOutputRule]) -> Vec<HistSpan> {
    for rule in rules {
        if rule.whole_line
            && runs
                .iter()
                .any(|run| custom_rule_eligible(run) && rule.matcher.is_match(&run.text))
        {
            for run in &mut runs {
                if custom_rule_eligible(run) {
                    run.fg = vt100::Color::Idx(rule.ansi_index);
                    run.bold = true;
                }
            }
            continue;
        }

        let mut next = Vec::with_capacity(runs.len() + 2);
        for run in runs {
            if !custom_rule_eligible(&run) {
                next.push(run);
                continue;
            }
            let matches: Vec<(usize, usize)> = rule
                .matcher
                .find_iter(&run.text)
                .filter(|m| !m.is_empty())
                .map(|m| (m.start(), m.end()))
                .collect();
            if matches.is_empty() {
                next.push(run);
            } else {
                next.extend(style_custom_matches(run, &matches, rule.ansi_index));
            }
        }
        runs = next;
    }
    runs
}

fn custom_rule_eligible(run: &HistSpan) -> bool {
    matches!(run.fg, vt100::Color::Default)
        && matches!(run.bg, vt100::Color::Default)
        && !run.bold
        && !run.inverse
        && !run.underline
}

fn style_custom_matches(
    run: HistSpan,
    matches: &[(usize, usize)],
    ansi_index: u8,
) -> Vec<HistSpan> {
    let mut out = Vec::with_capacity(matches.len() * 2 + 1);
    let mut byte_pos = 0usize;
    let mut col = run.col;
    for &(start, end) in matches {
        if start < byte_pos || end > run.text.len() {
            continue;
        }
        if start > byte_pos {
            let text = &run.text[byte_pos..start];
            let cells = text_cell_width(text);
            let mut part = run.clone();
            part.text = text.to_string();
            part.col = col;
            part.cells = cells;
            out.push(part);
            col += cells;
        }

        let text = &run.text[start..end];
        let cells = text_cell_width(text);
        let mut hit = run.clone();
        hit.text = text.to_string();
        hit.fg = vt100::Color::Idx(ansi_index);
        hit.bold = true;
        hit.col = col;
        hit.cells = cells;
        out.push(hit);
        col += cells;
        byte_pos = end;
    }
    if byte_pos < run.text.len() {
        let mut part = run;
        part.text = part.text[byte_pos..].to_string();
        part.col = col;
        // Recompute instead of relying on subtraction: wide/combining glyphs
        // can make byte/character counts differ from terminal grid cells.
        part.cells = text_cell_width(&part.text);
        out.push(part);
    }
    out
}

pub(crate) fn text_cell_width(text: &str) -> i32 {
    use unicode_width::UnicodeWidthChar;
    text.chars().map(|ch| ch.width().unwrap_or(0) as i32).sum()
}

/// Return `(byte_start, byte_end, xterm_256_index)` for a log severity marker.
pub(crate) fn log_level_marker(text: &str, max_chars: usize) -> Option<(usize, usize, u8)> {
    const LEVELS: [(&str, u8); 10] = [
        ("CRITICAL", 9),
        ("WARNING", 11),
        ("ERROR", 9),
        ("FATAL", 9),
        ("PANIC", 9),
        ("TRACE", 8),
        ("DEBUG", 8),
        ("NOTICE", 14),
        ("INFO", 14),
        ("WARN", 11),
    ];

    let bytes = text.as_bytes();
    let mut best: Option<(usize, usize, u8)> = None;
    for (word, colour) in LEVELS {
        for (start, _) in text.match_indices(word) {
            if text[..start].chars().count() >= max_chars
                || !ascii_word_boundary(bytes, start, start + word.len())
            {
                continue;
            }
            let candidate = (start, start + word.len(), colour);
            if best.map_or(true, |current| start < current.0) {
                best = Some(candidate);
            }
            break;
        }
    }
    if best.is_some() {
        return best;
    }

    // Structured logging commonly emits `level=error`, `level: warn`, or
    // `{"level":"info"}` using lowercase values. Only accept those values
    // after a real `level` key, keeping normal lowercase prose untouched.
    let lower = text.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    for (key_start, _) in lower.match_indices("level") {
        if text[..key_start].chars().count() >= max_chars
            || !ascii_word_boundary(lower_bytes, key_start, key_start + 5)
        {
            continue;
        }
        let mut pos = key_start + 5;
        if lower_bytes.get(pos) == Some(&b'"') {
            pos += 1;
        }
        while lower_bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
            pos += 1;
        }
        if !matches!(lower_bytes.get(pos).copied(), Some(b'=') | Some(b':')) {
            continue;
        }
        pos += 1;
        while lower_bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
            pos += 1;
        }
        if matches!(lower_bytes.get(pos).copied(), Some(b'"') | Some(b'\'')) {
            pos += 1;
        }
        for (word, colour) in LEVELS {
            let word = word.to_ascii_lowercase();
            if lower[pos..].starts_with(&word)
                && ascii_word_boundary(lower_bytes, pos, pos + word.len())
            {
                return Some((pos, pos + word.len(), colour));
            }
        }
    }
    None
}

fn output_highlight_marker(
    text: &str,
    max_chars: usize,
    preset: OutputHighlightPreset,
) -> Option<(usize, usize, u8)> {
    let log = log_level_marker(text, max_chars);
    if preset != OutputHighlightPreset::DevOps {
        return log;
    }
    let ops = devops_marker(text, max_chars);
    match (log, ops) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (Some(marker), None) | (None, Some(marker)) => Some(marker),
        (None, None) => None,
    }
}

/// Additional deployment/operations states used by the DevOps preset. The list
/// intentionally avoids ambiguous short words such as OK/UP/DOWN.
fn devops_marker(text: &str, max_chars: usize) -> Option<(usize, usize, u8)> {
    const STATES: [(&str, u8); 15] = [
        ("UNHEALTHY", 9),
        ("SUCCEEDED", 10),
        ("SUCCESS", 10),
        ("FAILURE", 9),
        ("FAILED", 9),
        ("TIMEOUT", 9),
        ("DENIED", 9),
        ("DEGRADED", 11),
        ("RETRYING", 11),
        ("PENDING", 11),
        ("HEALTHY", 10),
        ("READY", 10),
        ("PASSED", 10),
        ("RETRY", 11),
        ("FAIL", 9),
    ];

    let bytes = text.as_bytes();
    let mut best: Option<(usize, usize, u8)> = None;
    for (word, colour) in STATES {
        for (start, _) in text.match_indices(word) {
            if text[..start].chars().count() >= max_chars
                || !ascii_word_boundary(bytes, start, start + word.len())
            {
                continue;
            }
            let candidate = (start, start + word.len(), colour);
            if best.map_or(true, |current| start < current.0) {
                best = Some(candidate);
            }
            break;
        }
    }
    if best.is_some() {
        return best;
    }

    let lower = text.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    for key in ["status", "state", "result"] {
        for (key_start, _) in lower.match_indices(key) {
            if text[..key_start].chars().count() >= max_chars
                || !ascii_word_boundary(lower_bytes, key_start, key_start + key.len())
            {
                continue;
            }
            let mut pos = key_start + key.len();
            if lower_bytes.get(pos) == Some(&b'"') {
                pos += 1;
            }
            while lower_bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
                pos += 1;
            }
            if !matches!(lower_bytes.get(pos).copied(), Some(b'=') | Some(b':')) {
                continue;
            }
            pos += 1;
            while lower_bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
                pos += 1;
            }
            if matches!(lower_bytes.get(pos).copied(), Some(b'"') | Some(b'\'')) {
                pos += 1;
            }
            for (word, colour) in STATES {
                let word = word.to_ascii_lowercase();
                if lower[pos..].starts_with(&word)
                    && ascii_word_boundary(lower_bytes, pos, pos + word.len())
                {
                    return Some((pos, pos + word.len(), colour));
                }
            }
        }
    }
    None
}

fn ascii_word_boundary(bytes: &[u8], start: usize, end: usize) -> bool {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    bytes
        .get(start.wrapping_sub(1))
        .map_or(true, |b| !is_word(*b))
        && bytes.get(end).map_or(true, |b| !is_word(*b))
}

thread_local! {
    /// Decoded images are retained only for emoji actually seen in terminal
    /// output. A full 72x72 RGBA Twemoji is ~20 KiB; this avoids decoding on
    /// every redraw without eagerly allocating the entire emoji collection.
    static TWEMOJI_CACHE: RefCell<HashMap<String, Option<slint::Image>>> =
        RefCell::new(HashMap::new());
}

fn twemoji_image(grapheme: &str) -> Option<slint::Image> {
    TWEMOJI_CACHE.with(|cache| {
        if let Some(image) = cache.borrow().get(grapheme) {
            return image.clone();
        }

        // U+FE0E explicitly requests text presentation. U+FE0F requests emoji
        // presentation, but Twemoji stores some legacy symbols (for example
        // ❤️) under a key without VS16, so retry lookup with VS16 removed.
        let normalized;
        let asset = if grapheme.contains('\u{fe0e}') {
            None
        } else {
            normalized = grapheme.replace('\u{fe0f}', "");
            twemoji_assets::png::PngTwemojiAsset::from_emoji(grapheme).or_else(|| {
                (normalized != grapheme)
                    .then(|| twemoji_assets::png::PngTwemojiAsset::from_emoji(&normalized))
                    .flatten()
            })
        };
        let image = asset
            .and_then(|asset| image::load_from_memory(asset.data.0).ok())
            .map(|decoded| {
                let rgba = decoded.into_rgba8();
                let (width, height) = rgba.dimensions();
                let mut pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
                pixels.make_mut_bytes().copy_from_slice(rgba.as_raw());
                slint::Image::from_rgba8(pixels)
            });
        cache
            .borrow_mut()
            .insert(grapheme.to_string(), image.clone());
        image
    })
}

/// Split a styled terminal run only at complete Unicode grapheme boundaries.
/// Ordinary graphemes remain grouped into large Text spans; emoji with a
/// Twemoji asset become image spans so color survives Slint's monochrome font
/// rasterizers. Graphemes the terminal font has no glyph for (e.g. `➜`, #461)
/// become single-grapheme spans drawn with a system fallback font. Columns
/// still come from terminal cells, not image or glyph pixels.
pub(crate) fn render_term_span(span: &HistSpan, row: i32, is_dark: bool) -> Vec<TermSpan> {
    render_term_span_with(span, row, is_dark, active_glyph_fallback().as_deref())
}

fn render_term_span_with(
    span: &HistSpan,
    row: i32,
    is_dark: bool,
    glyph_fallback: Option<&GlyphFallback>,
) -> Vec<TermSpan> {
    use unicode_segmentation::UnicodeSegmentation as _;

    let graphemes: Vec<&str> = span.text.graphemes(true).collect();
    if graphemes.is_empty() {
        return Vec::new();
    }

    let (fg, bg) = vt_span_colors(span.fg, span.bg, span.bold, span.inverse, is_dark);
    let make = |text: slint::SharedString,
                col: i32,
                cells: i32,
                font: slint::SharedString,
                emoji_image: Option<slint::Image>| {
        let emoji = emoji_image.is_some();
        TermSpan {
            cjk: !emoji && font.is_empty() && contains_cjk(&text),
            text,
            fg: fg.clone(),
            bg: bg.clone(),
            bold: span.bold,
            underline: span.underline,
            row,
            col,
            cells,
            font,
            emoji,
            emoji_image: emoji_image.unwrap_or_default(),
        }
    };
    let mut result = Vec::new();
    let mut col = span.col;
    let mut remaining_cells = span.cells.max(0);
    let mut plain = String::new();
    let mut plain_col = col;
    let mut plain_cells = 0;

    for (index, grapheme) in graphemes.iter().enumerate() {
        let following = (graphemes.len() - index - 1) as i32;
        // Count columns the way vt100 laid them out (per code point), not the
        // cluster's display width: 👍🏽 occupies 2 + 2 cells and ❤️ just 1, so
        // using the cluster width would shift everything after it.
        let desired = grapheme
            .chars()
            .map(|c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0))
            .sum::<usize>()
            .max(1) as i32;
        let cells = if following == 0 {
            remaining_cells.max(1)
        } else {
            desired.min((remaining_cells - following).max(1))
        };
        remaining_cells = remaining_cells.saturating_sub(cells);

        let emoji_image = twemoji_image(grapheme);
        // CJK keeps its existing UI-font path (#54); only other symbols the
        // terminal font lacks are routed to a fallback family.
        let fallback_font = if emoji_image.is_none() && !contains_cjk(grapheme) {
            glyph_fallback.and_then(|fallback| fallback.font_for(grapheme))
        } else {
            None
        };

        if emoji_image.is_some() || fallback_font.is_some() {
            if !plain.is_empty() {
                let text = std::mem::take(&mut plain).into();
                result.push(make(text, plain_col, plain_cells, "".into(), None));
                plain_cells = 0;
            }
            let (text, font) = match fallback_font {
                Some(family) => ((*grapheme).into(), family.clone()),
                None => ("".into(), "".into()),
            };
            // A cluster vt100 spread over more than two cells (👍🏽 is 2 + 2)
            // is drawn at normal emoji size; the rest of its columns stay
            // reserved as blanks in the run's background.
            let image_cells = if emoji_image.is_some() { cells.min(2) } else { cells };
            result.push(make(text, col, image_cells, font, emoji_image));
            plain_col = col + image_cells;
            if image_cells < cells {
                plain.push_str(&" ".repeat((cells - image_cells) as usize));
                plain_cells = cells - image_cells;
            }
        } else {
            if plain.is_empty() {
                plain_col = col;
            }
            plain.push_str(grapheme);
            plain_cells += cells;
        }
        col += cells;
    }

    if !plain.is_empty() {
        result.push(make(plain.into(), plain_col, plain_cells, "".into(), None));
    }
    result
}

#[cfg(test)]
mod color_emoji_tests {
    use super::*;

    fn run(text: &str, cells: i32) -> HistSpan {
        HistSpan {
            text: text.to_string(),
            fg: vt100::Color::Default,
            bg: vt100::Color::Default,
            bold: false,
            inverse: false,
            underline: false,
            col: 4,
            cells,
        }
    }

    #[test]
    fn replaces_emoji_without_changing_terminal_columns() {
        let spans = render_term_span(&run("A😀B", 4), 2, true);
        assert_eq!(spans.len(), 3);
        assert_eq!((spans[0].col, spans[0].cells), (4, 1));
        assert!(!spans[0].emoji);
        assert_eq!((spans[1].col, spans[1].cells), (5, 2));
        assert!(spans[1].emoji);
        assert_eq!((spans[2].col, spans[2].cells), (7, 1));
        assert!(!spans[2].emoji);
    }

    #[test]
    fn keeps_zwj_sequence_as_one_color_image() {
        let spans = render_term_span(&run("👨‍👩‍👧‍👦", 2), 0, true);
        assert_eq!(spans.len(), 1);
        assert!(spans[0].emoji);
        assert_eq!(spans[0].cells, 2);
    }

    #[test]
    fn supports_common_composed_emoji_sequences() {
        for emoji in ["👍🏽", "🇨🇳", "👨‍💻", "❤️"] {
            let spans = render_term_span(&run(emoji, 2), 0, true);
            assert_eq!(spans.len(), 1, "unexpected split for {emoji}");
            assert!(spans[0].emoji, "missing color asset for {emoji}");
            assert_eq!(spans[0].cells, 2);
        }
    }

    #[test]
    fn cluster_spread_over_four_cells_draws_one_normal_size_image() {
        // vt100 stores 👍🏽 as two wide cells; build_row keeps them as one run.
        let spans = render_term_span(&run("👍🏽B", 5), 0, true);
        assert_eq!(spans.len(), 2);
        assert!(spans[0].emoji);
        assert_eq!((spans[0].col, spans[0].cells), (4, 2));
        assert!(!spans[1].emoji);
        assert_eq!((spans[1].col, spans[1].cells), (6, 3));
        assert_eq!(spans[1].text.as_str(), "  B");
    }

    #[test]
    fn text_after_a_variation_selector_emoji_keeps_its_grid_column() {
        // vt100 stores ❤️ (U+2764 U+FE0F) in a single cell, so "B" is in the
        // next column, not two columns later.
        let spans = render_term_span(&run("A❤\u{fe0f}B", 3), 0, true);
        let b = spans.iter().find(|s| s.text.as_str().ends_with('B')).unwrap();
        assert_eq!(b.col + b.cells, 4 + 3);
        let heart = spans.iter().find(|s| s.emoji).unwrap();
        assert_eq!((heart.col, heart.cells), (5, 1));
    }

    #[test]
    fn respects_explicit_text_presentation_selector() {
        let spans = render_term_span(&run("♥\u{fe0e}", 1), 0, true);
        assert_eq!(spans.len(), 1);
        assert!(!spans[0].emoji);
        assert_eq!(spans[0].text.as_str(), "♥\u{fe0e}");
    }

    #[test]
    fn keeps_plain_text_grouped() {
        let spans = render_term_span(&run("plain text", 10), 0, true);
        assert_eq!(spans.len(), 1);
        assert!(!spans[0].emoji);
        assert_eq!(spans[0].text.as_str(), "plain text");
    }
}

/// True if a terminal span contains any CJK character — ideograph, kana, or
/// (crucially) CJK punctuation like 、。，. The mono terminal font has no CJK
/// glyphs and Slint's per-script fallback tofu's *isolated* CJK punctuation
/// (it renders fine only when adjacent to a Han char), so these spans are drawn
/// with the CJK-capable UI font instead (#54). Box-drawing / powerline glyphs
/// are deliberately excluded so they keep the aligned monospace font.
fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c as u32,
            0x2E80..=0x2EFF       // CJK radicals
            | 0x3000..=0x303F     // CJK symbols & punctuation (、。「」…)
            | 0x3040..=0x30FF     // hiragana + katakana
            | 0x3100..=0x312F     // bopomofo
            | 0x3400..=0x4DBF     // CJK ext A
            | 0x4E00..=0x9FFF     // CJK unified ideographs
            | 0xF900..=0xFAFF     // CJK compatibility ideographs
            | 0xFF00..=0xFFEF     // fullwidth / halfwidth forms (，！？：；)
            | 0x20000..=0x2FA1F) // CJK ext B–F + compat supplement
    })
}

/// 16-colour ANSI palette for **dark** terminals (VS Code "Dark+" values).
pub(crate) const ANSI16_DARK: [(u8, u8, u8); 16] = [
    (0x00, 0x00, 0x00), // 0  black
    (0xcd, 0x31, 0x31), // 1  red
    (0x0d, 0xbc, 0x79), // 2  green
    (0xe5, 0xe5, 0x10), // 3  yellow
    (0x24, 0x72, 0xc8), // 4  blue
    (0xbc, 0x3f, 0xbc), // 5  magenta
    (0x11, 0xa8, 0xcd), // 6  cyan
    (0xe5, 0xe5, 0xe5), // 7  white        (light grey on dark bg)
    (0x66, 0x66, 0x66), // 8  bright black
    (0xf1, 0x4c, 0x4c), // 9  bright red
    (0x23, 0xd1, 0x8b), // 10 bright green
    (0xf5, 0xf5, 0x43), // 11 bright yellow
    (0x3b, 0x8e, 0xea), // 12 bright blue
    (0xd6, 0x70, 0xd6), // 13 bright magenta
    (0x29, 0xb8, 0xdb), // 14 bright cyan
    (0xff, 0xff, 0xff), // 15 bright white
];

/// 16-colour ANSI palette for **light** terminal **foreground** (text) use.
///
/// On a near-white (#fafafa) background, the standard "white" (slot 7) and
/// "bright white" (slot 15) are nearly invisible.  We remap them to dark greys
/// so `ls`, `git` and other tools that use colour 7 for regular text stay
/// perfectly readable.  Saturated hues are darkened for contrast.
pub(crate) const ANSI16_LIGHT: [(u8, u8, u8); 16] = [
    (0x1c, 0x1c, 0x1e), // 0  black        → Apple near-black
    (0xc0, 0x39, 0x2b), // 1  red
    (0x1a, 0x7f, 0x37), // 2  green        → darker for white bg
    (0x85, 0x64, 0x04), // 3  yellow       → dark amber, readable
    (0x04, 0x51, 0xa5), // 4  blue         → VS Code light blue
    (0x80, 0x00, 0x80), // 5  magenta
    (0x0e, 0x72, 0x5c), // 6  cyan         → darker teal
    (0x3a, 0x3a, 0x3c), // 7  white        → dark grey (was 0xe5e5e5, near-invisible)
    (0x55, 0x55, 0x55), // 8  bright black
    (0xb3, 0x26, 0x1e), // 9  bright red     → deeper red
    (0x1a, 0x7f, 0x37), // 10 bright green   → dark green
    (0x7a, 0x5c, 0x00), // 11 bright yellow  → dark amber
    (0x1a, 0x5f, 0xa8), // 12 bright blue    → deep blue
    (0x7b, 0x1f, 0xa2), // 13 bright magenta → deep purple
    (0x0e, 0x72, 0x5c), // 14 bright cyan    → dark teal
    (0x2c, 0x2c, 0x2e), // 15 bright white → dark (was 0xffffff, near-invisible)
];

/// 16-colour ANSI palette for **light** terminal **background** (fill) use.
///
/// When TUI programs (btop, htop, vim) paint cell backgrounds in light mode,
/// each colour maps to a light-tinted variant so the overall UI feels light.
/// "Black" (slot 0) becomes a very light grey rather than near-black, so
/// dark-background TUI apps naturally inherit a light appearance.  Foreground
/// text always uses `ANSI16_LIGHT` so readability is unaffected.
const ANSI16_LIGHT_BG: [(u8, u8, u8); 16] = [
    (0xe8, 0xe8, 0xed), // 0  black        → Apple system-grey-6 (very light)
    (0xff, 0xd5, 0xd5), // 1  red          → light rose
    (0xd5, 0xf5, 0xd5), // 2  green        → light mint
    (0xff, 0xf8, 0xd5), // 3  yellow       → light cream
    (0xd5, 0xe8, 0xf8), // 4  blue         → light sky
    (0xf5, 0xd5, 0xf5), // 5  magenta      → light lilac
    (0xd5, 0xf5, 0xf8), // 6  cyan         → light aqua
    (0xf5, 0xf5, 0xf7), // 7  white        → Apple bg (near-white)
    (0xd1, 0xd1, 0xd6), // 8  bright black → Apple system-grey-4
    (0xff, 0xbe, 0xbe), // 9  bright red   → light salmon
    (0xbe, 0xf5, 0xbe), // 10 bright green
    (0xf5, 0xf5, 0xbe), // 11 bright yellow
    (0xbe, 0xdd, 0xff), // 12 bright blue  → light periwinkle
    (0xf0, 0xbe, 0xff), // 13 bright magenta → light violet
    (0xbe, 0xf5, 0xff), // 14 bright cyan
    (0xff, 0xff, 0xff), // 15 bright white → white
];

/// Convert a vt100 foreground colour (+ bold) to a Slint colour.
/// Bold + a base colour (0–7) maps to the bright variant (8–15), matching
/// how terminals render `ls --color` (bold-green executables, bold-blue dirs).
///
/// In light mode, true-colour RGB foregrounds that are light (HSL lightness
/// ≥ 0.55) are darkened so they remain readable on a near-white background.
///
/// With a terminal colour scheme (`scheme` is `Some`), the scheme's default
/// text and 16 ANSI colours are used as-is: the light-mode remaps are only for
/// the default palette, since a scheme is already designed for its background.
fn vt_color_to_slint(
    color: vt100::Color,
    bold: bool,
    is_dark: bool,
    scheme: Option<&SchemeColors>,
) -> slint::Color {
    let (r, g, b) = match color {
        vt100::Color::Default => vt_default_fg_rgb(is_dark, scheme),
        vt100::Color::Idx(i) => idx_to_rgb(i, bold, is_dark, scheme),
        vt100::Color::Rgb(r, g, b) => {
            if is_dark || scheme.is_some() {
                (r, g, b)
            } else {
                darken_light_fg(r, g, b)
            }
        }
    };
    slint::Color::from_rgb_u8(r, g, b)
}

fn vt_default_fg_rgb(is_dark: bool, scheme: Option<&SchemeColors>) -> (u8, u8, u8) {
    match scheme {
        Some(s) => s.fg,
        None if is_dark => (0xd4, 0xd4, 0xd4),
        None => (0x2d, 0x2d, 0x2f),
    }
}

fn vt_default_bg_rgb(is_dark: bool, scheme: Option<&SchemeColors>) -> (u8, u8, u8) {
    match scheme {
        Some(s) => s.bg,
        None if is_dark => (0x0e, 0x0f, 0x13),
        None => (0xfa, 0xfa, 0xfa),
    }
}

/// Span colours under the active terminal colour scheme for this mode.
pub(crate) fn vt_span_colors(
    fg: vt100::Color,
    bg: vt100::Color,
    bold: bool,
    inverse: bool,
    is_dark: bool,
) -> (slint::Color, slint::Color) {
    let scheme = super::scheme::active(is_dark);
    vt_span_colors_with(fg, bg, bold, inverse, is_dark, scheme.as_deref())
}

pub(crate) fn vt_span_colors_with(
    fg: vt100::Color,
    bg: vt100::Color,
    bold: bool,
    inverse: bool,
    is_dark: bool,
    scheme: Option<&SchemeColors>,
) -> (slint::Color, slint::Color) {
    if !inverse {
        return (
            vt_color_to_slint(fg, bold, is_dark, scheme),
            vt_bg_to_slint(bg, is_dark, scheme),
        );
    }

    let fg_color = match bg {
        vt100::Color::Default => {
            let (r, g, b) = vt_default_bg_rgb(is_dark, scheme);
            slint::Color::from_rgb_u8(r, g, b)
        }
        _ => vt_color_to_slint(bg, false, is_dark, scheme),
    };
    let bg_color = match fg {
        vt100::Color::Default => {
            let (r, g, b) = vt_default_fg_rgb(is_dark, scheme);
            slint::Color::from_rgb_u8(r, g, b)
        }
        _ => vt_bg_to_slint(fg, is_dark, scheme),
    };
    (fg_color, bg_color)
}

/// In light mode, remap light true-colour foregrounds to dark so they are
/// readable on a near-white background.  Colours already dark (L < 0.55)
/// pass through unchanged.
fn darken_light_fg(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    if l < 0.55 {
        return (r, g, b);
    }
    // L=0.55 → 0.40 (readable dark grey), L=1.0 (white) → ~0.15 (near-black).
    let new_l = (0.40 - (l - 0.55) * 0.56).max(0.10);
    hsl_to_rgb(h, s, new_l)
}

/// Convert a vt100 *background* colour to Slint.  The default background maps
/// to fully transparent so we don't paint a fill over the terminal's own bg.
/// Non-default backgrounds (btop/htop bars, selected rows) become opaque.
///
/// In light mode:
/// - ANSI 16 colours use `ANSI16_LIGHT_BG` (light pastels).
/// - True-colour RGB backgrounds that are dark (HSL lightness < 0.45) are
///   remapped to light pastels so programs like btop feel light-themed.
fn vt_bg_to_slint(color: vt100::Color, is_dark: bool, scheme: Option<&SchemeColors>) -> slint::Color {
    match color {
        vt100::Color::Default => slint::Color::from_argb_u8(0, 0, 0, 0), // transparent
        vt100::Color::Idx(i) => {
            let (r, g, b) = idx_to_rgb_bg(i, is_dark, scheme);
            slint::Color::from_rgb_u8(r, g, b)
        }
        vt100::Color::Rgb(r, g, b) => {
            if is_dark || scheme.is_some() {
                slint::Color::from_rgb_u8(r, g, b)
            } else {
                let (nr, ng, nb) = lighten_dark_bg(r, g, b);
                slint::Color::from_rgb_u8(nr, ng, nb)
            }
        }
    }
}

/// In light mode, remap dark true-colour backgrounds to light pastels.
/// Colours whose HSL lightness is already ≥ 0.45 pass through unchanged
/// (the program chose a light colour deliberately).
fn lighten_dark_bg(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    if l >= 0.45 {
        return (r, g, b);
    }
    // Remap: darkest (l≈0) → very light (l≈0.92); l=0.45 → l≈0.84.
    // Reduce saturation to pastel so colours don't look garish on white.
    let new_l = 0.92 - l * 0.18;
    let new_s = (s * 0.35).min(0.25);
    hsl_to_rgb(h, new_s, new_l)
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    if s < 1e-6 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    (
        (hue(h + 1.0 / 3.0) * 255.0).round() as u8,
        (hue(h) * 255.0).round() as u8,
        (hue(h - 1.0 / 3.0) * 255.0).round() as u8,
    )
}

/// Map an xterm-256 palette index to RGB (16 ANSI + 6×6×6 cube + grayscale).
fn idx_to_rgb(i: u8, bold: bool, is_dark: bool, scheme: Option<&SchemeColors>) -> (u8, u8, u8) {
    let i = if bold && i < 8 { i + 8 } else { i };
    let palette = match scheme {
        Some(s) => &s.ansi,
        None if is_dark => &ANSI16_DARK,
        None => &ANSI16_LIGHT,
    };
    match i {
        0..=15 => palette[i as usize],
        16..=231 => {
            let n = i - 16;
            let to = |v: u8| -> u8 {
                if v == 0 {
                    0
                } else {
                    55 + v * 40
                }
            };
            (to(n / 36), to((n % 36) / 6), to(n % 6))
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            (v, v, v)
        }
    }
}

/// Same as [`idx_to_rgb`] but for **background** fills in light mode: the 16
/// ANSI base colours use `ANSI16_LIGHT_BG` (light pastels) so TUI program
/// backgrounds feel light.  256-colour cube / grayscale are used as-is.
fn idx_to_rgb_bg(i: u8, is_dark: bool, scheme: Option<&SchemeColors>) -> (u8, u8, u8) {
    if scheme.is_none() && !is_dark && i < 16 {
        return ANSI16_LIGHT_BG[i as usize];
    }
    idx_to_rgb(i, false, is_dark, scheme)
}

#[cfg(test)]
mod glyph_fallback_tests {
    use super::*;
    use crate::terminal::{Coverage, GlyphFallback};

    fn run(text: &str, col: i32, cells: i32) -> HistSpan {
        HistSpan {
            text: text.to_string(),
            fg: vt100::Color::Idx(2),
            bg: vt100::Color::Default,
            bold: true,
            inverse: false,
            underline: false,
            col,
            cells,
        }
    }

    fn symbols() -> GlyphFallback {
        GlyphFallback::new(
            Coverage::bundled(),
            vec![(
                "Segoe UI Symbol".into(),
                Coverage::from_codepoints(vec!['➜' as u32, '✔' as u32]),
            )],
        )
    }

    #[test]
    fn missing_prompt_arrow_gets_its_own_fallback_span() {
        // #461: PS1 like `➜ ~/src` — the arrow must use a font that has it,
        // while the rest stays in the terminal font at the same columns.
        let fallback = symbols();
        let spans = render_term_span_with(&run("➜ ~/src", 0, 7), 1, true, Some(&fallback));
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].text.as_str(), "➜");
        assert_eq!(spans[0].font.as_str(), "Segoe UI Symbol");
        assert_eq!((spans[0].col, spans[0].cells), (0, 1));
        assert!(spans[0].bold);
        assert_eq!(spans[1].text.as_str(), " ~/src");
        assert!(spans[1].font.is_empty());
        assert_eq!((spans[1].col, spans[1].cells), (1, 6));
        assert_eq!(spans[0].fg, spans[1].fg);
    }

    #[test]
    fn covered_text_and_cjk_are_not_split() {
        let fallback = symbols();
        let spans = render_term_span_with(&run("a→b", 0, 3), 0, true, Some(&fallback));
        assert_eq!(spans.len(), 1);
        assert!(spans[0].font.is_empty());

        let spans = render_term_span_with(&run("中文", 0, 4), 0, true, Some(&fallback));
        assert_eq!(spans.len(), 1);
        assert!(spans[0].cjk);
        assert!(spans[0].font.is_empty());
    }

    #[test]
    fn without_fallback_table_output_is_unchanged() {
        let spans = render_term_span_with(&run("➜ ~", 0, 3), 0, true, None);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text.as_str(), "➜ ~");
        assert!(spans[0].font.is_empty());
    }
}

#[cfg(test)]
mod scheme_colour_tests {
    use super::*;

    fn scheme() -> SchemeColors {
        let mut ansi = [(0, 0, 0); 16];
        for (i, c) in ansi.iter_mut().enumerate() {
            *c = (i as u8 * 10, 100, 200);
        }
        SchemeColors {
            bg: (0x11, 0x22, 0x33),
            fg: (0xee, 0xdd, 0xcc),
            cursor: (1, 2, 3),
            selection: (4, 5, 6),
            ansi,
        }
    }

    fn rgb(c: slint::Color) -> (u8, u8, u8) {
        (c.red(), c.green(), c.blue())
    }

    #[test]
    fn a_scheme_drives_text_ansi_and_inverse_without_light_remaps() {
        let s = scheme();
        for is_dark in [true, false] {
            let colors = |fg, bg, bold, inverse| {
                let (f, b) = vt_span_colors_with(fg, bg, bold, inverse, is_dark, Some(&s));
                (rgb(f), b)
            };
            use vt100::Color::{Default, Idx, Rgb};
            assert_eq!(colors(Default, Default, false, false).0, s.fg);
            assert_eq!(colors(Idx(1), Default, false, false).0, s.ansi[1]);
            assert_eq!(colors(Idx(1), Default, true, false).0, s.ansi[9]);
            // Light true colour stays light; ANSI fills use the scheme, not pastels.
            assert_eq!(colors(Rgb(250, 250, 250), Default, false, false).0, (250, 250, 250));
            let (_, fill) = colors(Default, Idx(0), false, false);
            assert_eq!(rgb(fill), s.ansi[0]);
            // Inverse of the defaults swaps the scheme's text and background.
            let (f, b) = colors(Default, Default, false, true);
            assert_eq!((f, rgb(b)), (s.bg, s.fg));
        }
    }

    #[test]
    fn no_scheme_keeps_the_default_light_remaps() {
        let (_, fill) =
            vt_span_colors_with(vt100::Color::Default, vt100::Color::Idx(0), false, false, false, None);
        assert_eq!(rgb(fill), ANSI16_LIGHT_BG[0]);
        let (text, _) =
            vt_span_colors_with(vt100::Color::Idx(7), vt100::Color::Default, false, false, false, None);
        assert_eq!(rgb(text), ANSI16_LIGHT[7]);
    }

    /// Output highlights are painted with the bright ANSI slots (9-14) as
    /// text. On the light terminal background those used to be the bright
    /// dark-mode hues (yellow #d4ac0d, cyan #1abc9c) at ~2:1 contrast; the
    /// light palette now carries darker variants that stay readable, while the
    /// dark palette keeps its bright ones.
    #[test]
    fn bright_highlight_colours_have_contrast_in_light_mode() {
        let lum = |(r, g, b): (u8, u8, u8)| {
            let f = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
        };
        let bg = lum((0xfa, 0xfa, 0xfa));
        for slot in 9..=14 {
            let ratio = (bg + 0.05) / (lum(ANSI16_LIGHT[slot]) + 0.05);
            assert!(
                ratio >= 4.5,
                "light ANSI slot {slot} is only {ratio:.2}:1 on the light background"
            );
            assert_ne!(
                ANSI16_LIGHT[slot], ANSI16_DARK[slot],
                "slot {slot} should follow the light/dark mode"
            );
        }
    }
}
