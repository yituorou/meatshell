use crate::terminal::ScreenDims as _;
use crate::terminal::{
    build_row, cell_prefix, char_after_cell_end, char_at_cell_start, detect_scroll,
    highlight_plain_output, render_term_span, BuiltScreen, CsiState, HistLine, Line, TermBuffer,
    MAX_HISTORY, RAW_CAP,
};
use crate::ui::TermMatch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TerminalQuery {
    Status,
    CursorPosition { private: bool },
    PrimaryDeviceAttributes,
    /// XTQMODKEYS `CSI ? 4 m`: the program asks for the modifyOtherKeys level,
    /// answered with the XTMODKEYS form `CSI > 4 ; n m`.
    ModifyOtherKeys,
}

/// Char indices where `q` (already ASCII-lowercased) starts in `line`,
/// non-overlapping, comparing ASCII case-insensitively (#535).
fn match_starts<'a>(line: &'a str, q: &'a [char]) -> impl Iterator<Item = usize> + 'a {
    let lower: Vec<char> = line.chars().map(|c| c.to_ascii_lowercase()).collect();
    let mut i = 0usize;
    std::iter::from_fn(move || {
        while i + q.len() <= lower.len() {
            if lower[i..i + q.len()] == q[..] {
                let start = i;
                i += q.len();
                return Some(start);
            }
            i += 1;
        }
        None
    })
}

fn terminal_query(sequence: &[u8]) -> Option<TerminalQuery> {
    match sequence {
        b"\x1b[5n" => Some(TerminalQuery::Status),
        b"\x1b[6n" => Some(TerminalQuery::CursorPosition { private: false }),
        b"\x1b[?6n" => Some(TerminalQuery::CursorPosition { private: true }),
        b"\x1b[c" | b"\x1b[0c" => Some(TerminalQuery::PrimaryDeviceAttributes),
        b"\x1b[?4m" => Some(TerminalQuery::ModifyOtherKeys),
        _ => None,
    }
}

/// XTMODKEYS `CSI > 4 ; n m` (modifyOtherKeys): the level to store. `CSI > 4 m`
/// and `CSI > 4 n` reset it to 0; other resources and malformed sequences
/// return `None`.
fn modify_other_keys_mode(sequence: &[u8]) -> Option<u8> {
    let body = sequence.strip_prefix(b"\x1b[>")?;
    let (&last, params) = body.split_last()?;
    let mut parts = params.split(|&byte| byte == b';');
    if parts.next()? != b"4" {
        return None;
    }
    match last {
        b'm' => match parts.next() {
            None => Some(0),
            Some(value) if !value.is_empty() && value.iter().all(|b| b.is_ascii_digit()) => {
                let value = std::str::from_utf8(value).ok()?.parse::<u8>().ok()?;
                Some(value.min(2))
            }
            _ => None,
        },
        b'n' => Some(0),
        _ => None,
    }
}

/// DECSET/DECRST ?1004 (focus reporting) carried by a completed CSI sequence.
/// Handles combined mode lists (`CSI ? 1 ; 1004 h`) and ignores unrelated
/// sequences. Returns the mode to store, or `None` when this CSI doesn't
/// mention 1004.
fn focus_reporting_mode(sequence: &[u8]) -> Option<bool> {
    let body = sequence.strip_prefix(b"\x1b[?")?;
    let (&last, params) = body.split_last()?;
    let enable = match last {
        b'h' => true,
        b'l' => false,
        _ => return None,
    };
    let mut mentioned = false;
    for part in params.split(|&b| b == b';') {
        if part.is_empty() || !part.iter().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if part == b"1004" {
            mentioned = true;
        }
    }
    mentioned.then_some(enable)
}

impl TermBuffer {
    /// Release all retained terminal output and recreate the parser at the
    /// current size. This is used when the user explicitly clears the
    /// terminal, or reconnects into what is effectively a brand new session,
    /// so a dead tab does not keep a large scrollback allocation alive until
    /// it is closed. Both of those cases *want* a blank screen. A plain
    /// disconnect does not — see `release_history_keep_screen` below (#451).
    /// Start or stop this tab's session log to match the global setting and
    /// the session's own override (#265). Starting mid-session seeds the log
    /// with the current screen; stopping closes the file with a footer.
    pub(crate) fn apply_session_log(
        &mut self,
        global_enabled: bool,
        dir: &std::path::Path,
    ) -> std::io::Result<()> {
        let Some(spec) = self.session_log_spec.as_ref() else {
            return Ok(());
        };
        let wanted = spec.mode.resolve(global_enabled);
        if wanted && self.session_log.is_none() {
            let mut log = crate::terminal::SessionLogger::create(dir, &spec.name, &spec.target)?;
            tracing::info!("session log: recording to {}", log.path().display());
            log.write_screen_snapshot(&self.screen_text_to_cursor());
            self.session_log = Some(log);
        } else if !wanted {
            self.session_log = None;
        }
        Ok(())
    }

    /// Path of the file this tab is recording to, if any (#535).
    pub(crate) fn session_log_path(&self) -> Option<std::path::PathBuf> {
        self.session_log.as_ref().map(|log| log.path().to_path_buf())
    }

    /// Name the tab menu proposes for a manual log: `<name>_<timestamp>.log`.
    pub(crate) fn default_session_log_file_name(&self) -> Option<String> {
        let spec = self.session_log_spec.as_ref()?;
        Some(format!(
            "{}.log",
            crate::terminal::default_log_stem(&spec.name, chrono::Local::now())
        ))
    }

    /// Start recording into `path`, chosen from the tab menu (#535). Any log
    /// already open is closed first. The tab's mode becomes "on" for the rest
    /// of its life, so a later change to the global setting doesn't stop it.
    pub(crate) fn start_session_log_at(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        let Some(spec) = self.session_log_spec.as_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "this tab has no terminal output to record",
            ));
        };
        let mut log = crate::terminal::SessionLogger::create_at(path, &spec.name, &spec.target)?;
        spec.mode = crate::config::SessionLogMode::On;
        self.session_log = None; // closes a previous file with its footer
        log.write_screen_snapshot(&self.screen_text_to_cursor());
        self.session_log = Some(log);
        Ok(())
    }

    /// Stop recording from the tab menu (#535); returns the closed file.
    /// The tab's mode becomes "off" so the global setting won't restart it.
    pub(crate) fn stop_session_log(&mut self) -> Option<std::path::PathBuf> {
        if let Some(spec) = self.session_log_spec.as_mut() {
            spec.mode = crate::config::SessionLogMode::Off;
        }
        let path = self.session_log_path();
        self.session_log = None;
        path
    }

    /// Screen rows down to the cursor row, the cursor row cut at the cursor
    /// (padded with spaces up to it), for seeding a mid-session log.
    fn screen_text_to_cursor(&self) -> String {
        let screen = self.parser.screen();
        let (cursor_row, cursor_col) = screen.cursor_position();
        let (_, cols) = screen.dims();
        let mut text = String::new();
        for row in screen.rows(0, cols).take(cursor_row as usize) {
            text.push_str(&row);
            text.push('\n');
        }
        let current = screen
            .rows(0, cursor_col)
            .nth(cursor_row as usize)
            .unwrap_or_default();
        let pad = (cursor_col as usize).saturating_sub(current.chars().count());
        text.push_str(&current);
        text.extend(std::iter::repeat(' ').take(pad));
        text
    }

    pub(crate) fn release_scrollback(&mut self) {
        let (rows, cols) = self.parser.screen().dims();
        self.parser = crate::terminal::vt_parser(rows, cols, 5000);
        self.reset_light_state();
    }

    /// Like `release_scrollback`, but keeps the live screen grid intact
    /// instead of recreating the parser. Used when a session disconnects
    /// (#451): the tab stays open for Enter-to-reconnect and a "Disconnected
    /// — press Enter to reconnect" hint is printed right after this call, so
    /// it should append to whatever the user was looking at when the
    /// connection dropped, not land on a screen this call just wiped. Still
    /// frees the two genuinely unbounded structures — the raw replay stream
    /// (up to `RAW_CAP`) and rendered scrollback history (up to
    /// `MAX_HISTORY` lines) — so an idle disconnected tab doesn't keep a
    /// large allocation alive. The live screen itself is already bounded by
    /// rows×cols, so keeping it costs nothing.
    pub(crate) fn release_history_keep_screen(&mut self) {
        self.reset_light_state();
    }

    /// Shared bookkeeping reset between the two variants above: everything
    /// except the decision of whether to also recreate `self.parser`.
    fn reset_light_state(&mut self) {
        self.find_query.clear();
        self.find_cursor = None;
        self.history = std::collections::VecDeque::new();
        self.prev = Vec::new();
        self.view_offset = 0;
        self.sel_anchor = None;
        self.sel_focus = None;
        self.sel_ranges.clear();
        self.displayed_text = Vec::new();
        self.csi_state = CsiState::Normal;
        self.csi_pending = Vec::new();
        self.raw = std::collections::VecDeque::new();
        self.charset = crate::terminal::CharsetTracker::default();
        self.mouse_tracked = false;
        self.focus_reporting = false;
    }

    // ---- Absolute-coordinate selection helpers (#18 follow-up) -------------
    //
    // The "combined" buffer is `history` (oldest first) followed by the live
    // screen rows.  A visible window of `rows` rows looks at a slice of it whose
    // top index depends on whether we're at the live bottom or scrolled up.

    /// Live screen rows plus the count of non-blank ones at the top.
    fn live_rows(&self) -> (Vec<Line>, usize) {
        let s = self.parser.screen();
        let (rows, cols) = s.dims();
        let live: Vec<Line> = (0..rows).map(|r| build_row(s, r, cols)).collect();
        let used = live
            .iter()
            .rposition(|(_, runs, _)| !runs.is_empty())
            .map(|i| i + 1)
            .unwrap_or(0);
        (live, used)
    }

    /// `n` rows were evicted from the front of a full `history`, so every
    /// absolute combined-row index now points `n` rows further on. The
    /// scrolled view stays anchored through `view_offset`; move the selection
    /// and the find cursor the same way so they stay on the text the user
    /// picked. Without this, selecting while a log flood filled the scrollback
    /// slid the selection down by one row per new line and selected far more
    /// than was dragged over. A point whose row was evicted clamps to the top.
    fn shift_marks_after_eviction(&mut self, n: usize) {
        let shift = |(row, col): (usize, u16)| match row.checked_sub(n) {
            Some(row) => (row, col),
            None => (0, 0),
        };
        self.sel_anchor = self.sel_anchor.map(shift);
        self.sel_focus = self.sel_focus.map(shift);
        self.sel_ranges.retain(|&(a, f)| a.0 >= n || f.0 >= n);
        for (a, f) in &mut self.sel_ranges {
            *a = shift(*a);
            *f = shift(*f);
        }
        self.find_cursor = self
            .find_cursor
            .and_then(|(row, idx)| row.checked_sub(n).map(|row| (row, idx)));
    }

    /// Absolute combined-row index of the top visible row for the current view.
    fn view_top_abs(&self, _live_used: usize) -> usize {
        let rows = self.parser.screen().dims().0 as usize;
        let hist_len = self.history.len();
        if self.view_offset == 0 {
            // Live view: visible row 0 is live screen row 0 = combined[hist_len].
            hist_len
        } else {
            // Include the screen's full row count (trailing blanks too) so this
            // mapping matches render()'s scroll window — keeping the live and
            // scrolled views continuous after a shrink/grow (#119-followup).
            let combined_len = hist_len + rows;
            combined_len.saturating_sub(rows + self.view_offset)
        }
    }

    /// Map a visible row (0..rows) to its absolute combined-row index.
    pub(crate) fn vis_to_abs(&self, vis_row: u16) -> usize {
        let (_, live_used) = self.live_rows();
        self.view_top_abs(live_used) + vis_row as usize
    }

    /// Highlight rectangles for the current selection, clipped to the visible
    /// window of the current view.
    pub(crate) fn selection_rects_visible(&self, cols: u16) -> Vec<TermMatch> {
        let ranges = if self.sel_ranges.is_empty() {
            match (self.sel_anchor, self.sel_focus) {
                (Some(anchor), Some(focus)) => vec![(anchor, focus)],
                _ => Vec::new(),
            }
        } else {
            self.sel_ranges.clone()
        };
        if ranges.is_empty() {
            return Vec::new();
        }
        let (_, live_used) = self.live_rows();
        let top = self.view_top_abs(live_used);
        let rows = self.parser.screen().dims().0;
        let mut out = Vec::new();
        for ((ar, ac), (fr, fc)) in ranges {
            let (lo_r, lo_c, hi_r, hi_c) = if (ar, ac) <= (fr, fc) {
                (ar, ac, fr, fc)
            } else {
                (fr, fc, ar, ac)
            };
            if (lo_r, lo_c) == (hi_r, hi_c) {
                continue;
            }
            for vis in 0..rows {
                let abs = top + vis as usize;
                if abs < lo_r || abs > hi_r {
                    continue;
                }
                let (c0, c1) = if abs == lo_r && abs == hi_r {
                    (lo_c.min(hi_c), lo_c.max(hi_c))
                } else if abs == lo_r {
                    (lo_c, cols.saturating_sub(1))
                } else if abs == hi_r {
                    (0, hi_c)
                } else {
                    (0, cols.saturating_sub(1))
                };
                out.push(TermMatch {
                    row: vis as i32,
                    col: c0 as i32,
                    len: (c1.saturating_sub(c0) + 1) as i32,
                });
            }
        }
        out
    }

    /// If the current find query is outside the visible window, jump to the
    /// first matching row in scrollback/live content so old serial output can be
    /// found without manually scrolling back first (#233).
    pub(crate) fn scroll_to_first_find_match(&mut self, query: &str) -> bool {
        if query.is_empty() || self.parser.screen().alternate_screen() {
            return false;
        }
        let q = query.to_lowercase();
        let (live, _) = self.live_rows();
        let rows = self.parser.screen().dims().0 as usize;
        let hist_len = self.history.len();
        let combined_len = hist_len + live.len();
        let Some(match_idx) = self
            .history
            .iter()
            .map(HistLine::plain)
            .chain(live.iter().map(|line| line.0.as_str()))
            .position(|line| line.to_lowercase().contains(&q))
        else {
            return false;
        };
        let top = match_idx.min(combined_len.saturating_sub(rows));
        let new_offset = combined_len.saturating_sub(rows + top);
        if self.view_offset == new_offset {
            return false;
        }
        self.view_offset = new_offset;
        true
    }

    // ---- Find navigation (#535) --------------------------------------------

    /// Every match of `query` as (combined row, char index), in buffer order,
    /// over scrollback + live screen (only the screen on the alternate
    /// screen, whose scrollback can't be scrolled to). Same rule as the
    /// on-screen highlights: ASCII case-insensitive, matches don't overlap.
    pub(crate) fn find_all(&self, query: &str) -> Vec<(usize, usize)> {
        let q: Vec<char> = query.chars().map(|c| c.to_ascii_lowercase()).collect();
        if q.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if !self.parser.screen().alternate_screen() {
            for (row, line) in self.history.iter().enumerate() {
                out.extend(match_starts(line.plain(), &q).map(|start| (row, start)));
            }
        }
        let hist_len = self.history.len();
        let (live, _) = self.live_rows();
        for (r, line) in live.iter().enumerate() {
            out.extend(match_starts(&line.0, &q).map(|start| (hist_len + r, start)));
        }
        out
    }

    /// Settle on (`dir` 0), or step to the next (1) / previous (-1) match of
    /// `query`, wrapping at either end, and scroll it into view. Returns the
    /// 1-based position and the total (0, 0 when nothing matches).
    pub(crate) fn find_step(&mut self, query: &str, dir: i32) -> (usize, usize) {
        let matches = self.find_all(query);
        if matches.is_empty() {
            self.find_cursor = None;
            return (0, 0);
        }
        let rows = self.parser.screen().dims().0 as usize;
        let (_, live_used) = self.live_rows();
        let top = self.view_top_abs(live_used);
        let bottom = top + rows;
        let last = matches.len() - 1;
        let index = match (dir, self.find_cursor) {
            (0, Some(cursor)) => matches
                .iter()
                .position(|m| *m == cursor)
                .or_else(|| matches.iter().position(|m| m.0 >= top))
                .unwrap_or(0),
            // A new query: the first match on screen, else the next one below.
            (0, None) => matches
                .iter()
                .position(|m| m.0 >= top && m.0 < bottom)
                .or_else(|| matches.iter().position(|m| m.0 >= top))
                .unwrap_or(0),
            (d, Some(cursor)) if d > 0 => matches.iter().position(|m| *m > cursor).unwrap_or(0),
            (_, Some(cursor)) => matches.iter().rposition(|m| *m < cursor).unwrap_or(last),
            (d, None) if d > 0 => matches.iter().position(|m| m.0 >= top).unwrap_or(0),
            (_, None) => matches.iter().rposition(|m| m.0 < bottom).unwrap_or(last),
        };
        let current = matches[index];
        self.find_cursor = Some(current);
        self.scroll_row_into_view(current.0);
        (index + 1, matches.len())
    }

    /// Scroll so combined row `abs` is visible, about a third from the top
    /// when it was off screen. No-op on the alternate screen.
    fn scroll_row_into_view(&mut self, abs: usize) {
        if self.parser.screen().alternate_screen() {
            return;
        }
        let rows = self.parser.screen().dims().0 as usize;
        let (_, live_used) = self.live_rows();
        let top = self.view_top_abs(live_used);
        if abs >= top && abs < top + rows {
            return;
        }
        let combined_len = self.history.len() + rows;
        let new_top = abs
            .saturating_sub(rows / 3)
            .min(combined_len.saturating_sub(rows));
        self.view_offset = combined_len.saturating_sub(rows + new_top);
    }

    /// Highlight rectangle of the current find match if it is on screen.
    pub(crate) fn find_current_rect(&self) -> Option<TermMatch> {
        let (abs, start) = self.find_cursor?;
        let q: Vec<char> = self.find_query.chars().map(|c| c.to_ascii_lowercase()).collect();
        if q.is_empty() {
            return None;
        }
        let rows = self.parser.screen().dims().0 as usize;
        let (live, live_used) = self.live_rows();
        let top = self.view_top_abs(live_used);
        if abs < top || abs >= top + rows {
            return None;
        }
        let hist_len = self.history.len();
        let text = if abs < hist_len {
            self.history.get(abs)?.plain().to_string()
        } else {
            live.into_iter().nth(abs - hist_len)?.0
        };
        let chars: Vec<char> = text.chars().collect();
        // Output may have rewritten the row (or old history was dropped).
        if start + q.len() > chars.len()
            || chars[start..start + q.len()]
                .iter()
                .map(|c| c.to_ascii_lowercase())
                .ne(q.iter().copied())
        {
            return None;
        }
        let prefix = cell_prefix(&chars);
        Some(TermMatch {
            row: (abs - top) as i32,
            col: prefix[start] as i32,
            len: (prefix[start + q.len()] - prefix[start]) as i32,
        })
    }

    /// Extract the selected text from the combined buffer (whole selection,
    /// even the parts currently scrolled out of view).
    pub(crate) fn selection_has_extent(&self) -> bool {
        if self.sel_ranges.is_empty() {
            return matches!(
                (self.sel_anchor, self.sel_focus),
                (Some(anchor), Some(focus)) if anchor != focus
            );
        }
        self.sel_ranges
            .iter()
            .any(|(anchor, focus)| anchor != focus)
    }

    /// `None` requests paste; `Some("")` is still a selection and must not paste.
    pub(crate) fn take_right_click_selection(&mut self) -> Option<String> {
        if !self.selection_has_extent() {
            return None;
        }
        let text = self.extract_selection_text();
        self.sel_anchor = None;
        self.sel_focus = None;
        self.sel_ranges.clear();
        Some(text)
    }

    pub(crate) fn extract_selection_text(&self) -> String {
        let ranges = if self.sel_ranges.is_empty() {
            match (self.sel_anchor, self.sel_focus) {
                (Some(anchor), Some(focus)) => vec![(anchor, focus)],
                _ => Vec::new(),
            }
        } else {
            self.sel_ranges.clone()
        };
        if ranges.is_empty() {
            return String::new();
        }
        ranges
            .iter()
            .map(|&(anchor, focus)| self.extract_range_text(anchor, focus))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Select the shell-oriented word at a visible grid position and return it.
    /// Paths, host names and flags stay together; whitespace and shell control
    /// punctuation delimit words (#287).
    pub(crate) fn select_word_at(&mut self, row: u16, col: u16) -> Option<String> {
        let line = self.displayed_text.get(row as usize)?;
        let chars: Vec<char> = line.chars().collect();
        let prefix = cell_prefix(&chars);
        let at = char_at_cell_start(&prefix, col as usize);
        let ch = *chars.get(at)?;
        let is_word = |c: char| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '\'' | '"'
                        | '`'
                        | '|'
                        | '&'
                        | ';'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '<'
                        | '>'
                        | ','
                )
        };
        if !is_word(ch) {
            return None;
        }
        let mut start = at;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && is_word(chars[end]) {
            end += 1;
        }
        let abs_row = self.vis_to_abs(row);
        let start_col = prefix[start].min(u16::MAX as usize) as u16;
        let end_col = prefix[end].saturating_sub(1).min(u16::MAX as usize) as u16;
        let range = ((abs_row, start_col), (abs_row, end_col));
        self.sel_ranges.clear();
        self.sel_ranges.push(range);
        self.sel_anchor = Some(range.0);
        self.sel_focus = Some(range.1);
        Some(chars[start..end].iter().collect())
    }

    fn extract_range_text(&self, (ar, ac): (usize, u16), (fr, fc): (usize, u16)) -> String {
        let (lo_r, lo_c, hi_r, hi_c) = if (ar, ac) <= (fr, fc) {
            (ar, ac, fr, fc)
        } else {
            (fr, fc, ar, ac)
        };
        let (live, live_used) = self.live_rows();
        let hist_len = self.history.len();
        let combined_len = hist_len + live_used;
        // Clamp into real content so a focus parked on a blank row below the
        // prompt doesn't emit trailing empty lines.
        let hi_r = hi_r.min(combined_len.saturating_sub(1));
        let mut out = String::new();
        for r in lo_r..=hi_r {
            let line: &str = if r < hist_len {
                self.history[r].plain()
            } else if r - hist_len < live.len() {
                &live[r - hist_len].0
            } else {
                ""
            };
            let chars: Vec<char> = line.chars().collect();
            // `c0`/`c1` are GRID COLUMNS (inclusive). The plain text keeps one
            // char per glyph, so wide (CJK) glyphs make char index != column;
            // map columns → char indices via the cell prefix so the copied text
            // doesn't drift by the number of wide glyphs before it (#132).
            let (c0, c1) = if r == lo_r && r == hi_r {
                (lo_c.min(hi_c), lo_c.max(hi_c))
            } else if r == lo_r {
                (lo_c, u16::MAX)
            } else if r == hi_r {
                (0, hi_c)
            } else {
                (0, u16::MAX)
            };
            let prefix = cell_prefix(&chars);
            let start = char_at_cell_start(&prefix, c0 as usize);
            let end = char_after_cell_end(&prefix, c1 as usize);
            let seg: String = if start < end {
                chars[start..end].iter().collect()
            } else {
                String::new()
            };
            out.push_str(seg.trim_end());
            let wrapped = if r < hist_len {
                self.history[r].wrapped
            } else if r - hist_len < live.len() {
                live[r - hist_len].2
            } else {
                false
            };
            if r != hi_r && !wrapped {
                out.push('\n');
            }
        }
        out
    }

    /// A complete OSC sequence sits in `csi_pending`. OSC 52 (clipboard,
    /// #605) is consumed here; every other OSC goes on to the parser.
    fn finish_osc(&mut self, display: &mut Vec<u8>) {
        if self.csi_pending.starts_with(OSC52_PREFIX) {
            if let Some(text) = parse_osc52(&self.csi_pending) {
                self.osc52_clipboard = Some(text);
            }
            self.csi_pending.clear();
        } else {
            display.extend(self.csi_pending.drain(..));
        }
    }

    /// Feed bytes to vt100 and capture scrolled-off lines into history.
    ///
    /// We detect scroll by diffing the screen before/after a `process`, which
    /// can only recover up to one screen of shift per call.  A single large
    /// burst can scroll many screens at once, so we split the input at newline
    /// boundaries into batches of at most ~half a screen of lines and capture
    /// after each — that way no batch ever scrolls more than the diff can see,
    /// and nothing is lost.  (Splitting only on `\n` is safe: VT escape
    /// sequences never contain a newline.)
    /// The returned bytes are terminal-query replies that must be written back
    /// to the PTY immediately (DSR/CPR and primary device attributes, #328).
    pub(crate) fn ingest(&mut self, input: &[u8]) -> Vec<u8> {
        // Log the stream as received, before client-side JSON reformatting,
        // so the transcript matches what the remote actually sent (#265).
        if let Some(log) = self.session_log.as_mut() {
            log.write_output(input);
        }
        let formatted = self
            .json_format_output
            .then(|| crate::terminal::format_json_output(input));
        let input = formatted.as_deref().unwrap_or(input);
        let mut replies = Vec::new();
        let mut display = Vec::with_capacity(input.len());

        for &byte in input {
            match self.csi_state {
                CsiState::Normal => {
                    if byte == 0x1b {
                        self.csi_pending.clear();
                        self.csi_pending.push(byte);
                        self.csi_state = CsiState::Esc;
                    } else if self.vt100_drawing && byte == 0x0e {
                        // SO: shift output to G1 (#376). Swallowed before the
                        // parser, which has no charset support.
                        self.charset.shift_out();
                    } else if self.vt100_drawing && byte == 0x0f {
                        // SI: back to G0.
                        self.charset.shift_in();
                    } else if self.vt100_drawing {
                        // DEC Special Graphics maps 0x60–0x7e (always standalone
                        // ASCII in a UTF-8 stream) to box-drawing Unicode (#376).
                        match self.charset.map(byte) {
                            Some(ch) => {
                                let mut buf = [0u8; 4];
                                display.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                            None => display.push(byte),
                        }
                    } else {
                        display.push(byte);
                    }
                }
                CsiState::Esc => {
                    if byte == b'[' {
                        self.csi_pending.push(byte);
                        self.csi_state = CsiState::Csi;
                    } else if byte == b']' {
                        // OSC: keep buffering so its payload is never
                        // charset-translated while DEC graphics is active.
                        self.csi_pending.push(byte);
                        self.csi_state = CsiState::Osc;
                    } else if matches!(byte, b'(' | b')' | b'*' | b'+') {
                        // SCS designator intro (`ESC ( 0`, …); the final byte
                        // completes it (#376).
                        self.csi_pending.push(byte);
                        self.csi_state = CsiState::Designate(byte);
                    } else {
                        if byte == b'c' {
                            // RIS (`ESC c`, what `reset` sends) restores G0/G1
                            // to US-ASCII, so a TUI that died in line-drawing
                            // mode can't leave the shell drawn as `q x l` (#543).
                            self.charset = crate::terminal::CharsetTracker::default();
                            // RIS also turns every private mode off.
                            self.focus_reporting = false;
                            self.modify_other_keys = 0;
                        }
                        display.extend(self.csi_pending.drain(..));
                        if byte == 0x1b {
                            self.csi_pending.push(byte);
                        } else {
                            display.push(byte);
                            self.csi_state = CsiState::Normal;
                        }
                    }
                }
                CsiState::Designate(set) => {
                    if byte == 0x1b {
                        // Malformed: a new escape interrupts the designator.
                        // Pass the buffered bytes through and start over.
                        display.extend(self.csi_pending.drain(..));
                        self.csi_pending.push(byte);
                        self.csi_state = CsiState::Esc;
                    } else {
                        self.csi_pending.push(byte);
                        if self.vt100_drawing {
                            self.charset.designate(set, byte);
                        }
                        display.extend(self.csi_pending.drain(..));
                        self.csi_state = CsiState::Normal;
                    }
                }
                CsiState::Osc => {
                    self.csi_pending.push(byte);
                    if byte == 0x07 {
                        self.finish_osc(&mut display);
                        self.csi_state = CsiState::Normal;
                    } else if byte == 0x1b {
                        self.csi_state = CsiState::OscEsc;
                    } else if self.csi_pending.len() > osc_buffer_limit(&self.csi_pending) {
                        // Malformed/unbounded OSC: stop buffering, same escape
                        // hatch as the CSI arm below. The parser ignores the
                        // rest, so an oversized OSC 52 simply does nothing.
                        display.extend(self.csi_pending.drain(..));
                        self.csi_state = CsiState::Normal;
                    }
                }
                CsiState::OscEsc => {
                    self.csi_pending.push(byte);
                    if byte == b'\\' {
                        // ST terminator.
                        self.finish_osc(&mut display);
                        self.csi_state = CsiState::Normal;
                    } else {
                        self.csi_state = CsiState::Osc;
                    }
                }
                CsiState::Csi => {
                    self.csi_pending.push(byte);
                    if (0x40..=0x7e).contains(&byte) {
                        if let Some(enabled) = focus_reporting_mode(&self.csi_pending) {
                            self.focus_reporting = enabled;
                        }
                        if let Some(level) = modify_other_keys_mode(&self.csi_pending) {
                            self.modify_other_keys = level;
                        }
                        if let Some(kind) = terminal_query(&self.csi_pending) {
                            self.ingest_display_bytes(&display);
                            display.clear();
                            match kind {
                                TerminalQuery::Status => replies.extend_from_slice(b"\x1b[0n"),
                                TerminalQuery::CursorPosition { private } => {
                                    let (row, col) = self.parser.screen().cursor_position();
                                    let response = if private {
                                        format!("\x1b[?{};{}R", row + 1, col + 1)
                                    } else {
                                        format!("\x1b[{};{}R", row + 1, col + 1)
                                    };
                                    replies.extend_from_slice(response.as_bytes());
                                }
                                // Identify only as a VT100 with the advanced
                                // video option; do not claim unsupported features.
                                TerminalQuery::PrimaryDeviceAttributes => {
                                    replies.extend_from_slice(b"\x1b[?1;2c")
                                }
                                TerminalQuery::ModifyOtherKeys => {
                                    replies.extend_from_slice(
                                        format!("\x1b[>4;{}m", self.modify_other_keys).as_bytes(),
                                    );
                                }
                            }
                        } else {
                            // Rewrite HVP (`CSI … f`) to CUP (`CSI … H`) because
                            // vt100 implements only the latter.
                            if byte == b'f' {
                                if let Some(final_byte) = self.csi_pending.last_mut() {
                                    *final_byte = b'H';
                                }
                            }
                            display.extend(self.csi_pending.drain(..));
                        }
                        self.csi_pending.clear();
                        self.csi_state = CsiState::Normal;
                    } else if self.csi_pending.len() > 64 {
                        // Malformed/unbounded CSI: stop buffering and let vt100
                        // handle the bytes as ordinary terminal input.
                        display.extend(self.csi_pending.drain(..));
                        self.csi_state = CsiState::Normal;
                    }
                }
            }
        }

        self.ingest_display_bytes(&display);
        replies
    }

    /// Process locally generated terminal state without logging it as remote output
    /// or running remote stream preprocessing (`csi_state`, charset, JSON formatting).
    pub(crate) fn ingest_local(&mut self, input: &[u8]) {
        self.ingest_display_bytes(input);
    }

    fn ingest_display_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        // CSI 3 J means "erase saved lines", and CSI 2 J ("erase display") is
        // what `clear` and Ctrl+L send when the terminfo has no E3 capability.
        // Both mean the pre-erase scrollback is gone. The vt100 crate clears its
        // own scrollback, but MeatShell maintains a separate rendered history and
        // a raw replay stream for resize reflow. Drop both sides of that history,
        // including when the CSI sequence was split across SSH reads (#319).
        //
        // Only the new bytes (plus a short tail from `self.raw`, for a sequence
        // split across SSH reads) can contain a new erase or alt-screen toggle.
        // Scanning the whole retained stream instead cost a 2 MiB memmove + scan
        // per chunk, which dominated ingest during log floods.
        let carry = self.raw.len().min(15);
        let window_start = self.raw.len() - carry;
        let start_alt = self.parser.screen().alternate_screen();
        let erase_saved_through = {
            let mut probe = Vec::with_capacity(carry + bytes.len());
            probe.extend(self.raw.range(window_start..).copied());
            probe.extend_from_slice(bytes);
            last_normal_screen_erase(&probe, carry, start_alt).map(|end| window_start + end)
        };
        // Retain the (post-rewrite) stream, capped, so a resize can replay it at
        // the new width and reflow already-printed output (#169).
        self.raw.extend(bytes.iter().copied());
        // Only erases that occurred on the normal screen trim the replay stream:
        // entering (`?1049h ... CSI 2J`), repainting, or leaving (`CSI 2J ... ?1049l`)
        // an alt-screen program like Vim/tmux must preserve both `raw` and `history`.
        if let Some(end) = erase_saved_through {
            self.raw.drain(..end);
        }
        self.cap_raw();
        self.feed_batched(bytes);
        // Only clear MeatShell's scrollback history when an erase actually ran
        // on the normal screen (`clear` / Ctrl+L). When Vim exits it often emits
        // `CSI 2J` (clearing its own alt screen) followed by `CSI ?1049l` in the
        // same read; checking only the post-feed `alternate_screen()` state used
        // to misclassify that teardown as a normal-screen clear and wipe the
        // pre-Vim scrollback. (A plain disconnect has no erase and keeps its
        // history — see `release_history_keep_screen`, #451.)
        if erase_saved_through.is_some() {
            // Erasing the scrollback is evicting every history row at once:
            // move the selection with the live screen instead of dropping it.
            // Ink-based CLIs (Grok CLI, Gemini CLI…) send `CSI 2J CSI 3J CSI H`
            // on every re-render once their output outgrows the window — a
            // spinner does that several times a second — so clearing here made
            // their output impossible to select (#560). A selection that lay
            // only in the erased history still goes away.
            let erased = self.history.len();
            let on_screen = |point: Option<(usize, u16)>| point.is_some_and(|(row, _)| row >= erased);
            let keep = on_screen(self.sel_anchor)
                || on_screen(self.sel_focus)
                || self.sel_ranges.iter().any(|&(a, f)| a.0 >= erased || f.0 >= erased);
            if keep {
                self.shift_marks_after_eviction(erased);
            } else {
                self.sel_anchor = None;
                self.sel_focus = None;
                self.sel_ranges.clear();
                self.find_cursor = None;
            }
            self.history.clear();
            self.prev.clear();
            self.view_offset = 0;
        }
    }

    /// Feed a (already HVP-rewritten) byte slice to vt100 in bounded batches,
    /// capturing scrolled-off lines into history after each (see the `ingest`
    /// doc comment). Besides newlines, bound the approximate display width:
    /// one very long physical line can wrap through many screens without ever
    /// containing `\n` (#385). Does NOT touch `self.raw`, so it is reused by
    /// both live ingest and resize-reflow replay.
    fn feed_batched(&mut self, bytes: &[u8]) {
        let (rows, cols) = self.parser.screen().dims();
        let rows = rows as usize;
        let batch_lines = (rows / 2).max(1);
        let cell_budget = batch_lines.saturating_mul(cols as usize).max(1);
        let mut start = 0usize;
        let mut nl = 0usize;
        let mut cells = 0usize;
        for i in 0..bytes.len() {
            if bytes[i] == b'\n' {
                nl += 1;
            } else if bytes[i] == b'\t' {
                // A tab can advance up to eight terminal cells.
                cells = cells.saturating_add(8);
            } else if bytes[i] >= 0x20 && bytes[i] & 0xc0 != 0x80 {
                // Count ASCII and UTF-8 leading bytes. Wide Unicode occupies at
                // most two cells, and the half-screen budget leaves that margin.
                cells = cells.saturating_add(1);
            }
            if nl >= batch_lines || cells >= cell_budget {
                self.ingest_chunk(&bytes[start..=i]);
                start = i + 1;
                nl = 0;
                cells = 0;
            }
        }
        if start < bytes.len() {
            self.ingest_chunk(&bytes[start..]);
        }
    }

    /// Trim the retained stream to `RAW_CAP`, dropping from the front up to the
    /// next line boundary so a replay never starts mid-escape / mid-wrapped-line.
    fn cap_raw(&mut self) {
        if self.raw.len() <= RAW_CAP {
            return;
        }
        let overflow = self.raw.len() - RAW_CAP;
        self.raw.drain(0..overflow);
        while let Some(&b) = self.raw.front() {
            self.raw.pop_front();
            if b == b'\n' {
                break;
            }
        }
    }

    /// Resize-reflow (#169): rebuild the screen + scrollback at a new width by
    /// replaying the retained byte stream through a fresh parser. vt100 itself
    /// can't reflow (`set_size` just truncates/pads each row), and we only keep
    /// rendered grid rows in `history`, so replaying the raw stream is what lets
    /// long lines rewrap to the new width like FinalShell. Used only on the normal
    /// screen — alt-screen programs (tmux/vim) get a SIGWINCH redraw from the
    /// remote instead.
    pub(crate) fn reflow(&mut self, new_rows: u16, new_cols: u16) {
        let stream: Vec<u8> = self.raw.iter().copied().collect();
        self.parser = crate::terminal::vt_parser(new_rows, new_cols, 5000);
        self.history.clear();
        self.prev.clear();
        self.view_offset = 0;
        // Scrollback line count changes, so absolute selection coords no longer map.
        self.sel_anchor = None;
        self.sel_focus = None;
        self.sel_ranges.clear();
        self.feed_batched(&stream);
        // Replaying retained output from a smaller window can reinstate a stale
        // DECSTBM scroll region (e.g. `\x1b[1;24r` emitted by ncurses/vim/apt
        // when the terminal was 24 rows tall). If the cursor later lands on the
        // bottom row below that stale margin, LF becomes a no-op and every new
        // line overwrites the same row until Ctrl+L. Reset the scroll region to
        // the full new height while keeping the cursor where replay left it.
        let (cur_row, cur_col) = self.parser.screen().cursor_position();
        let reset = format!("\x1b[r\x1b[{};{}H", cur_row + 1, cur_col + 1);
        self.parser.process(reset.as_bytes());
    }

    /// Refresh the cached `mouse_tracked` flag from the parser's current mouse
    /// protocol state (the remote app enables it with e.g. `\x1b[?1000h` /
    /// `\x1b[?1002h`).  Kept as a cached bool so the UI hot path doesn't need
    /// to lock the parser to decide how a click behaves.
    fn sync_mouse_tracked(&mut self) {
        self.mouse_tracked =
            self.parser.screen().mouse_protocol_mode() != vt100::MouseProtocolMode::None;
    }

    /// Process one bounded batch and capture any lines that scrolled off the top
    /// (skipped for alt-screen programs like vim/nano).
    fn ingest_chunk(&mut self, bytes: &[u8]) {
        // Detect full-screen-clear sequences *before* processing so we can
        // suppress history for programs that redraw without alt-screen (e.g.
        // btop configured with `alt-screen = false`).
        // We look for \033[H (cursor-home) and \033[2J / \033[J (erase display)
        // as indicators that the program is doing a full-screen refresh.
        let has_cursor_home = bytes.windows(3).any(|w| w == b"\x1b[H");
        let has_erase_display =
            bytes.windows(4).any(|w| w == b"\x1b[2J") || bytes.windows(3).any(|w| w == b"\x1b[J");
        let is_fullscreen_refresh = has_cursor_home && has_erase_display;

        self.parser.process(bytes);
        self.sync_mouse_tracked();
        let (is_alt, rows, cols) = {
            let s = self.parser.screen();
            let (r, c) = s.dims();
            (s.alternate_screen(), r, c)
        };
        if !is_alt && self.parser.screen().scrollback_len() > 0 {
            // MeatShell keeps its own `history` (filled by `detect_scroll`
            // below), so vt100's copy of rows that scrolled off the normal
            // screen is redundant. vt100 0.18's `set_size` also pulls rows
            // back out of that scrollback when the screen grows: if it held
            // rows we already moved into `history`, growing the window inside
            // tmux/vim would show them twice after leaving the alt screen.
            // Keeping it empty here means a resize only round-trips the rows
            // the resize itself pushed out (#544).
            self.parser.screen_mut().clear_scrollback();
        }
        if is_alt {
            // Snap to live view whenever we're on the alt screen — this
            // prevents old history (accumulated before alt-screen was entered)
            // from mixing with the full-screen program's output after a scroll.
            self.view_offset = 0;
            self.prev.clear();
            return;
        }
        if is_fullscreen_refresh {
            // Non-alt-screen full-screen refresh (btop, htop with alt disabled…).
            // Don't capture lines into history; they'd mix with the next frame.
            self.view_offset = 0;
            self.prev.clear();
            return;
        }
        let curr: Vec<Line> = {
            let s = self.parser.screen();
            (0..rows).map(|r| build_row(s, r, cols)).collect()
        };
        if !self.prev.is_empty() {
            let k = detect_scroll(&self.prev, &curr);
            for line in self.prev.iter().take(k) {
                self.history.push_back(HistLine::from(line));
            }
            let mut evicted = 0usize;
            while self.history.len() > MAX_HISTORY {
                self.history.pop_front();
                evicted += 1;
            }
            if evicted > 0 {
                self.shift_marks_after_eviction(evicted);
            }
            // `view_offset` is measured backwards from the live bottom.  If
            // output scrolls while the user is reading history, keeping the
            // same offset would move their viewport forward by `k` rows. Move
            // the offset back by the number of newly captured rows instead so
            // the content under the scrollbar stays anchored (#306). At the
            // live bottom (`0`) output-following remains unchanged.
            if self.view_offset > 0 && k > 0 {
                self.view_offset = self.view_offset.saturating_add(k).min(self.history.len());
            }
        }
        self.prev = curr;
    }

    /// Render the terminal grid for the current scrollback `view_offset`
    /// (0 = live).  Caches the displayed plain text for find/selection.
    pub(crate) fn render(&mut self) -> BuiltScreen {
        let (is_alt, rows, cols, cur_row, cur_col) = {
            let s = self.parser.screen();
            let (r, c) = s.dims();
            let (cr, cc) = s.cursor_position();
            (s.alternate_screen(), r, c, cr, cc)
        };

        // --- Live view (also alt-screen): render the current grid -----------
        if is_alt || self.view_offset == 0 {
            let mut spans = Vec::new();
            let mut displayed = Vec::with_capacity(rows as usize);
            let mut last_content = 0i32;
            let s = self.parser.screen();
            for r in 0..rows {
                let (plain, runs, _wrapped) = build_row(s, r, cols);
                let runs = if is_alt {
                    runs
                } else {
                    highlight_plain_output(
                        runs,
                        self.output_highlight,
                        &self.custom_highlight_rules,
                    )
                };
                if !runs.is_empty() {
                    last_content = r as i32;
                }
                for hs in runs {
                    spans.extend(render_term_span(&hs, r as i32, self.is_dark));
                }
                displayed.push(plain.trim_end().to_string());
            }
            self.displayed_text = displayed;
            let rows_used = if is_alt {
                rows as i32
            } else {
                last_content + 1
            };
            return BuiltScreen {
                spans,
                cursor_row: cur_row as i32,
                cursor_col: cur_col as i32,
                rows_used,
                is_alt,
                mouse_tracked: self.mouse_tracked,
                scroll_max: if is_alt { 0 } else { self.history.len() as i32 },
                scroll_offset: 0,
            };
        }

        // --- Scrolled view: window into history ++ live content -------------
        let live: Vec<Line> = {
            let s = self.parser.screen();
            (0..rows).map(|r| build_row(s, r, cols)).collect()
        };
        let hist_len = self.history.len();
        // Include the screen's trailing blank rows in the scroll range so this
        // scrolled view stays continuous with the live view (view_offset 0).
        // Trimming to only the used rows made the two views misalign after a
        // shrink-then-grow (dragging the SFTP panel over the terminal and back),
        // so scrolling back jumped at the bottom instead of moving line-by-line
        // (#119-followup).
        let combined_len = hist_len + live.len();
        let win = rows as usize;
        let start = combined_len.saturating_sub(win + self.view_offset);
        let end = (start + win).min(combined_len);

        let mut spans = Vec::new();
        let mut displayed = Vec::with_capacity(win);
        for (d, idx) in (start..end).enumerate() {
            let (plain, runs) = if idx < hist_len {
                let line = &self.history[idx];
                (line.plain(), line.spans())
            } else {
                let line = &live[idx - hist_len];
                (line.0.as_str(), line.1.clone())
            };
            let runs =
                highlight_plain_output(runs, self.output_highlight, &self.custom_highlight_rules);
            for hs in &runs {
                spans.extend(render_term_span(hs, d as i32, self.is_dark));
            }
            displayed.push(plain.trim_end().to_string());
        }
        while displayed.len() < win {
            displayed.push(String::new());
        }
        self.displayed_text = displayed;
        BuiltScreen {
            spans,
            cursor_row: (self.parser.screen().cursor_position().0 as i32
                + self.view_offset as i32)
                .min(self.parser.screen().dims().0 as i32),
            cursor_col: self.parser.screen().cursor_position().1 as i32,
            rows_used: win as i32,
            is_alt: false,
            mouse_tracked: self.mouse_tracked,
            scroll_max: self.history.len() as i32,
            scroll_offset: self.view_offset as i32,
        }
    }
}

// ---------------------------------------------------------------------------
// Normal-screen erase detection (alt-screen aware)
// ---------------------------------------------------------------------------

/// Find the end offset (within `probe`) of the last `CSI 2J` or `CSI 3J`
/// sequence that executed on the normal screen.
///
/// Tracks DEC private alt-screen toggles (`?47`, `?1047`, `?1049`, including
/// combined parameter lists like `?1049;2004l`) so erases sent while entering,
/// repainting, or exiting an alt-screen program (e.g. Vim sending `CSI 2J`
/// followed by `CSI ?1049l` in the same chunk) never wipe normal-screen
/// scrollback or its resize-reflow replay stream.
///
/// `carry` is the prefix length copied from `self.raw` to catch sequences split
/// across reads; `start_alt` is the parser's alt-screen state immediately after
/// `probe[..carry]`, so only sequences completing past `carry` are evaluated.
fn last_normal_screen_erase(probe: &[u8], carry: usize, start_alt: bool) -> Option<usize> {
    let mut in_alt = start_alt;
    let mut last_erase = None;
    let mut i = 0;
    while i < probe.len() {
        if probe[i] != 0x1b || i + 1 >= probe.len() || probe[i + 1] != b'[' {
            i += 1;
            continue;
        }
        if i + 4 <= probe.len()
            && (probe[i + 2] == b'2' || probe[i + 2] == b'3')
            && probe[i + 3] == b'J'
        {
            let end = i + 4;
            if end > carry && !in_alt {
                last_erase = Some(end);
            }
            i = end;
            continue;
        }
        if i + 2 < probe.len() && probe[i + 2] == b'?' {
            let mut j = i + 3;
            while j < probe.len() && (probe[j].is_ascii_digit() || probe[j] == b';') {
                j += 1;
            }
            if j < probe.len() && (probe[j] == b'h' || probe[j] == b'l') {
                let end = j + 1;
                if end > carry {
                    let params = &probe[i + 3..j];
                    let toggles_alt = params
                        .split(|&b| b == b';')
                        .any(|p| p == b"47" || p == b"1047" || p == b"1049");
                    if toggles_alt {
                        in_alt = probe[j] == b'h';
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    last_erase
}

// ---------------------------------------------------------------------------
// OSC 52: remote programs setting the local clipboard (#605)
// ---------------------------------------------------------------------------
// `ESC ] 52 ; <selection> ; <base64> (BEL | ESC \\)` is how tmux copy-mode,
// Claude Code, Codex, Neovim and others copy over SSH, where they cannot reach
// the local clipboard any other way. Only writes are honoured: a query
// (`<base64>` = "?") would let any remote program read the clipboard, so it is
// never answered.

const OSC52_PREFIX: &[u8] = b"\x1b]52;";
/// Largest OSC 52 sequence buffered (base64), ~3 MiB of copied text.
pub(crate) const OSC52_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Every other OSC (titles, colours, hyperlinks) stays small.
const OSC_MAX_BYTES: usize = 4096;

fn osc_buffer_limit(pending: &[u8]) -> usize {
    // Only a sequence that is *confirmed* to be an OSC 52 write earns the large
    // budget. `ESC ]` alone must not: a stray `ESC ]` in a binary serial stream
    // (or any OSC that never terminates) is withheld from the screen while it is
    // buffered, so 4 MiB would look like minutes of a dead terminal on a
    // 115200-baud line — 0.8.5's 4 KiB cap recovered in well under a second
    // (#619). A real OSC 52 write confirms its `ESC ] 52 ;` prefix within the
    // first five bytes, so a payload split across reads still gets the budget.
    if pending.starts_with(OSC52_PREFIX) {
        OSC52_MAX_BYTES
    } else {
        OSC_MAX_BYTES
    }
}

/// The text of a complete OSC 52 write, or `None` for queries, clears, and
/// payloads that are not base64-encoded UTF-8.
pub(crate) fn parse_osc52(sequence: &[u8]) -> Option<String> {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    use base64::Engine as _;
    let body = sequence.strip_prefix(OSC52_PREFIX)?;
    let body = body
        .strip_suffix(b"\x07")
        .or_else(|| body.strip_suffix(b"\x1b\\"))?;
    // `<selection>;` — c (clipboard), p (primary), s, 0-7; all go to the one
    // clipboard this platform has.
    let split = body.iter().position(|&b| b == b';')?;
    let data = &body[split + 1..];
    if data.is_empty() || data == b"?" {
        return None;
    }
    // Some senders drop the padding or wrap long lines.
    let cleaned: Vec<u8> = data.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let engine = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let bytes = engine.decode(cleaned).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod osc52_tests {
    use super::*;

    #[test]
    fn writes_decode_and_queries_are_refused() {
        assert_eq!(parse_osc52(b"\x1b]52;c;aGVsbG8gd29ybGQ=\x07").as_deref(), Some("hello world"));
        // ST terminator, empty selection, no padding, CJK text.
        assert_eq!(parse_osc52(b"\x1b]52;;5L2g5aW9\x1b\\").as_deref(), Some("你好"));
        assert_eq!(parse_osc52(b"\x1b]52;c;aGk\x07").as_deref(), Some("hi"));
        // A query must never be answered; clears and junk are ignored.
        assert_eq!(parse_osc52(b"\x1b]52;c;?\x07"), None);
        assert_eq!(parse_osc52(b"\x1b]52;c;\x07"), None);
        assert_eq!(parse_osc52(b"\x1b]52;c;!!notbase64\x07"), None);
        assert_eq!(parse_osc52(b"\x1b]52;c;//79\x07"), None, "not UTF-8");
    }

    #[test]
    fn only_osc52_gets_the_large_buffer() {
        assert_eq!(osc_buffer_limit(b"\x1b]52;c;AAAA"), OSC52_MAX_BYTES);
        assert_eq!(osc_buffer_limit(b"\x1b]52;"), OSC52_MAX_BYTES);
        assert_eq!(osc_buffer_limit(b"\x1b]0;title"), OSC_MAX_BYTES);
        assert_eq!(osc_buffer_limit(b"\x1b]8;;http"), OSC_MAX_BYTES);
        // An OSC that could still turn out to be OSC 52 gets no large budget:
        // if it never terminates, everything buffered here is missing from the
        // screen, so 4 MiB would look like a dead terminal on a serial line
        // (#619). The confirmed prefix still earns the budget within five bytes.
        assert_eq!(osc_buffer_limit(b"\x1b]5"), OSC_MAX_BYTES);
        assert_eq!(osc_buffer_limit(b"\x1b]"), OSC_MAX_BYTES);
    }
}

#[cfg(test)]
mod focus_reporting_tests {
    use super::focus_reporting_mode;

    #[test]
    fn enable_and_disable_are_recognised() {
        assert_eq!(focus_reporting_mode(b"\x1b[?1004h"), Some(true));
        assert_eq!(focus_reporting_mode(b"\x1b[?1004l"), Some(false));
    }

    #[test]
    fn combined_mode_lists_mentioning_1004_are_honoured() {
        assert_eq!(focus_reporting_mode(b"\x1b[?1;1004h"), Some(true));
        assert_eq!(focus_reporting_mode(b"\x1b[?1004;1002;1006l"), Some(false));
    }

    #[test]
    fn other_modes_and_junk_are_ignored() {
        assert_eq!(focus_reporting_mode(b"\x1b[?1002h"), None);
        assert_eq!(focus_reporting_mode(b"\x1b[?1049l"), None);
        assert_eq!(focus_reporting_mode(b"\x1b[?1004;h"), None);
        assert_eq!(focus_reporting_mode(b"\x1b[1004h"), None);
        assert_eq!(focus_reporting_mode(b"\x1b[?1004"), None);
    }
}

#[cfg(test)]
mod modify_other_keys_tests {
    use super::{modify_other_keys_mode, terminal_query, TerminalQuery};

    #[test]
    fn set_and_reset_are_recognised() {
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;2m"), Some(2));
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;1m"), Some(1));
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;0m"), Some(0));
        assert_eq!(modify_other_keys_mode(b"\x1b[>4m"), Some(0));
        assert_eq!(modify_other_keys_mode(b"\x1b[>4n"), Some(0));
    }

    #[test]
    fn other_resources_and_junk_are_ignored() {
        assert_eq!(modify_other_keys_mode(b"\x1b[>1;2m"), None);
        assert_eq!(modify_other_keys_mode(b"\x1b[>2m"), None);
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;m"), None);
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;x m"), None);
        assert_eq!(modify_other_keys_mode(b"\x1b[4;2m"), None);
        assert_eq!(modify_other_keys_mode(b"\x1b[>4;2"), None);
    }

    #[test]
    fn the_query_is_recognised() {
        assert_eq!(terminal_query(b"\x1b[?4m"), Some(TerminalQuery::ModifyOtherKeys));
        assert_eq!(terminal_query(b"\x1b[?4h"), None);
    }
}
