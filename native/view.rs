use crate::{
    store::*,
    ui::{App, Command, Mode::*},
};
use ratatui::style::Styled;
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use std::collections::{HashMap, HashSet};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
const fn gray(n: u8) -> Color {
    Color::Rgb(n, n, n)
}
const PAPER: Color = gray(244);
const MUTE: Color = gray(138);
// Charcoal Atelier, shared with the iPhone journal.
const FIELD: Color = gray(22);
const BODY: Color = Color::Rgb(214, 210, 204);
const BAR: Color = gray(74);
const PANEL: Color = gray(0);
const HAIRLINE: Color = gray(58);
const LINK: Color = gray(189);
fn inverse() -> Style {
    Style::new().bg(PAPER).fg(gray(17))
}
type Row = Line<'static>;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourcePos {
    pub line: usize,
    pub byte: usize,
}

pub struct FeedLayout {
    pub x: u16,
    pub top: u16,
    pub rows: Vec<Vec<Option<SourcePos>>>,
}

impl FeedLayout {
    pub fn hit(&self, column: u16, row: u16) -> Option<SourcePos> {
        let j = row.checked_sub(self.top)? as usize;
        let row = self.rows.get(j)?;
        if row.is_empty() {
            return None;
        }
        let col = column.checked_sub(self.x)? as usize;
        row.get(col.min(row.len() - 1)).copied().flatten()
    }
}

pub struct Entry {
    label: String,
    text: String,
    edited: String,
    width: usize,
    rows: Vec<Row>,
    map: Vec<Vec<usize>>,
}

pub type Cache = HashMap<String, Entry>;
fn line(f: &mut Frame, x: u16, y: u16, w: u16, s: impl Into<Row>) {
    if y < f.area().height {
        f.render_widget(s.into(), Rect::new(x, y, w, 1))
    }
}
fn half_block(top: Color, bottom: Color) -> Span<'static> {
    match (top, bottom) {
        (Color::Reset, Color::Reset) => Span::raw(" "),
        (Color::Reset, bottom) => "▄".fg(bottom),
        (top, Color::Reset) => "▀".fg(top),
        (top, bottom) => "▀".fg(top).bg(bottom),
    }
}
// Use the same 7×6 pixel mark and wordmark in the journal and the tutorial.
fn logo(frame: u8) -> Vec<Row> {
    let pixel = |col: u16, row: u16| {
        let dx = col.abs_diff(3);
        let dy = (row * 2).abs_diff(5);
        let brighten = |at, base, peak| if frame.abs_diff(at) <= 1 { peak } else { base };
        match (dx, dy) {
            (0 | 1, 1) => PAPER,
            (0, 3) => brighten(1, LINK, PAPER),
            (2, 3) | (1, 5) => brighten(3, MUTE, PAPER),
            (3, 1) => brighten(5, MUTE, LINK),
            _ => Color::Reset,
        }
    };
    (0..3)
        .map(|row| {
            let mut dots = (0..7)
                .map(|col| half_block(pixel(col, row * 2), pixel(col, row * 2 + 1)))
                .collect::<Vec<_>>();
            dots.push(if row == 1 {
                "  EKO".fg(PAPER).bold()
            } else {
                Span::raw("     ")
            });
            Line::from(dots)
        })
        .collect()
}

fn prose(text: &str, width: usize) -> Vec<Row> {
    prose_rows(text, width).0
}

fn finish_row(
    row: Row,
    cells: &mut Vec<usize>,
    last: usize,
    out: &mut Vec<Row>,
    maps: &mut Vec<Vec<usize>>,
) {
    let mut map = std::mem::take(cells);
    map.push(last);
    out.push(row);
    maps.push(map);
}

// Wrap prose and remember, for each display column, the byte offset in
// `text` that produced it. A sentinel ends each row, so a screen selection
// can copy the original text without timestamps, margins or wrap breaks.
fn prose_rows(text: &str, width: usize) -> (Vec<Row>, Vec<Vec<usize>>) {
    let mut out = vec![];
    let mut maps = vec![];
    if text.is_empty() {
        return (out, maps);
    }
    let mut pieces: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        pieces.pop();
    }
    let mut base = 0usize;
    for raw in pieces {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let start = base;
        base += raw.len() + 1;
        let mut row = Line::default();
        let mut cells: Vec<usize> = vec![];
        let mut last = start;
        let mut cursor = start;
        for token in line.split_inclusive(char::is_whitespace) {
            // Keep brackets, punctuation and following spaces in the body ink.
            static INLINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
                regex::Regex::new(r"(?:^|\()(#[a-zA-Z0-9][a-zA-Z0-9/_-]*|https?://[^\s]+)").unwrap()
            });
            let token_start = cursor;
            cursor += token.len();
            let highlight = INLINE.captures(token).and_then(|c| c.get(1)).map(|m| {
                let end = m
                    .as_str()
                    .trim_end_matches(['.', ',', ';', ')', ']', '!', '?'])
                    .len();
                m.start()..m.start() + end
            });
            if row.width() + token.trim_end().width() > width && row.width() > 0 {
                finish_row(
                    std::mem::take(&mut row),
                    &mut cells,
                    last,
                    &mut out,
                    &mut maps,
                );
                last = token_start;
            }
            let mut chunk = String::new();
            let mut used = row.width();
            let mut style = Style::new().fg(BODY);
            for (idx, c) in token.char_indices() {
                let next = if highlight.as_ref().is_some_and(|r| r.contains(&idx)) {
                    Style::new().fg(LINK).underlined()
                } else {
                    Style::new().fg(BODY)
                };
                if next != style {
                    if !chunk.is_empty() {
                        row.push_span(Span::styled(std::mem::take(&mut chunk), style))
                    }
                    style = next;
                }
                let n = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                if used + n > width {
                    if c.is_whitespace() {
                        continue;
                    }
                    row.push_span(Span::styled(std::mem::take(&mut chunk), style));
                    finish_row(
                        std::mem::take(&mut row),
                        &mut cells,
                        last,
                        &mut out,
                        &mut maps,
                    );
                    used = 0;
                }
                chunk.push(c);
                for _ in 0..n {
                    cells.push(token_start + idx);
                }
                last = token_start + idx + c.len_utf8();
                used += n
            }
            row.push_span(Span::styled(chunk, style))
        }
        finish_row(row, &mut cells, last, &mut out, &mut maps);
    }
    (out, maps)
}
fn day_label(d: &str) -> String {
    date(d).map_or_else(|_| d.to_owned(), |n| n.format("%Y-%m-%d (%a)").to_string())
}
fn fit_path(path: &str, width: usize) -> String {
    if path.width() <= width {
        return path.into();
    }
    if width == 0 {
        return String::new();
    }
    let mut left = width - 1;
    let mut start = path.len();
    for (offset, g) in path.grapheme_indices(true).rev() {
        if g.width() > left {
            break;
        }
        left -= g.width();
        start = offset;
    }
    format!("…{}", &path[start..])
}
fn feed(f: &mut Frame, a: &mut App, bottom: u16) {
    let w = f.area().width;
    let width = w.saturating_sub(4).min(92);
    let x = (w - width) / 2;
    let day = &a.day;
    let active = day.active();
    let mut left = vec![" EKO ".fg(PAPER).bold()];
    if a.dev {
        left.push("[DEV] ".fg(MUTE))
    }

    left.push("· ".fg(MUTE));
    left.push(format!("{} ", day_label(&day.date)).fg(BODY));
    if a.past() {
        left.push(" PAST ".set_style(inverse()))
    }
    if day.branches() > 1 {
        left.push(format!(" ⎇ {} branches", day.branches()).fg(MUTE))
    }
    if let Some(&i) = active.last()
        && !day.label(i).is_empty()
    {
        left.push(format!(" [{}]", day.label(i)).fg(PAPER))
    }
    let header = Line::from(left);
    let len = header.width();
    line(f, 0, 0, w, header);
    let words: usize = active
        .iter()
        .map(|&i| strval(&day.entries[i]["text"]).split_whitespace().count())
        .sum();
    let n = active.len();
    let count = if n != day.entries.len() {
        format!("{n}/{} entries", day.entries.len())
    } else if n == 1 {
        "1 entry".into()
    } else {
        format!("{n} entries")
    };
    let right = format!("{count} · {words}w ");
    if len + right.width() + 2 <= w as usize {
        line(f, 0, 0, w, Line::from(right.fg(MUTE)).right_aligned())
    }
    line(f, 0, 1, w, "─".repeat(w as usize).fg(HAIRLINE));
    let height = bottom.saturating_sub(3) as usize;
    let mut intro = Vec::new();
    if let Some(prev) = day.header["continuedFrom"]["date"].as_str() {
        intro.push(Line::from(vec![
            "↳ continued from ".fg(MUTE),
            day_label(prev).fg(LINK).underlined(),
            " (/prev)".fg(MUTE),
        ]));
        intro.push(Line::default());
    }
    if active.is_empty() {
        a.feed = None;
        let available = height.saturating_sub(intro.len());
        for (i, l) in intro.into_iter().take(height).enumerate() {
            line(f, x, 3 + i as u16, width, l)
        }
        let top = bottom.saturating_sub(available as u16);
        if a.past() {
            f.render_widget(Paragraph::new("No entries on this branch. Press /tree to inspect branches or /today to return.").fg(MUTE).wrap(Wrap{trim:true}),Rect::new(x,top,width,available as u16));
            return;
        }
        // Keep the writing cue visible even when the editor leaves just one row.
        let limit = width as usize;
        let version = concat!(" v", env!("CARGO_PKG_VERSION"));
        let mut rows = if available >= 5 && limit >= 12 + version.width() {
            let mut mark = logo(7);
            // Center the whole lockup without shifting the outer pixel rows.
            mark[0].push_span(" ".repeat(version.width()));
            mark[1].push_span(version.fg(MUTE));
            mark[2].push_span(" ".repeat(version.width()));
            mark
        } else if available >= 2 {
            let mut name = Line::from("EKO".fg(PAPER).bold());
            if name.width() + version.width() <= limit {
                name.push_span(version.fg(MUTE));
            }
            vec![name]
        } else {
            vec![]
        };
        if available > rows.len() + 1 {
            rows.push(Line::default());
        }
        let hint = ["Type and press Enter.", "Enter to save", "Enter saves"]
            .into_iter()
            .find(|text| text.width() <= limit)
            .unwrap_or("Enter");
        rows.push(hint.fg(LINK).into());

        let y = top as usize + available.saturating_sub(rows.len()) / 2;
        for (i, l) in rows.into_iter().enumerate() {
            if i + y < bottom as usize {
                line(f, 0, (i + y) as u16, w, l.centered())
            }
        }
        return;
    }
    for &i in &active {
        let e = &day.entries[i];
        let key = strval(&e["id"]);
        let text = strval(&e["text"]);
        let edited = strval(&e["editedAt"]);
        let label = day.label(i);
        let stale = !a.cache.get(key).is_some_and(|c| {
            c.label == label && c.text == text && c.edited == edited && c.width == width as usize
        });
        if stale {
            let mut stamp = vec![strval(&e["ts"])[11..16].to_string().fg(MUTE)];
            if !label.is_empty() {
                stamp.push(format!("  [{label}]").fg(PAPER))
            }
            if !edited.is_empty() || e.get("revises").is_some() || e.get("history").is_some() {
                stamp.push("  ✎".fg(MUTE))
            }
            let stamp = Line::from(stamp);
            let stamp_width = stamp.width();
            let mut rows = vec![stamp];
            let mut map = vec![vec![0usize; stamp_width + 1]];
            let (body, body_map) = prose_rows(text, width as usize);
            rows.extend(body);
            map.extend(body_map);
            rows.push(Line::default());
            map.push(vec![text.len()]);
            a.cache.insert(
                key.into(),
                Entry {
                    label: label.into(),
                    text: text.into(),
                    edited: edited.into(),
                    width: width as usize,
                    rows,
                    map,
                },
            );
        }
    }
    let intro_rows = intro.len();
    let body_rows: usize = active
        .iter()
        .map(|&i| a.cache[strval(&day.entries[i]["id"])].rows.len())
        .sum();
    let total = intro_rows + body_rows;
    a.scroll = a.scroll.min(total.saturating_sub(height));
    let start = total.saturating_sub(height + a.scroll);
    let mut layout = FeedLayout {
        x,
        top: 3,
        rows: Vec::new(),
    };
    let mut at = 0usize;
    for item in &intro {
        if at >= start && at < start + height {
            let j = at - start;
            line(f, x, 3 + j as u16, width, item.clone());
            layout.rows.push(vec![None]);
        }
        at += 1;
    }
    if at < start + height {
        for (pos, &i) in active.iter().enumerate() {
            if at >= start + height {
                break;
            }
            let entry = &a.cache[strval(&day.entries[i]["id"])];
            for (r, item) in entry.rows.iter().enumerate() {
                if at >= start + height {
                    break;
                }
                if at >= start {
                    let j = at - start;
                    line(f, x, 3 + j as u16, width, item.clone());
                    layout.rows.push(
                        entry.map[r]
                            .iter()
                            .map(|&byte| Some(SourcePos { line: pos, byte }))
                            .collect(),
                    );
                }
                at += 1;
            }
        }
    }
    if let Some((anchor, focus)) = a.selection {
        let (lo, hi) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        if lo != hi {
            let area = f.area();
            let buf = f.buffer_mut();
            for (j, item) in layout.rows.iter().enumerate() {
                let y = 3 + j as u16;
                if y >= area.height {
                    break;
                }
                let cells = item
                    .len()
                    .saturating_sub(1)
                    .min(area.width.saturating_sub(x) as usize);
                let mut run: Option<u16> = None;
                for (col, cell) in item.iter().enumerate().take(cells) {
                    let hit = cell.is_some_and(|p| lo <= p && p < hi);
                    if hit && run.is_none() {
                        run = Some(x + col as u16);
                    }
                    if !hit && let Some(from) = run.take() {
                        for xx in from..x + col as u16 {
                            buf[(xx, y)].set_style(inverse());
                        }
                    }
                }
                if let Some(from) = run {
                    for xx in from..x + cells as u16 {
                        buf[(xx, y)].set_style(inverse());
                    }
                }
            }
        }
    }
    a.feed = Some(layout);
}
// Match the Pi editor's inset suggestion list. Only the selected text is inverted.
fn commands(f: &mut Frame, options: &[Command], choice: usize, inner: u16) -> u16 {
    let h = f.area().height;
    let capacity = (h - 9).clamp(1, 7) as usize;
    if options.is_empty() {
        return 1;
    }
    let counter = options.len() > capacity.min(6) && capacity > 1;
    let visible = options.len().min(6).min(capacity - usize::from(counter));
    let height = visible as u16 + u16::from(counter);
    let choice = choice.min(options.len() - 1);
    let start = choice
        .saturating_sub(visible / 2)
        .min(options.len() - visible);
    let y = h - height - 1;
    for (offset, &(name, description)) in options[start..start + visible].iter().enumerate() {
        let selected = start + offset == choice;
        let prefix = if selected { "→ " } else { "  " };
        let mut text = format!("{prefix}/{name}");
        let mut row = Line::default();
        if inner > 40 {
            text = format!("{text:<13} ");
            let detail: String = description
                .chars()
                .take((inner as usize).saturating_sub(text.chars().count() + 2))
                .collect();
            if selected {
                text.push_str(&detail)
            } else {
                row.push_span(detail.fg(MUTE))
            }
        }
        row.spans.insert(
            0,
            Span::styled(
                text,
                if selected {
                    inverse()
                } else {
                    Style::new().fg(BODY)
                },
            ),
        );
        line(f, 3, y + offset as u16, inner.saturating_sub(2), row);
    }
    if counter {
        line(
            f,
            3,
            h - 2,
            inner,
            format!("  ({}/{})", choice + 1, options.len()).fg(MUTE),
        )
    }
    height
}
// TextArea tracks logical lines and character indices. Only the view should
// know the terminal width, since two sessions may be editing the same draft.
fn editor_rows(
    lines: &[String],
    (cy, cx): (usize, usize),
    width: usize,
) -> (Vec<String>, (usize, usize)) {
    let mut rows = Vec::new();
    let mut cursor = (0, 0);
    let breakable = |c: char| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}');
    for (i, text) in lines.iter().enumerate() {
        let mut row = String::new();
        let mut used = 0;
        let mut col = 0;
        for token in text.split_inclusive(breakable) {
            let word = token.trim_end_matches(breakable);
            if used > 0 && used + word.width() > width {
                rows.push(std::mem::take(&mut row));
                used = 0;
            }
            // Only oversized words need to break inside a word. Keep emoji
            // sequences and combining marks together even at the right edge.
            for (offset, cluster) in token.grapheme_indices(true) {
                let cells = cluster.width();
                let next = col + cluster.chars().count();
                let at_cursor = i == cy && (col..next).contains(&cx);
                if used + cells > width {
                    // A separator after a full word is the break itself.
                    // Keep it in the draft without indenting the next row.
                    if offset == word.len() && !word.is_empty() {
                        if at_cursor {
                            cursor = (rows.len(), used);
                        }
                        col = next;
                        continue;
                    }
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                }
                if at_cursor {
                    cursor = (rows.len(), used);
                }
                row.push_str(cluster);
                used += cells;
                col = next;
            }
        }
        if i == cy && col == cx {
            cursor = (rows.len(), used);
        }
        rows.push(row);
    }
    (rows, cursor)
}

#[test]
fn word_wrap_cursor() {
    let lines = ["one two three".to_owned(), "".into(), "abcd ef".into()];
    let (rows, cursor) = editor_rows(&lines, (0, 8), 8);
    assert_eq!(rows, ["one two ", "three", "", "abcd ef"]);
    assert_eq!(cursor, (1, 0));
    assert_eq!(editor_rows(&lines, (0, 10), 8).1, (1, 2));
    assert_eq!(editor_rows(&lines, (1, 0), 8).1, (2, 0));
    assert_eq!(editor_rows(&lines, (2, 7), 8).1, (3, 7));
    let full = ["123456 next".to_owned()];
    assert_eq!(editor_rows(&full, (0, 6), 6).1, (0, 6));
    assert_eq!(
        editor_rows(&full, (0, 7), 6),
        (vec!["123456".into(), "next".into()], (1, 0))
    );
}

#[test]
fn wrap_long_and_wide_words() {
    let text = "go abcde👩‍💻e\u{301}fghi";
    let (rows, cursor) = editor_rows(&[text.to_owned()], (0, text.chars().count()), 6);
    assert_eq!(rows, ["go ", "abcde", "👩‍💻e\u{301}fgh", "i"]);
    assert_eq!(cursor, (3, 1));
    let (rows, cursor) = editor_rows(&["  hi 世界".into()], (0, 7), 7);
    assert_eq!(rows, ["  hi ", "世界"]);
    assert_eq!(cursor, (1, 4));
}

fn time_title() -> Span<'static> {
    format!(" {} ", &stamp()[11..16]).fg(PAPER).bold()
}

fn prompt_box(border: Color, title: Span<'static>) -> Block<'static> {
    Block::bordered()
        .border_style(Style::new().fg(border))
        .title(Line::from(vec!["─".fg(border), title]))
}

fn editor(f: &mut Frame, a: &App) -> u16 {
    let Rect {
        width: w,
        height: h,
        ..
    } = f.area();
    let past = a.past() && a.edit.is_null();
    let options = a.options();
    let inner = w - 10;
    let menu = commands(f, &options, a.choice, inner);
    let cap = (h - menu - 7).clamp(1, 12);
    let (rows, cursor) = editor_rows(a.editor.lines(), a.editor.cursor(), inner as usize);
    let visible = cap.min(rows.len().min(65535) as u16);
    let top = h - menu - visible - 5;
    let border = if past {
        MUTE
    } else if !a.edit.is_null() {
        PAPER
    } else {
        BAR
    };
    let title = if past {
        format!(" READ ONLY · {} ", a.day.date).fg(MUTE)
    } else if !a.edit.is_null() {
        let time = &strval(&a.edit["ts"])[11..16];
        if w >= 38 {
            format!(" ✎ EDITING {time} · Esc cancel ")
        } else {
            format!(" ✎ {time} ")
        }
        .set_style(inverse())
    } else {
        time_title()
    };
    f.render_widget(
        prompt_box(border, title),
        Rect::new(1, top, w - 2, visible + 4),
    );
    let skip = (cursor.0 + 1).saturating_sub(visible as usize);
    let below = rows.len().saturating_sub(skip + visible as usize);
    for (y, count, arrow) in [(top, skip, "↑"), (top + visible + 3, below, "↓")] {
        if count > 0 {
            let note = format!(" {arrow}{count} ");
            let n = note.width() as u16;
            if y != top || n + 33 < w {
                line(f, w - 2 - n, y, n, note.fg(MUTE))
            }
        }
    }
    for (i, s) in rows
        .into_iter()
        .skip(skip)
        .take(visible as usize)
        .enumerate()
    {
        let y = top + 2 + i as u16;
        if i == 0 {
            let glyph = if past {
                ">".fg(MUTE)
            } else if a.edit.is_null() {
                ">".fg(PAPER).bold()
            } else {
                ">".fg(PAPER)
            };
            line(f, 4, y, 1, glyph);
        }
        line(f, 6, y, inner, s.fg(if past { MUTE } else { BODY }));
    }
    if a.mode == Write {
        f.set_cursor_position((6 + cursor.1 as u16, top + 2 + (cursor.0 - skip) as u16))
    }
    let hint = if !a.notice.is_empty() {
        a.notice.clone()
    } else if !a.day.issues.is_empty() {
        format!("{} journal issues · run eko doctor", a.day.issues.len())
    } else {
        "Shift+Enter: newline | /help: commands | /quit: quit".into()
    };
    let path = format!("{} ", crate::folder::display(&a.dir));
    if !a.day.leaf.is_null() && hint.width() + path.width() + 4 < w as usize {
        line(f, 0, h - 1, w, Line::from(path.fg(MUTE)).right_aligned())
    }
    line(
        f,
        0,
        h - 1,
        w,
        format!(" {hint}").fg(if a.notice.is_empty() { MUTE } else { PAPER }),
    );
    top.saturating_sub(1)
}
pub fn draw(f: &mut Frame, a: &mut App) {
    let area = f.area();
    a.feed = None;
    // Include empty rows and gutters, even while resizing.
    f.buffer_mut()
        .set_style(area, Style::new().fg(BODY).bg(FIELD));
    if area.width < 16 || area.height < 9 {
        return;
    }
    if !a.day.date.is_empty() && !matches!(a.mode, Tutorial(_)) {
        let top = editor(f, a);
        feed(f, a, top)
    }
    if a.mode != Write {
        for c in &mut f.buffer_mut().content {
            for color in [&mut c.fg, &mut c.bg] {
                if let Color::Rgb(r, g, b) = *color {
                    let dim = |v: u8| ((u16::from(v) * 58 + 122) / 244) as u8;
                    *color = Color::Rgb(dim(r), dim(g), dim(b));
                }
            }
        }
        if let Tutorial(step) = a.mode {
            dialogue(f, a, step);
        } else {
            overlay(f, a)
        }
    }
}
#[test]
fn help_keeps_replay_dev_only() {
    for dev in [false, true] {
        let help = help_rows(dev, 80);
        assert!(help.iter().any(|row| row.to_string().contains("/help")));
        assert_eq!(
            help.iter().any(|row| row.to_string().contains("/tutorial")),
            dev
        );
    }
}

fn help_rows(dev: bool, width: u16) -> Vec<Row> {
    let mut rows = vec![
        Line::from(format!("v{}", env!("CARGO_PKG_VERSION")))
            .fg(PAPER)
            .bold(),
        Line::from("─".repeat(width as usize)).fg(HAIRLINE),
        Line::default(),
    ];
    for (key, detail) in [
        ("Enter", "Add an entry on today"),
        ("Shift+Enter", "Newline inside an entry"),
        ("Ctrl+C", "Clear the shared draft or cancel a local edit"),
        ("PgUp/PgDn", "Scroll the journal"),
        ("Drag", "Select text and copy on release"),
        ("/help", "Show this menu"),
        ("/tree", "c copy, e edit, l label, d delete (Ctrl+T)"),
        ("/open", "Open a journal by date (Ctrl+O)"),
        ("/lists", "Browse hashtags or open /lists:todo"),
        ("/prev", "Linked previous journal, or the prior day"),
        ("/next", "Next newer journal"),
        ("/today", "Return to today"),
        ("/recover", "Recover an unfinished edit or older draft"),
        ("/trash", "Restore or permanently delete entries"),
        ("/change-directory", "Switch, move, or merge journals"),
        ("/tutorial", "Replay the first-run dialog"),
        ("/reload", "Reload the latest build (Ctrl+R)"),
        ("/quit", "Exit eko"),
    ] {
        if dev || !matches!(key, "/tutorial" | "/reload") {
            rows.push(Line::from(vec![
                format!("{key:<18}").fg(PAPER),
                detail.fg(MUTE),
            ]))
        }
    }
    rows.push(Line::default());
    rows.push(Line::from("Past days are read-only. /today writes again.").fg(MUTE));
    rows
}

fn branch_marker(active: bool, leaf: bool) -> Span<'static> {
    let mark = if leaf {
        "●"
    } else if active {
        "•"
    } else {
        "◦"
    };
    mark.fg(if active { PAPER } else { MUTE })
}

// Hide only the current membership tag. Keep the editable text intact.
fn list_body(text: &str, tag: &str) -> String {
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:^|[\s(])#([a-zA-Z0-9][a-zA-Z0-9/_-]*)").unwrap()
    });
    let mut out = String::new();
    let mut start = 0;
    for matched in TAG.captures_iter(text) {
        let name = matched.get(1).unwrap();
        if !name.as_str().eq_ignore_ascii_case(tag) {
            continue;
        }
        let mut before = &text[start..name.start() - 1];
        start = name.end();
        if before.ends_with('(') && text[start..].starts_with(')') {
            before = &before[..before.len() - 1];
            start += 1;
        }
        out.push_str(before.trim_end_matches([' ', '\t']));
    }
    out.push_str(&text[start..]);
    let body = out.trim();
    if body.is_empty() {
        "(no text)".into()
    } else {
        body.into()
    }
}

#[test]
fn list_body_hides_only_the_current_tag() {
    assert_eq!(list_body("#ToDo read #book #todo", "todo"), "read #book");
    assert_eq!(
        list_body("read (#todo) today #todo/work https://x/#todo", "todo"),
        "read today #todo/work https://x/#todo"
    );
    assert_eq!(list_body("#todo", "todo"), "(no text)");
}

fn list_rows(a: &App, width: u16) -> (Vec<Row>, usize, Vec<usize>) {
    let mut rows = vec![];
    let mut selected = 0;
    let mut numbers = vec![];
    if a.mode == Browse {
        for (i, (name, path)) in a.browser.rows.iter().enumerate() {
            let marker = if i == 0 {
                "✓ "
            } else if name == ".." {
                "↑ "
            } else {
                "  "
            };
            let label = if name == ".." { "Parent folder" } else { name };
            let badge = if *path == a.dir { "  ·  current" } else { "" };
            rows.push(Line::from(vec![
                format!("{marker}{label}").fg(if i == 0 { PAPER } else { BODY }),
                badge.fg(MUTE),
            ]));
            numbers.push(i + 1);
        }
        return (rows, a.browser.cursor, numbers);
    }
    if a.mode == Lists {
        for tag in a.list_names() {
            let count = a.lists.groups[tag].active.len().to_string();
            let space = (width as usize).saturating_sub(count.len() + 1);
            let mut name = format!("#{tag}");
            if name.len() > space {
                name.truncate(space.saturating_sub(1));
                name.push('…');
            }
            let gap = width as usize - name.width() - count.len();
            rows.push(Line::from(vec![
                name.fg(BODY),
                " ".repeat(gap).into(),
                count.fg(MUTE),
            ]));
            numbers.push(rows.len());
        }
        return (rows, a.selected, numbers);
    }
    if a.mode == TagList {
        for (index, item) in a.lists.items().iter().enumerate() {
            if index == a.selected {
                selected = rows.len();
            }
            let text = list_body(&item.text, &a.lists.tag);
            for (line, mut row) in prose(&text, width as usize - 2).into_iter().enumerate() {
                let prefix = if line == 0 { "• " } else { "  " };
                row.spans.insert(0, prefix.fg(PAPER));
                rows.push(row);
                numbers.push(index + 1);
            }
        }
        return (rows, selected, numbers);
    }
    if a.mode == Trash {
        for (i, item) in a.trash.iter().enumerate() {
            let entry = &item.data["entry"];
            let ts = strval(&entry["ts"]).get(11..16).unwrap_or("??:??");
            let preview = strval(&entry["text"]).lines().next().unwrap_or("");
            let days = item.remaining_days();
            rows.push(Line::from(vec![
                format!("{}  {ts}  ", item.day()).fg(BODY),
                format!("{days:2}d left  ").fg(MUTE),
                preview.to_owned().fg(BODY),
            ]));
            numbers.push(i + 1)
        }
        return (rows, a.selected, numbers);
    }
    if a.mode == Archive {
        for (idx, (d, info)) in a.archive_rows().into_iter().enumerate() {
            let open = d == &a.day.date;
            let badge = match (d == &a.current, open) {
                (true, true) => " (today, open)",
                (false, true) => " (open)",
                (true, false) => " (today)",
                _ => "",
            };
            rows.push(Line::from(vec![
                day_label(d).fg(if open { PAPER } else { BODY }),
                format!("{badge}  {info}").fg(MUTE),
            ]));
            numbers.push(idx + 1)
        }
        return (rows, a.selected, numbers);
    }
    let active: HashSet<_> = a.day.active().into_iter().collect();
    for (idx, (i, prefix)) in a.tree_rows().into_iter().enumerate() {
        let e = &a.day.entries[i];
        if idx > 0 && a.filter.is_empty() && prefix.ends_with("─ ") {
            let caption = a.day.caption(i);
            let mut rule = Line::default();
            if !caption.is_empty() {
                rule.push_span("── ".fg(MUTE));
                rule.push_span(format!("{caption} ").fg(PAPER))
            }
            rule.push_span("─".repeat(width as usize).fg(MUTE));
            rows.push(rule);
            numbers.push(idx + 1);
        }
        if idx == a.selected {
            selected = rows.len()
        }
        let on = active.contains(&i);
        let text = strval(&e["text"]);
        let snippet = text.lines().next().unwrap_or("").trim();
        let mut row = Line::from(vec![
            prefix.fg(MUTE),
            branch_marker(on, e["id"] == a.day.leaf),
            format!(" [{}] ", &strval(&e["ts"])[11..16]).fg(MUTE),
            snippet.to_owned().fg(if on { BODY } else { MUTE }),
        ]);
        if text.contains('\n') {
            row.push_span(" ↵".fg(MUTE))
        }
        if !a.day.label(i).is_empty() {
            row.push_span(format!(" [{}]", a.day.label(i)).fg(if on { PAPER } else { MUTE }))
        }
        if !e["editedAt"].is_null() || !e["revises"].is_null() || !e["history"].is_null() {
            row.push_span(" ✎".fg(MUTE))
        }
        rows.push(row);
        numbers.push(idx + 1)
    }
    (rows, selected, numbers)
}

fn tutorial_prompt(f: &mut Frame, a: &App, area: Rect) {
    // Use the journal's text layout and terminal cursor. TextArea's default
    // widget underlines the current line, including the unused columns.
    let boxed = area.height >= 3;
    let inset = if boxed { 3 } else { 0 };
    let inner = area.width - 2 * inset - 2;
    let (rows, (cy, cx)) = editor_rows(a.input.lines(), a.input.cursor(), inner as usize);
    let padding = if area.height >= 5 {
        2
    } else if boxed {
        1
    } else {
        0
    };
    let visible = (area.height - 2 * padding) as usize;
    let skip = (cy + 1).saturating_sub(visible);
    if boxed {
        f.render_widget(prompt_box(BAR, " Folder ".fg(PAPER).bold()), area);
    }
    let x = area.x + inset;
    let y = area.y + padding;
    line(f, x, y, 1, ">".fg(PAPER).bold());
    for (i, row) in rows.into_iter().skip(skip).take(visible).enumerate() {
        line(f, x + 2, y + i as u16, inner, row.fg(BODY));
    }
    f.set_cursor_position((x + 2 + cx as u16, y + (cy - skip) as u16));
}

fn dialogue(f: &mut Frame, a: &mut App, page: crate::tutorial::Page) {
    use crate::tutorial::Page::*;
    let screen = f.area();
    let w = screen.width.min(56);
    let pad = if w < 34 { 1 } else { 3 };
    let width = w - 2 * pad;
    let replay = !a.dir.as_os_str().is_empty();
    let typing = page == Folder && !replay;
    let h = screen.height.min(if typing { 19 } else { 16 });
    let x = (screen.width - w) / 2;
    let y = (screen.height - h) / 2;
    let tx = x + pad;
    let footer = y + h - 2;
    let rect = Rect::new(x, y, w, h);
    f.render_widget(Clear, rect);
    f.render_widget(
        Block::bordered()
            .fg(BODY)
            .bg(PANEL)
            .border_style(Style::new().fg(PAPER)),
        rect,
    );

    let start = if h >= 12 {
        let frame = if a.speech.speaking() {
            ((a.speech.revealed / 4) % 8) as u8
        } else {
            7
        };
        for (i, row) in logo(frame).into_iter().enumerate() {
            line(f, tx, y + 1 + i as u16, width, row);
        }
        y + 5
    } else {
        line(f, tx, y, 5, " EKO ".fg(PAPER).bold());
        y + 1
    };
    a.compact_dialogue = width < 44 || footer - start < 7;
    let script = page.message(replay, a.compact_dialogue);
    let message: String = script.chars().take(a.speech.revealed).collect();
    let mut body = Rect::new(tx, start, width, footer - start);
    if page == Preview {
        let (time, text) = (crate::tutorial::SAMPLE_TIME, crate::tutorial::SAMPLE_TEXT);
        // Keep the sample in place while Eko's line types out above it.
        let lead = 2;
        let roomy = body.height >= lead + 6;
        let pad = u16::from(roomy);
        let inset = if width >= 24 { 3 } else { 2 };
        let inner = width - inset - 1;
        let mut lines = prose(text, inner as usize);
        let cap = (body.height - lead - 3 - 2 * pad).clamp(1, 3) as usize;
        if lines.len() > cap {
            lines.truncate(cap);
            let last = lines.last_mut().unwrap();
            let mut short = String::new();
            for g in last.to_string().graphemes(true) {
                if short.width() + g.width() >= inner as usize {
                    break;
                }
                short.push_str(g);
            }
            *last = Line::from(format!("{short}…"));
        }
        let top = start + lead + 1;
        let height = 1 + lines.len() as u16 + 2 * pad;
        let panel = Rect::new(tx, top, width, height);
        f.render_widget(
            Block::new()
                .bg(FIELD)
                .borders(Borders::LEFT)
                .border_style(Style::new().fg(BAR)),
            panel,
        );
        line(f, tx + inset, top + pad, inner, time.to_owned().fg(MUTE));
        for (i, row) in lines.into_iter().enumerate() {
            line(f, tx + inset, top + pad + 1 + i as u16, inner, row);
        }
        let note = if width >= 32 {
            "Sample entry. This isn't saved."
        } else {
            "Sample."
        };
        if top + height < footer {
            line(f, tx, top + height, width, note.fg(MUTE));
        }
        body.height = lead;
    }
    if typing {
        // Reserve three lines for the question and one for the input hint.
        let space = body.height.saturating_sub(4);
        let height = match space {
            0..=2 => 1,
            3..=4 => 3,
            _ => 5,
        };
        let note_y = footer - 1 - u16::from(space >= 7);
        let area = Rect::new(tx, note_y - height, width, height);
        body.height = area.y - start;
        tutorial_prompt(f, a, area);
        line(f, tx, note_y, width, "Tab to browse".fg(MUTE));
    } else if page == Folder {
        let path = crate::folder::display(&a.dir);
        let room = footer.saturating_sub(start);
        if room >= 4 {
            let height = if room >= 8 { 5 } else { 3 };
            let top = footer - height;
            let area = Rect::new(tx, top, width, height);
            f.render_widget(prompt_box(BAR, " Folder ".fg(PAPER).bold()), area);
            let inner = width.saturating_sub(4) as usize;
            line(
                f,
                tx + 2,
                top + height / 2,
                width.saturating_sub(4),
                fit_path(&path, inner).fg(LINK),
            );
            body.height = top.saturating_sub(start);
        } else {
            body.height -= 2;
            line(
                f,
                tx,
                footer - 2,
                width,
                fit_path(&path, width as usize).fg(LINK),
            );
        }
    }
    f.render_widget(
        Paragraph::new(message).fg(BODY).wrap(Wrap { trim: true }),
        body,
    );

    let hint = if width < 28 { "Esc" } else { "Esc  Skip" };
    let action = match page {
        _ if width < 28 || a.speech.speaking() => "Enter",
        Preview | DailyFile => "Enter  Next",
        Folder if !replay => "Enter  Confirm",
        Goodbye => "Enter  Write",
        _ => "Enter",
    };
    let arrow = if a.speech.speaking() || !a.speech.arrow {
        " "
    } else {
        "▸"
    };
    if a.notice.is_empty() {
        line(f, tx, footer, width, hint.fg(MUTE));
        line(
            f,
            tx,
            footer,
            width,
            Line::from(format!("{action} {arrow}").fg(PAPER)).right_aligned(),
        );
    } else {
        line(f, tx, footer, width, a.notice.clone().fg(PAPER));
    }
}

fn overlay(f: &mut Frame, a: &mut App) {
    let screen = f.area();
    let w = screen.width.min(102);
    let listing = matches!(
        a.mode,
        Tree | Archive | Filter | Trash | Browse | Lists | TagList
    );
    let filtered = matches!(a.mode, Archive | Lists | Filter | Browse)
        || a.mode == Tree && !a.filter.is_empty();
    let (rows, selected, numbers) = if listing {
        list_rows(a, w - 4)
    } else {
        (vec![], 0, vec![])
    };
    let max_rows = if a.mode == Archive {
        (screen.height / 2).saturating_sub(2).max(5)
    } else {
        (screen.height as f32 * 0.55) as u16 - 2
    };
    let visible = rows.len().clamp(1, max_rows as usize) as u16;
    let h = screen.height.saturating_sub(2).min(match a.mode {
        Dir | Label | Delete => 10,
        Review => 15,
        Purge => 12,
        ListEdit => 15,
        ListRemove | ListInfo => 10,
        Help => {
            if a.dev {
                26
            } else {
                24
            }
        }
        _ => 5 + visible + if filtered { 2 } else { 0 },
    });
    let x = (screen.width - w) / 2;
    let y = (screen.height - h) / 2;
    let rect = Rect::new(x, y, w, h);
    f.render_widget(Clear, rect);
    f.render_widget(
        Block::bordered()
            .fg(BODY)
            .bg(PANEL)
            .border_style(Style::new().fg(PAPER)),
        rect,
    );
    let (title, help) = match a.mode {
        Dir if a.dir.as_os_str().is_empty() => ("JOURNAL DIRECTORY", "Enter confirm | Tab browse"),
        Dir => ("CHANGE DIRECTORY", "Enter review | Tab browse | Esc back"),
        Browse => (
            "CHOOSE FOLDER",
            if w < 55 {
                "Enter open | ← up | Space choose | Esc"
            } else {
                "Enter open | ← up | Space choose | p path | . hidden | Esc back"
            },
        ),
        Review => ("CHANGE DIRECTORY", "↑/↓ select | Enter confirm | Esc back"),
        Purge => ("DELETE PERMANENTLY?", "y delete forever | Esc cancel"),
        Delete => ("DELETE ENTRY", "Enter delete | Esc cancel"),
        Label => ("LABEL", "Enter save label | Esc cancel"),
        Trash => (
            "TRASH  ·  30 DAYS",
            "↑/↓ select | Enter restore | d delete permanently | Esc close",
        ),
        Lists => ("LISTS", "↑/↓ select | Enter open | Esc close"),
        TagList if a.lists.removed => ("", "Enter restore | i info | Esc back"),
        TagList if w < 50 => ("", "i info  e edit  d remove  t trash"),
        TagList => ("", "i info | e edit | d remove | t trash | Esc back"),
        ListEdit => ("", "Enter save | Shift+Enter newline | Esc cancel"),
        ListRemove => ("", "Enter remove | Esc cancel"),
        ListInfo => ("", "Esc back"),
        Archive => ("ARCHIVE", "↑/↓ select | Enter open day | Esc cancel"),
        Help => ("HELP", "Esc close"),
        Filter => ("TREE", "Type to filter | Enter browse | Esc clear"),
        Tree if a.past() => (
            "TREE",
            "c copy | Enter view | / filter | Esc close | read-only",
        ),
        _ => (
            "TREE",
            "c copy | Enter switch | e edit | l label | d delete | / filter | Esc close",
        ),
    };
    let title = match a.mode {
        Tree | Filter => {
            let n = a.day.branches();
            format!(
                "TREE | {} ({} entries, {n} {})",
                day_label(&a.day.date),
                a.day.entries.len(),
                if n == 1 { "branch" } else { "branches" }
            )
        }
        ListEdit => format!("EDIT ITEM  ·  #{}", a.lists.tag),
        ListRemove => format!("REMOVE FROM #{}?", a.lists.tag),
        TagList if a.lists.removed => {
            format!(
                "LIST TRASH  ·  #{} ({})",
                a.lists.tag,
                a.lists.items().len()
            )
        }
        TagList => format!("#{} ({})", a.lists.tag, a.lists.items().len()),
        ListInfo => format!("ITEM INFO  ·  #{}", a.lists.tag),
        Archive => format!(
            "ARCHIVE ({} {})",
            a.archive.len(),
            if a.archive.len() == 1 { "day" } else { "days" }
        ),
        _ => title.into(),
    };
    let bar = Style::new().bg(BAR).fg(PAPER);
    f.render_widget(
        Paragraph::new(format!(" {title}")).style(bar),
        Rect::new(x + 1, y + 1, w - 2, 1),
    );
    let mut footer = help.to_string();
    let mut status = None;
    let mut area = Rect::new(x + 2, y + 3, w - 4, h - 6);
    if listing || matches!(a.mode, Help | ListInfo) {
        area.y -= 1;
        area.height += 1
    }
    let prompt = match a.mode {
        Dir => "to> ",
        Label => "label> ",
        Archive | Lists | Filter => "filter> ",
        _ => "",
    };
    if !prompt.is_empty() {
        let pos = if matches!(a.mode, Archive | Lists | Filter) {
            area.y
        } else {
            y + h - 4
        };
        line(f, x + 2, pos, w - 4, prompt.fg(MUTE));
        let n = prompt.len() as u16;
        f.render_widget(&a.input, Rect::new(x + 2 + n, pos, w - 4 - n, 1));
        if pos == area.y {
            area.y += 1
        }
        area.height = area.height.saturating_sub(1)
    }
    if filtered && area.height > 1 {
        if matches!(a.mode, Tree | Browse) {
            let description = if a.mode == Browse {
                fit_path(
                    &crate::folder::display(&a.browser.path),
                    area.width as usize,
                )
            } else {
                format!("/ {}  (press / to edit filter)", a.filter)
            };
            line(f, area.x, area.y, area.width, description.fg(MUTE));
            area.y += 1;
            area.height -= 1;
        }
        if area.height > 1 {
            line(
                f,
                area.x,
                area.y,
                area.width,
                "─".repeat(area.width as usize).fg(HAIRLINE),
            );
            area.y += 1;
            area.height -= 1;
        }
    }
    let body = match a.mode {
        Review => {
            use eko_core::transfer::Action::*;
            if let Some(plan) = &a.plan {
                // Keep the distinguishing end of long iCloud paths visible.
                let folder = |label: &str, path: &std::path::Path, count: usize| {
                    let path = crate::folder::display(path);
                    let suffix = format!(
                        "  ·  {count} {}",
                        if count == 1 { "entry" } else { "entries" }
                    );
                    let width = (area.width as usize).saturating_sub(6 + suffix.width());
                    let path = fit_path(&path, width);
                    Line::from(format!("{label:<6}{path}{suffix}"))
                };
                let mut lines = vec![
                    folder("From", &a.dir, plan.counts[1]).fg(MUTE),
                    folder("To", &plan.destination, plan.counts[0]).fg(BODY),
                    Line::default(),
                ];
                let actions = [
                    (
                        Switch,
                        "Switch",
                        "Open the destination. Leave originals in place.",
                    ),
                    (
                        Move,
                        "Move",
                        "Verify copies, then remove original daily files.",
                    ),
                    (Merge, "Merge", "Copy missing entries. Keep both journals."),
                ];
                for (i, (action, name, detail)) in actions.iter().enumerate() {
                    let selected = i == a.choice;
                    let issue = plan.issue(*action);
                    let text = format!(
                        "{} {name:<8} {}",
                        if selected { "→" } else { " " },
                        if issue.is_some() {
                            "Unavailable"
                        } else {
                            detail
                        }
                    );
                    let style = if selected {
                        inverse()
                    } else {
                        Style::new().fg(if issue.is_some() { MUTE } else { BODY })
                    };
                    lines.push(Line::from(text).style(style));
                }
                lines.push(Line::default());
                if let Some(issue) = plan.issue(actions[a.choice].0) {
                    lines.push(Line::from(issue.to_owned()).fg(MUTE));
                } else if a.choice == 2 {
                    lines.push(
                        Line::from(format!(
                            "{} new entries · Destination branch stays active.",
                            plan.added
                        ))
                        .fg(MUTE),
                    );
                }
                let offset = (4 + a.choice).saturating_sub(area.height as usize);
                f.render_widget(Paragraph::new(lines).scroll((offset as u16, 0)), area);
            }
            String::new()
        }
        Dir => {
            if a.dir.as_os_str().is_empty() {
                "Choose a folder for your daily journals.".into()
            } else {
                format!(
                    "Current folder · {}",
                    fit_path(
                        &crate::folder::display(&a.dir),
                        (area.width as usize).saturating_sub(17)
                    )
                )
            }
        }
        Purge => {
            let item = &a.trash[a.selected];
            let entry = &item.data["entry"];
            let ts = strval(&entry["ts"]).get(11..16).unwrap_or("");
            format!(
                "This entry and its edit history cannot be restored.\n\n{}  {ts}\n{}",
                item.day(),
                strval(&entry["text"]).trim()
            )
        }
        Delete => format!(
            "Move to /trash for 30 days, including edit history?\n{}",
            strval(&a.target["text"])
        ),
        Label => strval(&a.target["text"]).into(),
        ListInfo => {
            let item = &a.lists.items()[a.selected];
            if area.width < 16 {
                format!("{}\n{}", item.date(), item.time)
            } else {
                format!("Date  {}\nTime  {}", item.date(), item.time)
            }
        }
        ListRemove => format!(
            "The journal entry stays unchanged.\n{}",
            list_body(&a.lists.items()[a.selected].text, &a.lists.tag)
        ),
        ListEdit => {
            let (rows, cursor) = editor_rows(
                a.list_editor.lines(),
                a.list_editor.cursor(),
                area.width as usize - 1,
            );
            let skip = (cursor.0 + 1).saturating_sub(area.height as usize);
            for (i, row) in rows
                .into_iter()
                .skip(skip)
                .take(area.height as usize)
                .enumerate()
            {
                line(f, area.x, area.y + i as u16, area.width, row.fg(BODY));
            }
            f.set_cursor_position((area.x + cursor.1 as u16, area.y + (cursor.0 - skip) as u16));
            String::new()
        }
        Help => {
            let lines = help_rows(a.dev, area.width);
            let offset = a
                .selected
                .min(lines.len().saturating_sub(area.height as usize));
            if lines.len() > area.height as usize {
                footer = "↑/↓ scroll | Esc close".into()
            }
            f.render_widget(Paragraph::new(lines).scroll((offset as u16, 0)), area);
            String::new()
        }
        _ => {
            let mut size = area.height as usize;
            let count = numbers.last().copied().unwrap_or(0);
            let max_info = format!("Showing {count}-{count} of {count}");
            let split =
                size > 1 && rows.len() > size && help.width() + max_info.width() + 5 > w as usize;
            if split {
                size -= 1
            }
            // Center the whole selected entry, or show its start if taller than the popup.
            let above = if a.mode == TagList {
                let height = numbers
                    .iter()
                    .skip(selected)
                    .take_while(|&&n| n == a.selected + 1)
                    .count();
                size.saturating_sub(height) / 2
            } else {
                size / 2
            };
            let start = selected
                .saturating_sub(above)
                .min(rows.len().saturating_sub(size));
            if rows.len() > size && size > 0 {
                let info = format!(
                    "Showing {}-{} of {}",
                    numbers[start],
                    numbers[start + size - 1],
                    numbers.last().unwrap()
                );
                let space = (w as usize - 3).saturating_sub(help.width() + info.width());
                if split {
                    status = Some(info)
                } else if space >= 2 {
                    footer = format!("{help}{}{info}", " ".repeat(space))
                } else {
                    footer = format!("{info}  |  {help}")
                }
            }
            for (i, mut row) in rows.into_iter().enumerate().skip(start).take(size) {
                let pos = Rect::new(area.x, area.y + (i - start) as u16, area.width, 1);
                if i == selected || (a.mode == TagList && numbers[i] == a.selected + 1) {
                    for span in &mut row.spans {
                        span.style = inverse()
                    }
                    f.render_widget(Paragraph::new(row).style(inverse()), pos)
                } else {
                    f.render_widget(row, pos)
                }
            }
            if numbers.is_empty() {
                match a.mode {
                    Trash => "No deleted entries in the last 30 days.",
                    Lists if a.lists.groups.is_empty() => {
                        "Write an entry with #todo to start a list."
                    }
                    Lists => "No matching hashtags.",
                    TagList if a.lists.removed => "List trash is empty.",
                    TagList if a.lists.groups.contains_key(&a.lists.tag) => {
                        "Press t to open list trash."
                    }
                    TagList => "No entries with this hashtag.",
                    Archive => "No matching journals found.",
                    _ if a.day.entries.is_empty() => "No entries in this journal yet.",
                    _ => "No entries match your filter.",
                }
                .into()
            } else {
                String::new()
            }
        }
    };
    if !body.is_empty() {
        let p = Paragraph::new(body).wrap(Wrap { trim: false }).fg(BODY);
        f.render_widget(p, area)
    }
    if !a.notice.is_empty() {
        footer = a.notice.clone()
    }
    let divider = y + h - 3 - u16::from(status.is_some());
    if let Some(info) = status {
        f.render_widget(
            Paragraph::new(format!(" {info}")).style(bar),
            Rect::new(x + 1, divider + 1, w - 2, 1),
        )
    }
    line(
        f,
        x,
        divider,
        w,
        format!("├{}┤", "─".repeat(w as usize - 2)).fg(PAPER),
    );
    f.render_widget(
        Paragraph::new(format!(" {footer}")).style(bar),
        Rect::new(x + 1, y + h - 2, w - 2, 1),
    )
}

#[test]
fn paths_fit_terminal_columns() {
    let path = "iCloud Drive/An extremely long folder/旅日記";
    assert_eq!(fit_path(path, 8), "…/旅日記");
    for w in 0..80 {
        assert!(fit_path(path, w).width() <= w);
    }
}
