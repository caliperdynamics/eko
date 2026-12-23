use crate::{
    store::*,
    ui::{App, Command, Mode::*},
};
use ratatui::style::Styled;
use ratatui::{
    prelude::*,
    widgets::{Block, Clear, Paragraph, Wrap},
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
pub type Cache = HashMap<String, (String, String, String, usize, Vec<Row>)>;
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
    let mut out = vec![];
    for raw in text.lines() {
        let mut row = Line::default();
        for token in raw.split_inclusive(char::is_whitespace) {
            // Keep brackets, punctuation and following spaces in the body ink.
            static INLINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
                regex::Regex::new(r"(?:^|\()(#[a-zA-Z0-9][a-zA-Z0-9/_-]*|https?://[^\s]+)").unwrap()
            });
            let highlight = INLINE.captures(token).and_then(|c| c.get(1)).map(|m| {
                let end = m
                    .as_str()
                    .trim_end_matches(['.', ',', ';', ')', ']', '!', '?'])
                    .len();
                m.start()..m.start() + end
            });
            if row.width() + token.trim_end().width() > width && row.width() > 0 {
                out.push(row);
                row = Line::default()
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
                    out.push(row);
                    row = Line::default();
                    used = 0
                }
                chunk.push(c);
                used += n
            }
            row.push_span(Span::styled(chunk, style))
        }
        out.push(row)
    }
    out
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
        let available = height.saturating_sub(intro.len());
        for (i, l) in intro.into_iter().take(height).enumerate() {
            line(f, x, 3 + i as u16, width, l)
        }
        let top = bottom.saturating_sub(available as u16);
        if a.past() {
            f.render_widget(Paragraph::new("No entries on this branch. Press /tree to inspect branches or /today to return.").fg(MUTE).wrap(Wrap{trim:true}),Rect::new(x,top,width,available as u16));
            return;
        }
        let mut rows = if available >= 7 && width >= 12 {
            logo(7)
        } else {
            vec!["EKO".fg(PAPER).bold().into()]
        };
        let meta = format!("v{} · {}", env!("CARGO_PKG_VERSION"), day_label(&day.date));
        let path = crate::folder::display(&a.dir);
        let limit = width as usize;
        if available >= 5 {
            rows.push(Line::default())
        }
        if meta.width() + 3 + path.width() <= limit {
            rows.push(format!("{meta} · {path}").fg(MUTE).into());
        } else {
            if meta.width() <= limit && available > rows.len() + 3 {
                rows.push(meta.fg(MUTE).into());
            }
            rows.push(fit_path(&path, limit).fg(MUTE).into());
        }
        if available >= 5 {
            rows.push(Line::default())
        }
        let hint = match limit {
            34.. => "Write below and press Enter to log.",
            18.. => "Press Enter to log",
            _ => "Enter to log",
        };
        if hint.width() <= limit {
            rows.push(hint.fg(BAR).into());
        }
        let y = top as usize + available.saturating_sub(rows.len()) / 2;
        for (i, l) in rows.into_iter().enumerate() {
            if i + y < bottom as usize {
                line(f, 0, (i + y) as u16, w, l.centered())
            }
        }
        return;
    }
    let mut rows: Vec<_> = intro.iter().collect();
    for &i in &active {
        let e = &day.entries[i];
        let key = strval(&e["id"]);
        let text = strval(&e["text"]);
        let edited = strval(&e["editedAt"]);
        let label = day.label(i);
        if !a.cache.get(key).is_some_and(|(l, t, ed, n, _)| {
            l == label && t == text && ed == edited && *n == width as usize
        }) {
            let mut stamp = vec![strval(&e["ts"])[11..16].to_string().fg(MUTE)];
            if !label.is_empty() {
                stamp.push(format!("  [{label}]").fg(PAPER))
            }
            if !edited.is_empty() || e.get("revises").is_some() || e.get("history").is_some() {
                stamp.push("  ✎".fg(MUTE))
            }
            let mut lines = vec![Line::from(stamp)];
            lines.extend(prose(text, width as usize));
            lines.push(Line::default());
            a.cache.insert(
                key.into(),
                (
                    label.into(),
                    text.into(),
                    edited.into(),
                    width as usize,
                    lines,
                ),
            );
        }
    }
    for i in active {
        rows.extend(&a.cache[strval(&day.entries[i]["id"])].4)
    }
    a.scroll = a.scroll.min(rows.len().saturating_sub(height));
    let start = rows.len().saturating_sub(height + a.scroll);
    for (j, row) in rows.into_iter().skip(start).take(height).enumerate() {
        line(f, x, 3 + j as u16, width, (*row).clone())
    }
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
        format!(" {} ", &stamp()[11..16]).fg(PAPER).bold()
    };
    f.render_widget(
        Block::bordered()
            .border_style(Style::new().fg(border))
            .title(Line::from(vec!["─".fg(border), title])),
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
    if hint.width() + path.width() + 4 < w as usize {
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
    // Include empty rows and gutters, even while resizing.
    f.buffer_mut()
        .set_style(area, Style::new().fg(BODY).bg(FIELD));
    if area.width < 16 || area.height < 9 {
        return;
    }
    if !a.day.date.is_empty() {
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
        ("/help", "Show this menu"),
        ("/tree", "Branches, edit, label, delete (Ctrl+T)"),
        ("/open", "Open a journal by date (Ctrl+O)"),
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
        let mark = if e["id"] == a.day.leaf {
            "●"
        } else if on {
            "•"
        } else {
            "◦"
        };
        let text = strval(&e["text"]);
        let snippet = text.lines().next().unwrap_or("").trim();
        let mut row = Line::from(vec![
            prefix.fg(MUTE),
            mark.fg(if on { PAPER } else { MUTE }),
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

fn dialogue(f: &mut Frame, a: &App, step: u8) {
    let screen = f.area();
    let w = screen.width.min(54);
    let pad = if w < 34 { 1 } else { 3 };
    let width = w - 2 * pad;
    let tiny = width < 28;
    // Reserve two extra lines for wrapping in narrower windows.
    let body_rows = if width >= 42 { 4 } else { 6 };
    let h = screen.height.min(body_rows + 8);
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

    let full_mark = h >= body_rows + 6;
    let header = if full_mark { y + 2 } else { y };
    if full_mark {
        for (i, row) in logo(a.speech_frame).into_iter().enumerate() {
            line(f, tx, y + 1 + i as u16, width, row);
        }
    } else {
        line(f, tx, header, 5, " EKO ".fg(PAPER).bold());
    }
    if width >= 21 {
        let progress = ["◆ ◇ ◇", "◇ ◆ ◇", "◇ ◇ ◆"][step as usize];
        line(f, tx + width - 5, header, 5, progress.fg(LINK));
    }
    let message = match (step, tiny) {
        (0, false) => {
            "Hi, I'm Eko. Let's log a moment.\n\nType a thought and press Enter.\nI'll add the time."
        }
        (1, false) => "What are you doing right now?\nThis is practice. I won't save it.",
        (_, false) => {
            "I'll save each day in its own file.\nUse / for commands or /open for past days."
        }
        (0, true) => "I'm Eko. Write a thought. Press Enter. I'll add the time.",
        (1, true) => "Try a line. I won't save it.",
        (_, true) => "/ for commands\n/open for past days",
    };
    let start = if full_mark {
        (y + 5).min(footer - body_rows)
    } else {
        y + 1
    };
    let end = (start + body_rows).min(footer) - u16::from(step == 1);
    let mut body = Rect::new(tx, start, width, end - start);
    if step == 2 {
        line(f, tx, body.y, width, a.practice.clone().fg(PAPER));
        let gap = if body.height >= 4 { 2 } else { 1 };
        body.y += gap;
        body.height -= gap;
    }
    f.render_widget(
        Paragraph::new(message).fg(BODY).wrap(Wrap { trim: true }),
        body,
    );
    if step == 1 {
        line(f, tx, end, 2, "> ".fg(PAPER));
        f.render_widget(&a.input, Rect::new(tx + 2, end, width - 2, 1));
    }
    let next = match step {
        0 => "Next",
        1 => "Try it",
        _ if a.dir.as_os_str().is_empty() => "Choose folder",
        _ => "Write",
    };
    let action = if tiny {
        "Enter ▸".to_owned()
    } else {
        format!("Enter  {next} ▸")
    };
    let hint = if width < 33 { "Esc" } else { "Esc  Skip" };
    if a.notice.is_empty() {
        line(f, tx, footer, width, hint.fg(MUTE));
        line(
            f,
            tx,
            footer,
            width,
            Line::from(action).fg(PAPER).right_aligned(),
        );
    } else {
        line(f, tx, footer, width, a.notice.clone().fg(PAPER));
    }
}

fn overlay(f: &mut Frame, a: &App) {
    let screen = f.area();
    let w = screen.width.min(102);
    let listing = matches!(a.mode, Tree | Archive | Filter | Trash | Browse);
    let filtered =
        matches!(a.mode, Archive | Filter | Browse) || a.mode == Tree && !a.filter.is_empty();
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
        Archive => ("ARCHIVE", "↑/↓ select | Enter open day | Esc cancel"),
        Help => ("HELP", "Esc close"),
        Filter => ("TREE", "Type to filter | Enter browse | Esc clear"),
        Tree if a.past() => ("TREE", "Enter view | / filter | Esc close | read-only"),
        _ => (
            "TREE",
            "Enter switch | e edit | l label | d delete | / filter | Esc close",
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
    if listing || a.mode == Help {
        area.y -= 1;
        area.height += 1
    }
    let prompt = match a.mode {
        Dir => "to> ",
        Label => "label> ",
        Archive | Filter => "filter> ",
        _ => "",
    };
    if !prompt.is_empty() {
        let pos = if matches!(a.mode, Archive | Filter) {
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
            let start = selected
                .saturating_sub(size / 2)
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
                if i == selected {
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
