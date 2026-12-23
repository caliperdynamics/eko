use crate::{
    store::*,
    ui::{App, Mode::*},
};
use ratatui::style::Styled;
use ratatui::{
    prelude::*,
    widgets::{Block, Clear, Paragraph, Wrap},
};
use std::collections::{HashMap, HashSet};
use unicode_width::UnicodeWidthStr;
const fn gray(n: u8) -> Color {
    Color::Rgb(n, n, n)
}
const PAPER: Color = gray(244);
const MUTE: Color = gray(138);
const BODY: Color = gray(228);
const BAR: Color = gray(74);
const FIELD: Color = gray(0);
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
fn logo() -> Vec<Row> {
    let word = [
        "###..#..#...##.",
        "#....#.#...#..#",
        "###..##....#..#",
        "#....#.#...#..#",
        "###..#..#...##.",
    ];
    let pixel = |x: usize, y: usize| {
        if y >= 25 {
            return if y >= 29 && (5..20).contains(&x) && word[y - 29].as_bytes()[x - 5] == b'#' {
                gray(189)
            } else {
                FIELD
            };
        }
        let dx = x.abs_diff(12);
        let dy = y.abs_diff(12);
        let r = dx * dx + dy * dy;
        if r <= 16 {
            gray(189)
        } else if r <= 72 && (dx + dy).is_multiple_of(2) {
            MUTE
        } else if r <= 158 && dx.is_multiple_of(2) && dy.is_multiple_of(2) {
            BAR
        } else {
            FIELD
        }
    };
    (0..34)
        .step_by(2)
        .map(|y| {
            Line::from(
                (0..25)
                    .map(|x| "▀".fg(pixel(x, y)).bg(pixel(x, y + 1)))
                    .collect::<Vec<_>>(),
            )
            .centered()
        })
        .collect()
}
fn prose(text: &str, width: usize) -> Vec<Row> {
    let mut out = vec![];
    for raw in text.lines() {
        let mut row = Line::default();
        for token in raw.split_inclusive(char::is_whitespace) {
            let style = if ["#", "http://", "https://"]
                .iter()
                .any(|p| token.starts_with(*p))
            {
                Style::new().fg(gray(189)).underlined()
            } else {
                Style::new().fg(BODY)
            };
            if row.width() + token.trim_end().width() > width && row.width() > 0 {
                out.push(row);
                row = Line::default()
            }
            let mut chunk = String::new();
            let mut used = row.width();
            for c in token.chars() {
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
    let weekday = date(&day.date).unwrap().format("%a");
    left.push(format!("· {} ({weekday}) ", day.date).fg(BODY));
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
        line(f, 0, 0, w, Line::from(right).right_aligned().fg(MUTE))
    }
    line(f, 0, 1, w, "─".repeat(w as usize).fg(gray(58)));
    let height = bottom.saturating_sub(3) as usize;
    if active.is_empty() {
        let mut rows = if height >= 20 {
            logo()
        } else {
            vec!["EKO".fg(PAPER).into()]
        };
        rows.push(
            format!(
                "eko v{} · {} · {}",
                env!("CARGO_PKG_VERSION"),
                day.date,
                a.dir.display()
            )
            .fg(MUTE)
            .into(),
        );
        rows.push("Write below and press Enter to log.".fg(MUTE).into());
        let y = 3 + height.saturating_sub(rows.len()) / 2;
        for (i, l) in rows.into_iter().enumerate() {
            if i + y < bottom as usize {
                line(f, 0, (i + y) as u16, w, l.centered())
            }
        }
        return;
    }
    let mut rows = vec![];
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
fn editor(f: &mut Frame, a: &App) -> u16 {
    let Rect {
        width: w,
        height: h,
        ..
    } = f.area();
    let past = a.past() && a.edit.is_null();
    let options = a.options();
    let menu = options.len().min(5).min((h - 8) as usize) as u16;
    let cap = (h - menu - 7).clamp(1, 12);
    let width = (w - 8) as usize;
    let mut rows = vec![];
    let (cy, cx) = a.editor.cursor();
    let mut cursor = (0, 0);
    for (i, s) in a.editor.lines().iter().enumerate() {
        let mut row = String::new();
        for (j, c) in s.chars().enumerate() {
            let n = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            if row.width() + n > width {
                rows.push(std::mem::take(&mut row))
            }
            if (i, j) == (cy, cx) {
                cursor = (rows.len(), row.width())
            }
            row.push(c)
        }
        if i == cy && cx == s.chars().count() {
            cursor = (rows.len(), row.width())
        }
        rows.push(row)
    }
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
        format!(" REVISING {} ", &strval(&a.edit["ts"])[11..16]).set_style(inverse())
    } else {
        format!(" {} ", &stamp()[11..16]).fg(PAPER)
    };
    f.render_widget(
        Block::bordered()
            .border_style(Style::new().fg(border))
            .title(Line::from(vec!["─".fg(border), title])),
        Rect::new(0, top, w, visible + 4),
    );
    let skip = (cursor.0 + 1).saturating_sub(visible as usize);
    for (i, s) in rows
        .into_iter()
        .skip(skip)
        .take(visible as usize)
        .enumerate()
    {
        let prefix = if i + skip == 0 { "> " } else { "  " };
        line(
            f,
            3,
            top + 2 + i as u16,
            w - 6,
            format!("{prefix}{s}").fg(if past { MUTE } else { BODY }),
        )
    }
    if a.mode == Write {
        f.set_cursor_position((5 + cursor.1 as u16, top + 2 + (cursor.0 - skip) as u16))
    }
    let start = (a.choice + 1).saturating_sub(menu as usize);
    for (i, cmd) in options.iter().enumerate().skip(start).take(menu as usize) {
        let style = if i == a.choice {
            inverse()
        } else {
            Style::new().fg(MUTE)
        };
        f.render_widget(
            Paragraph::new(format!("  /{cmd}")).style(style),
            Rect::new(0, h - menu - 1 + (i - start) as u16, w, 1),
        )
    }
    let hint = if !a.notice.is_empty() {
        a.notice.clone()
    } else if !a.day.issues.is_empty() {
        format!("{} journal issues · run eko doctor", a.day.issues.len())
    } else {
        "Shift+Enter: newline | /help: commands | /quit: quit".into()
    };
    let path = match std::env::var_os("HOME").and_then(|p| a.dir.strip_prefix(p).ok()) {
        Some(rel) => format!("~/{} ", rel.display()),
        None => format!("{} ", a.dir.display()),
    };
    if hint.width() + path.width() + 4 < w as usize {
        line(f, 0, h - 1, w, Line::from(path).fg(MUTE).right_aligned())
    }
    line(
        f,
        0,
        h - 1,
        w,
        format!(" {hint}").fg(if a.notice.is_empty() { MUTE } else { PAPER }),
    );
    top
}
pub fn draw(f: &mut Frame, a: &mut App) {
    let area = f.area();
    f.render_widget(Block::new().bg(FIELD).fg(BODY), area);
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
                if let Color::Rgb(v, ..) = *color {
                    *color = gray(((v as u16 * 58 + 122) / 244) as u8)
                }
            }
        }
        overlay(f, a)
    }
}
fn overlay(f: &mut Frame, a: &App) {
    let screen = f.area();
    let w = screen.width.saturating_sub(2).min(102);
    let h = screen.height.saturating_sub(2).min(match a.mode {
        Tutorial(_) => 27,
        Dir | Label | Delete => 10,
        Help => 21,
        _ => 36,
    });
    let x = (screen.width - w) / 2;
    let y = (screen.height - h) / 2;
    let rect = Rect::new(x, y, w, h);
    f.render_widget(Clear, rect);
    f.render_widget(Block::bordered().fg(PAPER).bg(FIELD), rect);
    let (title, help) = match a.mode {
        Tutorial(_) => ("EKO", "Enter continue  ·  Esc skip"),
        Dir => ("JOURNAL DIRECTORY", "Enter confirm  ·  Esc cancel"),
        Delete => ("DELETE ENTRY", "Enter delete  ·  Esc cancel"),
        Label => ("LABEL", "Enter save  ·  Esc cancel"),
        Archive => ("ARCHIVE", "↑↓ move  ·  Enter open  ·  Esc close"),
        Help => ("EKO  ·  HELP", "Esc close"),
        _ if a.past() => (
            "TREE  ·  READ ONLY",
            "Enter view  ·  / filter  ·  Esc close",
        ),
        _ => (
            "TREE",
            "Enter switch  ·  e edit  ·  l label  ·  d delete  ·  / filter  ·  Esc close",
        ),
    };
    let bar = Style::new().bg(BAR).fg(PAPER);
    f.render_widget(
        Paragraph::new(format!(" {title}")).style(bar),
        Rect::new(x + 1, y + 1, w - 2, 1),
    );
    let mut footer = help.to_string();
    let mut area = Rect::new(x + 2, y + 3, w - 4, h - 6);
    let prompt = match a.mode {
        Dir => "dir> ",
        Label => "label> ",
        Archive | Filter => "filter> ",
        Tutorial(2) => "> ",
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
    let body = match a.mode {
        Tutorial(step) => {
            if area.height >= 20 {
                for (i, l) in logo().into_iter().enumerate() {
                    line(f, area.x, area.y + i as u16, area.width, l)
                }
                area.y += 18;
                area.height -= 18
            } else if area.height >= 5 {
                line(f, area.x, area.y, area.width, Line::from("EKO").centered());
                area.y += 2;
                area.height -= 2
            }
            match step {
                0 => "Eko is an interstitial journal.\nEvery entry is stamped with the time you wrote it, so a day stays a sequence of moments.".into(),
                1 => "Those entries live in daily files, in a folder you choose.\nYou can move it later.".into(),
                2 => "Write a line and press Enter. This practice entry will not be saved.".into(),
                _ => format!("{}\nYour practice entry was not saved.",a.practice),
            }
        }
        Dir => {
            if a.dir.as_os_str().is_empty() {
                "Choose a folder for your daily journals.".into()
            } else {
                format!(
                    "Move daily journals from {} to another folder.",
                    a.dir.display()
                )
            }
        }
        Delete => format!(
            "Delete this entry and its history?\n{}",
            strval(&a.target["text"])
        ),
        Label => strval(&a.target["text"]).into(),
        Help => format!(
            "eko v{}\n{}",
            env!("CARGO_PKG_VERSION"),
            include_str!("help.txt")
                .split("In-TUI commands:\n")
                .nth(1)
                .unwrap()
                .lines()
                .filter(|l| a.dev || !l.contains("dev mode only"))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        _ => {
            let mut rows = vec![];
            let mut sel = 0;
            let mut entry_numbers = vec![];
            if a.mode == Archive {
                for (i, (d, s)) in a.archive_rows().iter().enumerate() {
                    if a.selected == i {
                        sel = rows.len()
                    }
                    rows.push((format!("{d}   {s}"), BODY))
                }
            } else {
                let active: HashSet<_> = a.day.active().into_iter().collect();
                for (idx, (i, prefix)) in a.tree_rows().into_iter().enumerate() {
                    let e = &a.day.entries[i];
                    let label = a.day.label(i);
                    let fork = idx > 0 && a.filter.is_empty() && prefix.ends_with("─ ");
                    if fork {
                        let caption = a.day.caption(i);
                        let rule = "─".repeat(w as usize);
                        let text = if caption.is_empty() {
                            rule
                        } else {
                            format!("── {caption} {rule}")
                        };
                        rows.push((text, MUTE))
                    }
                    entry_numbers.resize(rows.len() + 1, idx + 1);
                    if idx == a.selected {
                        sel = rows.len()
                    }
                    let suffix = if label.is_empty() || fork {
                        String::new()
                    } else {
                        format!(" [{label}]")
                    };
                    let mark = if e["id"] == a.day.leaf { "●" } else { " " };
                    rows.push((
                        format!(
                            "{prefix}{mark} {}{suffix}  {}",
                            &strval(&e["ts"])[11..16],
                            strval(&e["text"]).replace('\n', " ")
                        ),
                        if active.contains(&i) { PAPER } else { MUTE },
                    ))
                }
            }
            let size = area.height as usize;
            let start = sel
                .saturating_sub(size / 2)
                .min(rows.len().saturating_sub(size));
            if rows.len() > size {
                let number = |j: usize| entry_numbers.get(j).copied().unwrap_or(j + 1);
                footer = format!(
                    "Showing {}-{} of {}  ·  {help}",
                    number(start),
                    number(start + size - 1),
                    number(rows.len() - 1)
                )
            }
            for (i, (s, c)) in rows.iter().enumerate().skip(start).take(size) {
                f.render_widget(
                    Paragraph::new(s.as_str()).style(if i == sel {
                        inverse()
                    } else {
                        Style::new().fg(*c)
                    }),
                    Rect::new(area.x, area.y + (i - start) as u16, area.width, 1),
                )
            }
            if rows.is_empty() {
                "No entries".into()
            } else {
                String::new()
            }
        }
    };
    if !body.is_empty() {
        let p = Paragraph::new(body).wrap(Wrap { trim: false }).fg(BODY);
        f.render_widget(
            if matches!(a.mode, Tutorial(_)) {
                p.centered()
            } else {
                p
            },
            area,
        )
    }
    if !a.notice.is_empty() {
        footer = a.notice.clone()
    }
    line(
        f,
        x,
        y + h - 3,
        w,
        format!("├{}┤", "─".repeat(w as usize - 2)).fg(PAPER),
    );
    f.render_widget(
        Paragraph::new(format!(" {footer}")).style(bar),
        Rect::new(x + 1, y + h - 2, w - 2, 1),
    )
}
