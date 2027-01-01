use crate::lists::Change;
use crate::recovery::{Deleted, Draft, Shared};
use crate::tutorial::{Page, Speech};
use crate::{config::*, store::*, view};
use anyhow::{Context, Result, ensure};
use crossterm::{
    event::{
        self, Event,
        KeyCode::{Backspace, Char, Down, Enter, Esc, Left, PageDown, PageUp, Right, Tab, Up},
        KeyEvent, KeyEventKind, KeyModifiers as M, MouseButton, MouseEvent, MouseEventKind,
    },
    execute, queue, terminal,
};
use eko_core::transfer::{Action, Plan};
use ratatui::{Terminal, backend::CrosstermBackend};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{self, IsTerminal},
    path::PathBuf,
    time::{Duration, Instant},
};
use tui_textarea::CursorMove;
use tui_textarea::TextArea;

#[derive(PartialEq, Clone, Copy)]
pub enum Mode {
    Write,
    Tutorial(Page),
    Dir,
    Browse,
    Review,
    Help,
    Archive,
    Lists,
    TagList,
    ListInfo,
    ListEdit,
    ListRemove,
    Trash,
    Purge,
    Tree,
    Filter,
    Label,
    Delete,
}
use Mode::*;
pub type Command = (&'static str, &'static str);
const COMMANDS: [Command; 13] = [
    (
        "tree",
        "Navigate, branch, edit, or label entries in this day",
    ),
    ("open", "Open a journal by date"),
    ("lists", "Browse hashtags or open /lists:todo"),
    ("prev", "Jump to the linked previous journal (or prior day)"),
    ("next", "Jump to the next newer journal"),
    ("today", "Return to today's journal"),
    (
        "change-directory",
        "Browse folders to switch, move, or merge",
    ),
    ("recover", "Recover an unfinished edit or older draft"),
    ("trash", "Restore or permanently delete entries"),
    ("help", "Show commands and the current version"),
    ("tutorial", "Replay the first-run tutorial (dev only)"),
    ("reload", "Reload eko in-place with latest build (dev only)"),
    ("quit", "Exit eko"),
];
pub struct App {
    pub dir: PathBuf,
    pub day: Day,
    pub current: String,
    pub dev: bool,
    pub mode: Mode,
    carried: Option<String>,
    command_mode: bool,
    recovery: Draft,
    shared: V,
    pending: Option<fs::File>,
    retry_until: Option<Instant>,
    pub lists: crate::lists::Lists,
    pub list_editor: TextArea<'static>,
    pub trash: Vec<Deleted>,
    pub editor: TextArea<'static>,
    pub input: TextArea<'static>,
    pub edit: V,
    pub target: V,
    pub selected: usize,
    pub choice: usize,
    pub plan: Option<Plan>,
    pub browser: crate::folder::Browser,
    pub scroll: usize,
    pub selection: Option<(view::SourcePos, view::SourcePos)>,
    pub feed: Option<view::FeedLayout>,
    selecting: bool,
    pub archive: Vec<(String, String)>,
    pub filter: String,
    pub notice: String,
    pub speech: Speech,
    pub compact_dialogue: bool,
    guided_browser: bool,
    pub quit: bool,
    pub reload: bool,
    history: Vec<String>,
    history_pos: usize,
    pub cache: view::Cache,
}
fn field(s: &str) -> TextArea<'static> {
    let mut x = TextArea::default();
    x.insert_str(s);
    x
}
fn fuzzy(q: &str, s: &str) -> bool {
    let s = s.to_lowercase();
    let mut chars = s.chars();
    q.to_lowercase().chars().all(|c| chars.any(|x| x == c))
}
fn boundary(body: &str, at: usize) -> usize {
    let mut at = at.min(body.len());
    while at > 0 && !body.is_char_boundary(at) {
        at -= 1;
    }
    at
}

impl App {
    fn new(dev: bool) -> Result<Self> {
        let mut a = App {
            dir: PathBuf::new(),
            day: Day::default(),
            current: today(),
            dev,
            mode: Tutorial(Page::Hello),
            carried: None,
            command_mode: false,
            recovery: Draft::default(),
            shared: V::Null,
            pending: None,
            retry_until: None,
            lists: Default::default(),
            list_editor: field(""),
            trash: vec![],
            editor: field(""),
            input: field(""),
            edit: V::Null,
            target: V::Null,
            selected: 0,
            choice: 0,
            plan: None,
            browser: Default::default(),
            scroll: 0,
            selection: None,
            feed: None,
            selecting: false,
            archive: vec![],
            filter: String::new(),
            notice: String::new(),
            speech: Speech::default(),
            compact_dialogue: false,
            guided_browser: false,
            quit: false,
            reload: false,
            history: vec![],
            history_pos: 0,
            cache: Default::default(),
        };
        if let Some(mut dir) = configured()? {
            if let Some(dst) = crate::folder::corrected(&dir) {
                match crate::folder::reconnect(&dir, &dst) {
                    Ok(()) => {
                        dir = dst;
                        a.notice = "Reconnected to iCloud Drive".into();
                    }
                    Err(err) => a.notice = err.to_string(),
                }
            }
            fs::create_dir_all(&dir)?;
            a.dir = dir;
            a.mode = Write;
            a.open(&today())?
        }
        Ok(a)
    }
    fn snapshot(&self) -> V {
        let (row, col) = self.editor.cursor();
        json!({
            "date":if self.edit.is_null(){&self.current}else{&self.day.date},
            "text":self.draft(),"row":row,"col":col,"edit":self.edit,
            "journal":self.dir,"source":self.day.date,"createdAt":self.day.header["createdAt"]
        })
    }
    fn can_start_command(&self) -> bool {
        self.mode == Write
            && self.edit.is_null()
            && !self.command_mode
            && (self.past()
                || self.editor.lines()[self.editor.cursor().0]
                    .chars()
                    .all(|c| {
                        c.is_whitespace() || unicode_width::UnicodeWidthChar::width(c) == Some(0)
                    }))
    }
    fn sharing(&self) -> bool {
        !self.dir.as_os_str().is_empty()
            && self.mode == Write
            && !self.past()
            && self.edit.is_null()
            && !self.command_mode
            && self.carried.is_none()
    }
    fn checkpoint(&mut self, channel: &Shared) -> Result<()> {
        if self.command_mode {
            return Ok(());
        }
        let mut state = if self.draft().is_empty() {
            V::Null
        } else {
            self.snapshot()
        };
        if !state.is_null() {
            state["id"] = self.shared["id"]
                .as_str()
                .or_else(|| self.recovery.id())
                .map_or_else(|| json!(uuid::Uuid::now_v7().to_string()), |id| json!(id));
        }
        if self.shared != state {
            self.pending = channel.publish(&state)?;
            self.shared = state;
        }
        Ok(())
    }
    fn set_editor(&mut self, state: &V) {
        self.editor = field(strval(&state["text"]));
        if let (Ok(row), Ok(col)) = (
            u16::try_from(state["row"].as_u64().unwrap_or(u64::MAX)),
            u16::try_from(state["col"].as_u64().unwrap_or(u64::MAX)),
        ) {
            self.editor.move_cursor(CursorMove::Jump(row, col))
        }
    }
    fn validate_source(&self, state: &V) -> Result<()> {
        if state["journal"].as_str() != self.dir.to_str() {
            let source = Day::load(&self.dir, strval(&state["source"]))?;
            ensure!(
                source.header["createdAt"] == state["createdAt"],
                "Draft belongs to a different journal"
            );
        }
        Ok(())
    }
    fn pull(&mut self, channel: &Shared) -> Result<bool> {
        // The shared prompt is scoped to the configured journal. Other
        // terminals can remain open after a directory change.
        ensure!(
            configured()?.as_ref() == Some(&self.dir),
            "Directory changed. Reopen Eko."
        );
        let Some(mut state) = channel.read()? else {
            if !self.shared.is_null() {
                self.pending = channel.publish(&self.shared)?;
            }
            self.notice = "Damaged draft set aside · see recovery folder".into();
            return Ok(true);
        };
        if self.shared == state {
            return Ok(false);
        }
        if !state.is_null() {
            self.validate_source(&state)?;
            if self.shared["id"] != state["id"] {
                // Crash after syncing the entry but before removing the snapshot.
                self.tick(true)?;
                let d = strval(&state["date"]);
                let id = strval(&state["id"]);
                let prior = if d < self.current.as_str() {
                    Day::load(&self.dir, d).ok()
                } else {
                    None
                };
                if self.day.positions.contains_key(id)
                    || prior.as_ref().is_some_and(|p| p.positions.contains_key(id))
                {
                    channel.publish(&V::Null)?;
                    state = V::Null
                } else if let Some(day) = prior {
                    self.day = day;
                    self.current = d.into();
                    self.cache.clear();
                    self.clear_selection();
                }
            }
        }
        self.set_editor(&state);
        self.shared = state;
        self.choice = 0;
        self.history_pos = self.history.len();
        Ok(true)
    }
    fn sync_draft(&mut self) -> Result<bool> {
        if !self.sharing() {
            return Ok(false);
        }
        self.pull(&Shared::acquire()?)
    }
    fn recover(&mut self, preferred: Option<&str>) -> Result<()> {
        ensure!(
            self.draft().is_empty()
                && self.edit.is_null()
                && self.carried.is_none()
                && self.recovery.id().is_none(),
            "Save or clear your current draft first"
        );
        if self.dir.as_os_str().is_empty() {
            return Ok(());
        }
        let channel = Shared::acquire()?;
        if self.pull(&channel)? && !self.shared.is_null() {
            self.notice = "Draft recovered".into();
            self.retry_until = None;
            return Ok(());
        }
        if let Err(err) = self.load_private(preferred, &channel) {
            self.recovery = Draft::default();
            return Err(err);
        }
        Ok(())
    }
    // Unfinished edits remain private. Import older per-terminal prose
    // snapshots only when no shared writing is in progress.
    fn load_private(&mut self, preferred: Option<&str>, channel: &Shared) -> Result<()> {
        let claimed = self.recovery.claim(preferred)?;
        if std::mem::take(&mut self.recovery.quarantined) {
            self.notice = "Damaged draft set aside · see recovery folder".into();
        }
        let Some(state) = claimed else {
            return Ok(());
        };
        self.validate_source(&state)?;
        self.tick(true)?;
        let d = strval(&state["date"]);
        let original = &state["edit"];
        let mut notice = "Draft recovered";
        if !original.is_null() {
            let day = Day::load(&self.dir, d)?;
            let key = strval(&original["id"]);
            if let Some(&i) = day.positions.get(key)
                && day.entries[i] == *original
            {
                self.current = d.into();
                self.day = day;
                self.edit = original.clone();
                notice = "Unfinished edit recovered";
            } else if day.positions.get(key).is_some_and(|&i| {
                day.entries[i]["text"]
                    == without_leading_blank_lines(strval(&state["text"]).trim_end())
            }) {
                return self.recovery.save(V::Null);
            } else {
                notice = "Original changed · recovered as a new draft"
            }
        } else {
            let prior = if d < self.current.as_str() {
                Day::load(&self.dir, d).ok()
            } else {
                None
            };
            if let Some(id) = self.recovery.id()
                && (self.day.positions.contains_key(id)
                    || prior.as_ref().is_some_and(|p| p.positions.contains_key(id)))
            {
                return self.recovery.save(V::Null);
            }
            if let Some(day) = prior {
                self.day = day;
                self.current = d.into()
            }
        }
        self.set_editor(&state);
        if self.edit.is_null() {
            self.checkpoint(channel)?;
            self.recovery.save(V::Null)?;
        }
        self.notice = notice.into();
        Ok(())
    }
    pub fn past(&self) -> bool {
        self.day.date != self.current
    }
    pub fn draft(&self) -> String {
        self.editor.lines().join("\n")
    }
    pub fn options(&self) -> Vec<Command> {
        if self.mode != Write || !self.command_mode || self.editor.lines().len() != 1 {
            return vec![];
        }
        let Some(q) = self.editor.lines()[0].strip_prefix('/') else {
            return vec![];
        };
        let q = q.to_ascii_lowercase();
        let mut matches: Vec<_> = COMMANDS
            .iter()
            .copied()
            .filter(|(name, _)| self.dev || !matches!(*name, "tutorial" | "reload"))
            .filter(|(name, _)| name.starts_with(&q))
            .collect();
        if !q.is_empty() {
            matches.extend(
                [
                    ("dir", "Alias for /change-directory"),
                    ("back", "Alias for /prev"),
                    ("exit", "Alias for /quit"),
                ]
                .into_iter()
                .filter(|(alias, _)| alias.starts_with(&q)),
            );
        }
        matches.sort_by_key(|(name, _)| *name != q);
        matches
    }
    // A slash started on a blank line temporarily replaces the editor.
    // Once it becomes prose, insert the whole fragment at the latest shared
    // cursor under the same lock used by ordinary typing.
    fn share_command_text(&mut self) -> Result<()> {
        let text = self.draft();
        let channel = Shared::acquire()?;
        self.pull(&channel)?;
        self.command_mode = false;
        self.choice = 0;
        self.set_editor(&self.shared.clone());
        self.editor.insert_str(text);
        self.checkpoint(&channel)
    }
    fn clear_selection(&mut self) {
        self.selection = None;
        self.selecting = false;
    }
    fn selection_text(&self) -> Option<String> {
        let (anchor, focus) = self.selection?;
        let (lo, hi) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        if lo == hi {
            return None;
        }
        let active = self.day.active();
        let mut out = String::new();
        for line in lo.line..=hi.line {
            let Some(&entry) = active.get(line) else {
                continue;
            };
            let body = strval(&self.day.entries[entry]["text"]);
            let start = boundary(body, if line == lo.line { lo.byte } else { 0 });
            let mut end = boundary(body, if line == hi.line { hi.byte } else { body.len() });
            if end < start {
                end = start;
            }
            if line > lo.line {
                out.push('\n');
            }
            out.push_str(&body[start..end]);
        }
        if out.is_empty() { None } else { Some(out) }
    }
    fn mouse(&mut self, m: MouseEvent) -> Result<()> {
        self.notice.clear();
        match m.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = m.kind == MouseEventKind::ScrollUp;
                if self.mode != Write {
                    let code = if up { Up } else { Down };
                    return self.key(KeyEvent::new(code, M::NONE));
                }
                self.scroll = if up {
                    self.scroll.saturating_add(3)
                } else {
                    self.scroll.saturating_sub(3)
                };
            }
            MouseEventKind::Down(MouseButton::Left) if self.mode == Write => {
                let pos = self.feed.as_ref().and_then(|f| f.hit(m.column, m.row));
                self.selection = pos.map(|p| (p, p));
                self.selecting = pos.is_some();
            }
            MouseEventKind::Drag(MouseButton::Left) if self.mode == Write => {
                if self.selecting
                    && let Some((anchor, _)) = self.selection
                    && let Some(pos) = self.feed.as_ref().and_then(|f| f.hit(m.column, m.row))
                {
                    self.selection = Some((anchor, pos));
                }
            }
            MouseEventKind::Up(MouseButton::Left) if self.mode == Write => {
                if !self.selecting {
                    return Ok(());
                }
                self.selecting = false;
                if let Some((anchor, _)) = self.selection {
                    if let Some(pos) = self.feed.as_ref().and_then(|f| f.hit(m.column, m.row)) {
                        self.selection = Some((anchor, pos));
                    }
                    if let Some(text) = self.selection_text() {
                        crate::clipboard::copy(&text)?;
                        self.notice = "Copied".into();
                    } else {
                        self.selection = None;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn open(&mut self, d: &str) -> Result<()> {
        ensure!(self.edit.is_null(), "Save or cancel the edit first");
        self.day = if d == today() {
            update(&self.dir, d, Op::Open, None)?
        } else {
            Day::load(&self.dir, d)?
        };
        if d == today()
            && let Some(draft) = self.carried.take()
        {
            self.editor = field(&draft);
        }
        self.current = today();
        self.mode = Write;
        self.scroll = 0;
        self.cache.clear();
        self.clear_selection();
        Ok(())
    }
    fn command(&mut self, cmd: &str) -> Result<()> {
        let (name, arg) = cmd.split_once(' ').unwrap_or((cmd, ""));
        self.input = field("");
        self.selected = 0;
        self.filter.clear();
        match name {
            "q" | "quit" | "exit" => self.quit = true,
            "tree" => {
                self.tick(true)?;
                self.mode = Tree;
                self.selected = self
                    .tree_rows()
                    .iter()
                    .position(|(i, _)| self.day.entries[*i]["id"] == self.day.leaf)
                    .unwrap_or(0)
            }
            "recover" => {
                ensure!(!self.past(), "Return to /today to recover a draft");
                self.recover(None)?;
                if self.recovery.blocked.is_some() {
                    self.notice =
                        "Draft in use by another Eko session · retry /recover after it closes"
                            .into();
                    self.retry_until = Some(Instant::now() + Duration::from_secs(10));
                } else if self.recovery.id().is_none() && self.shared.is_null() {
                    self.notice = "No unsent draft found".into()
                }
            }
            name if name == "lists" || name.starts_with("lists:") => {
                let tag = name
                    .strip_prefix("lists:")
                    .unwrap_or("")
                    .trim_start_matches('#')
                    .to_ascii_lowercase();
                self.lists = crate::lists::Lists::load(&self.dir, &tag)?;
                self.mode = if tag.is_empty() { Lists } else { TagList };
            }
            "trash" => {
                self.trash = Deleted::list()?;
                self.mode = Trash;
            }
            "open" => {
                self.archive.clear();
                for d in days(&self.dir)?.into_iter().rev() {
                    let info = match Day::load(&self.dir, &d) {
                        Ok(day) => {
                            let p = day.active();
                            let words: usize = p
                                .iter()
                                .map(|&i| {
                                    strval(&day.entries[i]["text"]).split_whitespace().count()
                                })
                                .sum();
                            let preview = p
                                .last()
                                .map(|&i| {
                                    strval(&day.entries[i]["text"]).lines().next().unwrap_or("")
                                })
                                .unwrap_or("(empty)");
                            let branch = if day.branches() > 1 {
                                format!(" ⎇{}", day.branches())
                            } else {
                                String::new()
                            };
                            format!("{:>2}e | {words:>4}w{branch}  {preview}", p.len())
                        }
                        Err(_) => "(unreadable)".into(),
                    };
                    self.archive.push((d, info))
                }
                self.mode = Archive;
            }
            "prev" | "back" | "next" => {
                let files = days(&self.dir)?;
                let link = strval(&self.day.header["continuedFrom"]["date"]);
                let dest = if name == "next" {
                    files.iter().find(|s| *s > &self.day.date)
                } else {
                    files
                        .iter()
                        .find(|s| s.as_str() == link && *s < &self.day.date)
                        .or_else(|| files.iter().rev().find(|s| *s < &self.day.date))
                };
                self.open(dest.context("No further journal")?)?
            }
            "today" => self.open(&today())?,
            "change-directory" | "dir" if !arg.is_empty() => self.move_dir(arg)?,
            "change-directory" | "dir" if !self.dir.as_os_str().is_empty() => self.browse()?,
            "change-directory" | "dir" => {
                self.mode = Dir;
                self.input = field("~/Journal/eko")
            }
            "help" => self.mode = Help,
            "tutorial" if self.dev => self.show_page(Page::Hello),
            "reload" if self.dev => self.reload = true,
            _ => self.notice = "Unknown command · /help".into(),
        }
        Ok(())
    }
    fn browse(&mut self) -> Result<()> {
        let start =
            if self.dir.as_os_str().is_empty() || crate::folder::corrected(&self.dir).is_some() {
                expand("~")?
            } else {
                self.dir.clone()
            };
        self.browser.open(start, false)?;
        if self.browser.path == self.dir && self.browser.rows.len() > 1 {
            self.browser.cursor = 1;
        }
        self.mode = Browse;
        Ok(())
    }
    fn browse_key(&mut self, key: crossterm::event::KeyCode) -> Result<()> {
        let b = &mut self.browser;
        let last = b.rows.len().saturating_sub(1);
        let target = match key {
            Up | PageUp => {
                b.cursor = b.cursor.saturating_sub(if key == Up { 1 } else { 8 });
                return Ok(());
            }
            Down | PageDown => {
                b.cursor = (b.cursor + if key == Down { 1 } else { 8 }).min(last);
                return Ok(());
            }
            Backspace | Left => b.path.parent().unwrap_or(&b.path).to_owned(),
            Enter | Right | Char(' ') => {
                let target = b.rows[b.cursor].1.clone();
                if key == Char(' ') || b.cursor == 0 {
                    if target == self.dir {
                        self.notice = "This journal is already open".into();
                        return Ok(());
                    }
                    return self.review_folder(target);
                }
                target
            }
            Char('.') => return b.open(b.path.clone(), !b.hidden),
            Char('p') | Tab => {
                self.input = field(&format!("{}/", b.path.display()));
                self.path_prompt();
                return Ok(());
            }
            _ => return Ok(()),
        };
        b.open(target, b.hidden)
    }
    fn move_dir(&mut self, s: &str) -> Result<()> {
        self.mode = Dir;
        self.input = field(s);
        self.review_folder(crate::folder::input(s)?)
    }
    fn review_folder(&mut self, dst: PathBuf) -> Result<()> {
        if self.dir.as_os_str().is_empty() {
            let guided = self.guided_browser || self.mode == Tutorial(Page::Folder);
            migrate(None, &dst)?;
            self.browser = Default::default();
            self.dir = dst;
            self.open(&today())?;
            if guided {
                self.show_page(Page::Goodbye);
            }
            return Ok(());
        }
        self.plan = Some(Plan::preview(&self.dir, &dst)?);
        self.choice = 0;
        self.mode = Review;
        Ok(())
    }
    fn confirm_directory(&mut self) -> Result<()> {
        let plan = self.plan.as_ref().context("Choose a directory first")?;
        let action = [Action::Switch, Action::Move, Action::Merge][self.choice];
        let channel = Shared::acquire()?;
        if action != Action::Move {
            ensure!(
                self.carried.is_none()
                    && self.draft().is_empty()
                    && channel.read()? == Some(V::Null),
                "Save or clear the shared draft first"
            );
        }
        let result = if action == Action::Switch {
            plan.apply(action)
        } else {
            crate::lists::with_transfer(&self.dir, &plan.destination, || plan.apply(action))
        };
        // A move may have activated the new directory before cleanup failed.
        if result.is_err() && configured()?.as_ref() != Some(&plan.destination) {
            return result;
        }
        self.dir = plan.destination.clone();
        self.browser = Default::default();
        self.plan = None;
        self.choice = 0;
        self.history.clear();
        self.history_pos = 0;
        self.archive.clear();
        self.trash.clear();
        self.target = V::Null;
        self.mode = Write;
        self.open(&today())?;
        result?;
        self.notice = match action {
            Action::Switch => "Directory switched",
            Action::Move => "Journal moved",
            Action::Merge => "Journals merged · /tree to view branches",
        }
        .into();
        Ok(())
    }
    pub fn list_names(&self) -> impl Iterator<Item = &String> {
        let query = self.input.lines().join("");
        self.lists
            .groups
            .keys()
            .filter(move |tag| fuzzy(query.trim_start_matches('#'), tag))
    }
    pub fn archive_rows(&self) -> Vec<&(String, String)> {
        let q = self.input.lines().join("");
        self.archive
            .iter()
            .filter(|(d, s)| fuzzy(&q, &format!("{d} {s}")))
            .collect()
    }
    pub fn tree_rows(&self) -> Vec<(usize, String)> {
        // Stack frames carry the next sibling index to avoid recursive traversal.
        let mut out = vec![];
        let mut stack = vec![("", 0, String::new())];
        while let Some((id, j, pad)) = stack.pop() {
            let Some(nodes) = self.day.children.get(id) else {
                continue;
            };
            let i = nodes[j];
            let last = j + 1 == nodes.len();
            if !last {
                stack.push((id, j + 1, pad.clone()))
            }
            let (prefix, child_pad) = if nodes.len() == 1 {
                (pad.clone(), pad)
            } else if last {
                (format!("{pad}└─ "), format!("{pad}   "))
            } else {
                (format!("{pad}├─ "), format!("{pad}│  "))
            };
            let e = &self.day.entries[i];
            stack.push((strval(&e["id"]), 0, child_pad));
            if self.filter.is_empty()
                || fuzzy(
                    &self.filter,
                    &format!(
                        "{} {} {}",
                        self.day.label(i),
                        strval(&e["ts"]),
                        strval(&e["text"])
                    ),
                )
            {
                out.push((i, prefix))
            }
        }
        out
    }
    fn save(&mut self) -> Result<()> {
        self.clear_selection();
        let draft = self.draft();
        let s = draft.trim_end();
        if s.is_empty() {
            return Ok(());
        }
        let now = today();
        if !self.edit.is_null() {
            self.day = update(
                &self.dir,
                &self.day.date,
                Op::Edit(strval(&self.edit["id"]), &self.edit, s),
                None,
            )?;
            self.edit = V::Null;
            self.editor = field("");
            if self.day.date != now {
                self.open(&now)?
            }
        } else if self.command_mode {
            let cmd = s.strip_prefix('/').context("Invalid command")?;
            self.command_mode = false;
            self.editor = field("");
            self.command(cmd)?;
            self.scroll = 0;
            self.choice = 0;
            return Ok(());
        } else {
            ensure!(!self.past(), "Read only · /today to write");
            let cont = (now != self.current).then(|| {
                json!({
                    "date": self.day.date,
                    "entryId": self.day.leaf,
                    "file": format!("{}.jsonl", self.day.date)
                })
            });
            let op = match self.shared["id"].as_str() {
                Some(id) => Op::Commit(s, id),
                None => Op::Append(s),
            };
            self.day = update(&self.dir, &now, op, cont)?;
            self.current = now;
            self.history.push(s.into());
            self.history_pos = self.history.len();
        }
        self.editor = field("");
        self.scroll = 0;
        self.choice = 0;
        Ok(())
    }
    fn tick(&mut self, check_file: bool) -> Result<bool> {
        if self.day.date.is_empty() {
            return Ok(false);
        }
        let now = today();
        if now != self.current {
            if self.past() {
                self.current = now;
                return Ok(true);
            }
            if self.draft().is_empty() && self.edit.is_null() && self.mode != ListEdit {
                self.open(&now)?;
                return Ok(true);
            }
        }
        if !check_file {
            return Ok(false);
        }
        let raw = fs::read(self.dir.join(format!("{}.jsonl", self.day.date)))?;
        if raw != self.day.raw {
            let selected = self
                .tree_rows()
                .get(self.selected)
                .map(|(i, _)| self.day.entries[*i]["id"].clone());
            self.day = Day::parse(&self.day.date, raw);
            self.cache.clear();
            self.clear_selection();
            if matches!(
                self.mode,
                Trash | Purge | Lists | TagList | ListInfo | ListEdit | ListRemove
            ) {
                return Ok(true);
            }
            self.selected = self
                .tree_rows()
                .iter()
                .position(|(i, _)| Some(&self.day.entries[*i]["id"]) == selected.as_ref())
                .unwrap_or(0);
            return Ok(true);
        }
        Ok(false)
    }
    fn show_page(&mut self, page: Page) {
        self.mode = Tutorial(page);
        self.guided_browser = false;
        self.speech = Speech::default();
        self.input = if page == Page::Folder && self.dir.as_os_str().is_empty() {
            field("~/Journal/eko")
        } else {
            field("")
        };
    }

    fn path_prompt(&mut self) {
        if self.guided_browser {
            self.guided_browser = false;
            self.mode = Tutorial(Page::Folder);
            self.speech.finish();
        } else {
            self.mode = Dir;
        }
    }

    fn tutorial_key(&mut self, page: Page, k: KeyEvent, cancel: bool) -> Result<()> {
        use Page::*;
        let first_run = self.dir.as_os_str().is_empty();
        if cancel {
            self.input = field("");
            self.browser = Default::default();
            if first_run {
                self.command("dir")?;
            } else {
                self.mode = Write;
            }
            return Ok(());
        }
        if k.code == Enter && self.speech.speaking() {
            self.speech.finish();
            return Ok(());
        }
        match (page, k.code) {
            (Hello, Enter) => self.show_page(DailyFile),
            (DailyFile, Enter) => self.show_page(Preview),
            (Preview, Enter) => self.show_page(Folder),
            (Folder, Enter) if first_run => {
                self.review_folder(crate::folder::input(&self.input.lines().join(""))?)?;
            }
            (Folder, Tab) if first_run => {
                self.browse()?;
                self.guided_browser = true;
            }
            (Folder, Enter) => self.show_page(Goodbye),
            (Goodbye, Enter) => self.mode = Write,
            (Folder, _) if first_run => {
                self.speech.finish();
                self.input.input(k);
            }
            _ => {}
        }
        Ok(())
    }

    fn overlay(&mut self, k: KeyEvent) -> Result<()> {
        let ctrl = k.modifiers.contains(M::CONTROL);
        let cancel = k.code == Esc || ctrl && k.code == Char('c');
        let enter = k.code == Enter;
        let input = self.input.lines().join("");
        if let Tutorial(page) = self.mode {
            return self.tutorial_key(page, k, cancel);
        }
        if cancel {
            match self.mode {
                Review => {
                    self.plan = None;
                    self.choice = 0;
                    self.mode = if self.browser.rows.is_empty() {
                        Dir
                    } else {
                        Browse
                    };
                }
                Dir if !self.browser.rows.is_empty() => self.mode = Browse,
                Browse => {
                    self.browser = Default::default();
                    if self.guided_browser {
                        self.path_prompt();
                    } else if self.dir.as_os_str().is_empty() {
                        self.command("dir")?;
                    } else {
                        self.mode = Write
                    }
                }
                Dir if self.dir.as_os_str().is_empty() => {}
                Filter => {
                    self.mode = Tree;
                    self.filter.clear()
                }
                ListInfo => self.mode = TagList,
                ListEdit | ListRemove => {
                    self.list_editor = field("");
                    self.mode = TagList;
                }
                TagList if self.lists.removed => {
                    self.lists.removed = false;
                    self.selected = 0;
                }
                TagList if self.lists.back.is_some() => {
                    self.selected = self.lists.back.take().unwrap();
                    self.mode = Lists;
                }
                Lists | TagList => {
                    self.lists = Default::default();
                    self.mode = Write;
                }
                Purge => self.mode = Trash,
                Trash => {
                    self.trash.clear();
                    self.mode = Write
                }
                Label | Delete => self.mode = Tree,
                _ => self.mode = Write,
            }
            return Ok(());
        }
        match self.mode {
            Browse => self.browse_key(k.code)?,
            Dir => {
                if k.code == Tab {
                    if self.browser.rows.is_empty() {
                        self.browse()?
                    } else {
                        self.mode = Browse
                    }
                } else if enter {
                    self.move_dir(&input)?
                } else {
                    self.input.input(k);
                }
            }
            Review => match k.code {
                Up => self.choice = (self.choice + 2) % 3,
                Down => self.choice = (self.choice + 1) % 3,
                Enter => self.confirm_directory()?,
                _ => {}
            },
            ListEdit => {
                if enter && k.modifiers.is_empty() {
                    let text = self.list_editor.lines().join("\n");
                    self.lists
                        .change(&self.dir, self.selected, Change::Edit(text))?;
                    self.list_editor = field("");
                    self.mode = TagList;
                } else if enter || ctrl && k.code == Char('j') {
                    self.list_editor.insert_newline();
                } else {
                    self.list_editor.input(k);
                }
            }
            ListRemove => {
                if enter {
                    self.lists
                        .change(&self.dir, self.selected, Change::Remove)?;
                    self.selected = self
                        .selected
                        .min(self.lists.items().len().saturating_sub(1));
                    self.mode = TagList;
                }
            }
            ListInfo if enter || k.code == Char('i') => self.mode = TagList,
            Help => match k.code {
                Enter | Char('q') => self.mode = Write,
                Up | PageUp => self.selected = self.selected.saturating_sub(1),
                Down | PageDown => {
                    self.selected = (self.selected + 1).min(if self.dev { 23 } else { 21 })
                }
                _ => {}
            },
            Delete | Label => {
                if enter {
                    let key = strval(&self.target["id"]);
                    let op = if self.mode == Delete {
                        Op::Delete(key, &self.target)
                    } else {
                        Op::Label(key, &input)
                    };
                    self.day = update(&self.dir, &self.day.date, op, None)?;
                    if self.mode == Delete {
                        self.notice = "Moved to /trash · recoverable for 30 days".into();
                        self.cache.clear();
                    }
                    self.target = V::Null;
                    self.mode = Tree;
                    self.selected = self.selected.min(self.tree_rows().len().saturating_sub(1));
                } else if self.mode == Label {
                    self.input.input(k);
                }
            }
            Purge => match k.code {
                Char('y') if k.modifiers.is_empty() => {
                    let item = self
                        .trash
                        .get(self.selected)
                        .context("Trash entry unavailable")?;
                    let result = item.purge();
                    self.mode = Trash;
                    self.trash = Deleted::list()?;
                    self.selected = self.selected.min(self.trash.len().saturating_sub(1));
                    result?;
                    self.notice = "Permanently deleted".into();
                }
                Char('n') => self.mode = Trash,
                _ => {}
            },
            Archive | Tree | Filter | Trash | Lists | TagList => {
                let len = if self.mode == Lists {
                    self.list_names().count()
                } else if self.mode == TagList {
                    self.lists.items().len()
                } else if self.mode == Trash {
                    self.trash.len()
                } else if self.mode == Archive {
                    self.archive_rows().len()
                } else {
                    self.tree_rows().len()
                };
                let delta = match k.code {
                    Up => -1,
                    Down => 1,
                    PageUp => -8,
                    PageDown => 8,
                    Char('n') if ctrl => 1,
                    Char('p') if ctrl => -1,
                    Char('j') if self.mode == Tree => 1,
                    Char('k') if self.mode == Tree => -1,
                    _ => 0,
                };
                if delta != 0 {
                    self.selected = self
                        .selected
                        .saturating_add_signed(delta)
                        .min(len.saturating_sub(1))
                } else if self.mode == Lists {
                    if enter {
                        let tag = self.list_names().nth(self.selected).cloned();
                        if let Some(tag) = tag {
                            self.lists.tag = tag;
                            self.lists.back = Some(self.selected);
                            self.selected = 0;
                            self.mode = TagList;
                        }
                    } else {
                        self.input.input(k);
                        self.selected = 0;
                    }
                } else if self.mode == TagList {
                    if matches!(k.code, Char('t' | 'r')) && k.modifiers.is_empty() {
                        self.lists.removed = !self.lists.removed;
                        self.selected = 0;
                    } else if self.selected < len && k.modifiers.is_empty() {
                        match k.code {
                            Enter if self.lists.removed => {
                                self.lists
                                    .change(&self.dir, self.selected, Change::Restore)?;
                                self.selected = self
                                    .selected
                                    .min(self.lists.items().len().saturating_sub(1));
                            }
                            Char('i') => self.mode = ListInfo,
                            Char('e') if !self.lists.removed => {
                                self.list_editor = field(&self.lists.items()[self.selected].text);
                                self.mode = ListEdit;
                            }
                            Char('d') if !self.lists.removed => self.mode = ListRemove,
                            _ => {}
                        }
                    }
                } else if self.mode == Trash {
                    if k.code == Char('d')
                        && k.modifiers.is_empty()
                        && self.selected < self.trash.len()
                    {
                        self.mode = Purge;
                    } else if enter && let Some(item) = self.trash.get(self.selected) {
                        let restored = update(&self.dir, item.day(), Op::Restore(item), None)?;
                        self.notice = format!("Restored to {}", item.day());
                        if restored.date == self.day.date {
                            self.day = restored;
                            self.cache.clear()
                        }
                        self.trash.clear();
                        self.mode = Write;
                    }
                } else if self.mode == Archive {
                    if enter {
                        if let Some((d, _)) = self.archive_rows().get(self.selected) {
                            let date = d.clone();
                            self.open(&date)?
                        }
                    } else {
                        self.input.input(k);
                        self.selected = 0
                    }
                } else if self.mode == Filter {
                    if enter {
                        self.mode = Tree
                    } else {
                        self.input.input(k);
                        self.filter = self.input.lines().join("");
                        self.selected = 0
                    }
                } else if k.code == Char('/') {
                    self.mode = Filter;
                    self.input = field(&self.filter)
                } else if let Some((i, _)) = self.tree_rows().get(self.selected) {
                    let e = &self.day.entries[*i];
                    let key = strval(&e["id"]);
                    if k.code == Char('c') && k.modifiers.is_empty() {
                        crate::clipboard::copy(strval(&e["text"]))?;
                        self.notice = "Entry copied".into();
                    } else if enter {
                        if self.past() {
                            self.day.leaf = e["id"].clone()
                        } else {
                            self.day = update(&self.dir, &self.day.date, Op::Cursor(key), None)?
                        }
                        self.mode = Write;
                        self.scroll = 0;
                    } else if matches!(k.code, Char('l' | 'e' | 'd')) {
                        ensure!(
                            !self.past() && self.day.date == today(),
                            "Read only · /today to write"
                        );
                        self.target = e.clone();
                        match k.code {
                            Char('e') => {
                                ensure!(self.draft().is_empty(), "Save or clear your draft first");
                                self.edit = e.clone();
                                self.editor = field(strval(&e["text"]));
                                self.mode = Write
                            }
                            Char('d') => self.mode = Delete,
                            _ => {
                                self.input = field(self.day.label(*i));
                                self.mode = Label
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn key(&mut self, k: KeyEvent) -> Result<()> {
        self.clear_selection();
        self.notice.clear();
        if self.mode != Write {
            return self.overlay(k);
        }
        let ctrl = k.modifiers.contains(M::CONTROL);
        let choices = self.options();
        match k.code {
            Char('c') if ctrl => {
                self.carried = None;
                self.command_mode = false;
                self.edit = V::Null;
                self.editor = field("");
                self.notice = "Use /quit to exit eko".into();
                self.history_pos = self.history.len()
            }
            Char('r') if ctrl && self.dev => self.reload = true,
            Char('t' | 'o') if ctrl => {
                ensure!(self.edit.is_null(), "Save or cancel the edit first");
                if self.command_mode {
                    self.command_mode = false;
                    self.editor = field(&self.carried.take().unwrap_or_default());
                }
                self.command(if k.code == Char('t') { "tree" } else { "open" })?
            }
            Esc if !self.edit.is_null() => {
                self.edit = V::Null;
                self.editor = field("");
                self.notice = "Edit cancelled".into();
            }
            PageUp | PageDown if !choices.is_empty() => {
                self.choice = self
                    .choice
                    .saturating_add_signed(if k.code == PageUp { -6 } else { 6 })
                    .min(choices.len() - 1);
            }
            PageUp => self.scroll = self.scroll.saturating_add(8),
            PageDown => self.scroll = self.scroll.saturating_sub(8),
            Up | Down if !choices.is_empty() => {
                self.choice =
                    (self.choice + if k.code == Up { choices.len() - 1 } else { 1 }) % choices.len()
            }
            Tab | Enter if !choices.is_empty() && k.modifiers.is_empty() => {
                self.editor = field(&format!(
                    "/{}",
                    choices[self.choice.min(choices.len() - 1)].0
                ));
                self.choice = 0;
                if k.code == Enter {
                    self.save()?
                }
            }
            Esc if self.command_mode => {
                self.command_mode = false;
                self.editor = field(&self.carried.take().unwrap_or_default())
            }
            // Command intent comes from the keystroke, never the contents
            // of a restored, pasted, or already populated editor.
            Char('/') if self.can_start_command() => {
                if self.past() && !self.draft().is_empty() {
                    self.carried = Some(self.draft());
                }
                self.command_mode = true;
                self.choice = 0;
                self.editor = field("/");
            }
            _ if self.past() && self.edit.is_null() && !self.command_mode => {
                self.notice = "Read only · /today to write".into()
            }
            Enter if k.modifiers.is_empty() => self.save()?,
            Enter | Char('j') if k.code == Enter || ctrl => {
                self.editor.insert_newline();
            }
            Up | Down
                if self.edit.is_null()
                    && (self.draft().is_empty()
                        || self.history.get(self.history_pos) == Some(&self.draft())) =>
            {
                self.history_pos = self
                    .history_pos
                    .saturating_add_signed(if k.code == Up { -1 } else { 1 })
                    .min(self.history.len());
                self.editor = field(
                    self.history
                        .get(self.history_pos)
                        .map_or("", String::as_str),
                )
            }
            _ => {
                self.choice = 0;
                self.editor.input(k);
                if self.command_mode
                    && (self.draft().is_empty()
                        || self.past() && !self.editor.lines()[0].starts_with('/'))
                {
                    self.command_mode = false;
                    if let Some(draft) = self.carried.take() {
                        self.editor = field(&draft);
                    }
                }
            }
        }
        Ok(())
    }
    // Only follow a lock observed at launch. Never pull in an unrelated
    // draft created later, or insert text once the user has begun working.
    fn retry_recovery(&mut self) -> Result<bool> {
        let Some(deadline) = self.retry_until else {
            return Ok(false);
        };
        let Some(id) = self.recovery.blocked.take() else {
            self.retry_until = None;
            return Ok(false);
        };
        if self.mode != Write
            || !self.draft().is_empty()
            || self.carried.is_some()
            || !self.edit.is_null()
            || self.recovery.id().is_some()
        {
            self.retry_until = None;
            return Ok(false);
        }
        if Instant::now() >= deadline {
            self.retry_until = None;
            self.notice = "Draft in use by another Eko session · /recover to retry".into();
            return Ok(true);
        }
        self.recover(Some(&id))?;
        if self.recovery.blocked.is_none() {
            self.retry_until = None
        }
        Ok(self.recovery.id().is_some() || !self.shared.is_null())
    }
    fn process(&mut self, e: Event) -> Result<()> {
        let input = matches!(e,Event::Key(k) if k.kind!=KeyEventKind::Release)
            || matches!(e, Event::Paste(_));
        if !input {
            return self.event(e);
        }
        self.retry_until = None;
        // Decide against the visible line before pulling remote changes. Some
        // terminals deliver a single slash as bracketed paste.
        if (matches!(e, Event::Key(k) if k.code == Char('/'))
            || matches!(&e, Event::Paste(s) if s == "/"))
            && self.can_start_command()
        {
            return self.key(KeyEvent::new(Char('/'), M::NONE));
        }
        if self.sharing() {
            let channel = Shared::acquire()?;
            let destructive = matches!(e,Event::Key(k) if k.code==Enter && k.modifiers.is_empty() || k.code==Char('c') && k.modifiers.contains(M::CONTROL));
            let before = destructive.then(|| self.shared.clone());
            if self.pull(&channel)?
                && before.is_some_and(|old| {
                    old["id"] != self.shared["id"] || old["text"] != self.shared["text"]
                })
            {
                self.notice = "Draft changed in another session".into();
                return Ok(());
            }
            self.event(e)?;
            if self.mode == Write && !self.past() && self.edit.is_null() {
                self.checkpoint(&channel)?;
            }
            return Ok(());
        }
        let editing = !self.edit.is_null();
        self.event(e)?;
        if self.command_mode
            && self.mode == Write
            && !self.past()
            && self.options().is_empty()
            && !(self.editor.lines().len() == 1 && {
                let line = &self.editor.lines()[0];
                line.starts_with("/dir ")
                    || line.starts_with("/change-directory ")
                    || line
                        .strip_prefix("/lists:")
                        .is_some_and(|tag| !tag.contains(char::is_whitespace))
            })
        {
            return self.share_command_text();
        }
        if !self.edit.is_null() {
            self.recovery.save(self.snapshot())?;
        } else if editing {
            self.recovery.save(V::Null)?;
        }
        if self.sharing() {
            // Returning from a local command, past day or revision can leave
            // the prompt empty even if the shared snapshot hasn't changed.
            if !self.sync_draft()? && self.draft().is_empty() && !self.shared.is_null() {
                self.set_editor(&self.shared.clone());
            }
        }
        Ok(())
    }
    fn event(&mut self, e: Event) -> Result<()> {
        if matches!(e, Event::Paste(_)) {
            self.clear_selection();
        }
        match e {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.key(k)?,
            Event::Mouse(m) => self.mouse(m)?,
            Event::Paste(s) if matches!(self.mode, Tutorial(_)) => {
                match self.mode {
                    Tutorial(Page::Folder) if self.dir.as_os_str().is_empty() => {
                        self.input = field(s.trim())
                    }
                    _ => return Ok(()),
                }
                self.speech.finish();
            }
            Event::Paste(_) if self.mode == Review => {}
            Event::Paste(s) if self.mode == Lists => {
                self.input.insert_str(s.replace(['\n', '\r'], " "));
                self.selected = 0;
            }
            Event::Paste(s) if self.mode == ListEdit => {
                self.list_editor
                    .insert_str(s.replace("\r\n", "\n").replace('\r', "\n"));
            }
            Event::Paste(_) if matches!(self.mode, TagList | ListInfo | ListRemove) => {}
            Event::Paste(s) if self.mode == Browse => {
                self.input = field(s.trim());
                self.path_prompt();
            }
            Event::Paste(s) => {
                if self.mode == Write {
                    if !self.past() || !self.edit.is_null() {
                        self.editor
                            .insert_str(s.replace("\r\n", "\n").replace('\r', "\n"));
                    }
                } else {
                    self.input.insert_str(s.replace(['\n', '\r'], " "));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            terminal::EndSynchronizedUpdate,
            event::PopKeyboardEnhancementFlags,
            event::DisableBracketedPaste,
            crossterm::style::Print("\x1b[?1006l\x1b[?1002l\x1b[?1000l"),
            terminal::LeaveAlternateScreen,
            crossterm::cursor::Show
        );
        let _ = terminal::disable_raw_mode();
    }
}
// Watch the folder so an editor replacing the day by rename stays visible.
// Periodic reads also cover dropped notifications and unsupported volumes.
#[derive(Default)]
struct Watch {
    dir: PathBuf,
    watcher: Option<notify::RecommendedWatcher>,
    changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Watch {
    fn poll(&mut self, dir: &std::path::Path) -> bool {
        use notify::Watcher;
        use std::sync::atomic::Ordering;
        if self.dir != dir {
            self.dir = dir.to_owned();
            let flag = self.changed.clone();
            self.watcher =
                notify::recommended_watcher(move |_| flag.store(true, Ordering::Relaxed))
                    .and_then(|mut w| {
                        w.watch(dir, notify::RecursiveMode::NonRecursive)?;
                        Ok(w)
                    })
                    .ok();
            return true;
        }
        self.changed.swap(false, Ordering::Relaxed)
    }
}
fn interactive(app: &mut App) -> Result<()> {
    terminal::enable_raw_mode()?;
    let _guard = Restore;
    execute!(
        io::stdout(),
        terminal::EnterAlternateScreen,
        event::EnableBracketedPaste,
        // Button and drag events only: Eko handles feed selection and scrolling.
        crossterm::style::Print("\x1b[?1000h\x1b[?1002h\x1b[?1006h"),
        event::PushKeyboardEnhancementFlags(
            event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        )
    )?;
    // A popup changes the brightness of the entire journal. Batch the diff
    // even on terminals that ignore synchronized output.
    let output = io::BufWriter::with_capacity(64 * 1024, io::stdout());
    let mut term = Terminal::new(CrosstermBackend::new(output))?;
    let mut watch = Watch::default();
    let mut fallback = Instant::now();
    let mut cleanup = Instant::now();
    let mut clock = Instant::now();
    let mut minute = stamp();
    let mut dirty = true;
    let mut notice = Instant::now();
    while !app.quit && !app.reload {
        if dirty {
            queue!(term.backend_mut(), terminal::BeginSynchronizedUpdate)?;
            term.draw(|f| view::draw(f, app))?;
            execute!(term.backend_mut(), terminal::EndSynchronizedUpdate)?;
            dirty = false
        }
        let wait = if matches!(app.mode, Tutorial(_)) {
            app.speech.interval()
        } else {
            Duration::from_millis(100)
        };
        if event::poll(wait)? {
            let had_popup = app.mode != Write;
            if let Err(e) = app.process(event::read()?) {
                app.notice = e.to_string()
            }
            dirty = true;
            notice = Instant::now();
            // Show the restored journal before periodic disk maintenance.
            if had_popup && app.mode == Write {
                continue;
            }
        }
        if let Tutorial(page) = app.mode {
            dirty |= app
                .speech
                .advance(page.message(!app.dir.as_os_str().is_empty(), app.compact_dialogue));
        }
        if clock.elapsed() >= Duration::from_millis(100) {
            match app.sync_draft() {
                Ok(changed) => dirty |= changed,
                Err(e) => {
                    app.notice = format!("Draft sync failed · {e}");
                    dirty = true
                }
            }
            clock = Instant::now();
            if let Some(file) = app.pending.take()
                && let Err(e) = Shared::flush(&file)
            {
                app.notice = format!("Draft sync failed · {e}");
                app.pending = Some(file);
                dirty = true;
            }
            if let Err(e) = app.recovery.flush() {
                app.notice = format!("Draft sync failed · {e}");
                dirty = true;
            }
            if cleanup.elapsed() >= Duration::from_secs(3600) {
                cleanup = Instant::now();
                match Deleted::list() {
                    Ok(list) if matches!(app.mode, Trash | Purge) => {
                        // Don't move the selection under an imminent Enter.
                        let selected = app.trash.get(app.selected).map(Deleted::recovery_id);
                        let index = list.iter().position(|i| Some(i.recovery_id()) == selected);
                        let had_selection = selected.is_some();
                        app.trash = list;
                        if had_selection && index.is_none() {
                            app.mode = Write;
                            app.trash.clear();
                            app.notice = "Trash entry no longer available".into()
                        }
                        app.selected = index.unwrap_or(0);
                        dirty = true
                    }
                    Err(e) => {
                        app.notice = format!("Trash cleanup failed · {e}");
                        dirty = true
                    }
                    _ => {}
                }
            }
            if notice.elapsed() > Duration::from_secs(4) && !app.notice.is_empty() {
                app.notice.clear();
                dirty = true
            }
            if app.retry_until.is_some() {
                match app.retry_recovery() {
                    Ok(true) => {
                        dirty = true;
                        notice = Instant::now()
                    }
                    Ok(false) => {}
                    Err(e) => {
                        app.retry_until = None;
                        app.notice = format!("Cannot recover draft · {e}");
                        dirty = true;
                        notice = Instant::now()
                    }
                }
            }
            let now = stamp();
            dirty |= now[..16] != minute[..16];
            minute = now;
            let check_file = watch.poll(&app.dir) || fallback.elapsed() >= Duration::from_secs(2);
            if check_file {
                fallback = Instant::now()
            }
            match app.tick(check_file) {
                Ok(change) => dirty |= change,
                Err(e) => {
                    app.notice = e.to_string();
                    dirty = true
                }
            }
        }
    }
    Ok(())
}
pub fn run(dev: bool) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "Eko needs a terminal. Use eko read for non-interactive access."
    );
    if dev && std::env::var_os("EKO_RUST_RELOAD").is_none() {
        let state = tempfile::NamedTempFile::new()?;
        let exe = std::env::current_exe()?;
        loop {
            let status = std::process::Command::new(&exe)
                .arg("--dev")
                .env("EKO_RUST_RELOAD", state.path())
                .status()?;
            if status.code() != Some(75) {
                ensure!(status.success(), "Eko stopped");
                return Ok(());
            }
        }
    }
    let mut app = App::new(dev)?;
    if let Err(e) = Deleted::list() {
        app.notice = format!("Trash unavailable · {e}")
    }
    let path = std::env::var_os("EKO_RUST_RELOAD").map(PathBuf::from);
    if dev
        && let Some(ref p) = path
        && p.metadata()?.len() > 0
    {
        let state: V = serde_json::from_slice(&fs::read(p)?)?;
        if let Some(id) = state["draftId"].as_str() {
            app.recovery.claim(Some(id))?;
        }
        app.open(strval(&state["date"]))?;
        app.carried = state["carried"].as_str().map(str::to_owned);
        app.current = strval(&state["current"]).into();
        app.edit = state["edit"].clone();
        app.command_mode = state["commandMode"] == true;
        if !app.edit.is_null() || app.past() || app.command_mode {
            app.editor = field(strval(&state["draft"]));
        } else {
            app.sync_draft()?;
        }
    } else if let Err(e) = app.recover(None) {
        app.notice = format!("Cannot recover draft · {e}");
    } else if app.recovery.blocked.is_some() {
        app.retry_until = Some(Instant::now() + Duration::from_secs(10));
    }
    interactive(&mut app)?;
    if app.reload {
        let p = path.context("Missing dev state")?;
        fs::write(
            p,
            serde_json::to_vec(
                &json!({"commandMode":app.command_mode,"draftId":app.recovery.id(),"date":app.day.date,"current":app.current,"carried":app.carried,"draft":app.draft(),"edit":app.edit}),
            )?,
        )?;
        std::process::exit(75)
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use std::process::Command;

    // Child-only environment overrides keep shared test processes and the user's
    // config isolated even when cargo runs tests concurrently.
    fn isolated(name: &str, test: impl FnOnce() -> Result<()>) {
        if std::env::var("EKO_FIXTURE").as_deref() == Ok(name) {
            test().unwrap();
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let bin = t.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for name in ["pbcopy", "wl-copy", "xclip", "xsel"] {
            let helper = bin.join(name);
            fs::write(&helper, "#!/bin/sh\ncat > \"$HOME/clipboard\"\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("ui::tests::{name}")])
            .env("EKO_CONFIG_PATH", t.path().join("config.json"))
            .env("EKO_FIXTURE", name)
            .env("HOME", t.path())
            .env("PATH", path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fn setup() -> Result<App> {
        let mut a = App::new(false)?;
        assert!(a.mode == Tutorial(Page::Hello));
        a.key(KeyEvent::new(Esc, M::NONE))?;
        assert!(a.mode == Dir);
        a.key(KeyEvent::new(Enter, M::NONE))?;
        Ok(a)
    }
    #[test]
    fn independent_writers() {
        isolated("independent_writers", || {
            let a = setup()?;
            std::thread::scope(|scope| {
                for prefix in ["A", "B"] {
                    let dir = &a.dir;
                    scope.spawn(move || {
                        for i in 0..12 {
                            update(dir, &today(), Op::Append(&format!("{prefix}{i}")), None)
                                .unwrap();
                        }
                    });
                }
            });
            let day = Day::load(&a.dir, &today())?;
            assert_eq!(day.active().len(), 24);
            assert_eq!(day.branches(), 1);
            Ok(())
        })
    }
    fn write(a: &mut App, s: &str) -> Result<()> {
        a.editor = field(s);
        a.save()
    }
    fn yesterday(a: &mut App) -> Result<String> {
        write(a, "yesterday")?;
        let old = date(&today())?.pred_opt().unwrap().to_string();
        let file = a.dir.join(format!("{}.jsonl", today()));
        let mut h = a.day.header.clone();
        h["date"] = json!(old);
        fs::write(
            a.dir.join(format!("{old}.jsonl")),
            format!("{h}\n{}\n", a.day.entries[0]),
        )?;
        fs::remove_file(file)?;
        a.day = Day::load(&a.dir, &old)?;
        a.current = old.clone();
        Ok(old)
    }
    #[test]
    fn rollover_draft() {
        isolated("rollover_draft", || {
            let mut a = setup()?;
            let old = yesterday(&mut a)?;
            let leaf = a.day.leaf.clone();
            a.editor = field("through midnight");
            a.tick(false)?;
            assert_eq!(a.day.date, old);
            a.save()?;
            assert_eq!(a.day.header["continuedFrom"]["entryId"], leaf);
            assert_eq!(a.day.header["continuedFrom"]["date"], old);
            assert_eq!(a.day.entries.len(), 1);
            assert_eq!(a.day.date, today());
            Ok(())
        })
    }
    #[test]
    fn rollover_other_instance_open() {
        isolated("rollover_other_instance_open", || {
            let mut a = setup()?;
            let old = yesterday(&mut a)?;
            a.editor = field("midnight");
            let other = update(&a.dir, &today(), Op::Append("other terminal"), None)?;
            a.save()?;
            assert_eq!(a.day.header["continuedFrom"]["date"], old);
            assert_eq!(a.day.entries[0], other.entries[0]);
            assert_eq!(a.day.entries[1]["parentId"], other.leaf);
            Ok(())
        })
    }
    #[test]
    fn view_only_branch() {
        isolated("view_only_branch", || {
            let mut a = setup()?;
            let old = yesterday(&mut a)?;
            a.current = today();
            let before = a.day.raw.clone();
            a.command("tree")?;
            for key in ['e', 'd', 'l'] {
                assert!(a.key(KeyEvent::new(Char(key), M::NONE)).is_err());
            }
            a.key(KeyEvent::new(Enter, M::NONE))?;
            assert_eq!(Day::load(&a.dir, &old)?.raw, before);
            Ok(())
        })
    }
    #[test]
    fn rollover_empty() {
        isolated("rollover_empty", || {
            let mut a = setup()?;
            yesterday(&mut a)?;
            assert!(a.tick(false)?);
            assert!(a.day.header.get("continuedFrom").is_none());
            assert_eq!(a.day.date, today());
            Ok(())
        })
    }
    #[test]
    fn rollover_edit() {
        isolated("rollover_edit", || {
            let mut a = setup()?;
            let old = yesterday(&mut a)?;
            a.edit = a.day.entries[0].clone();
            write(&mut a, "revision")?;
            let day = Day::load(&a.dir, &old)?;
            assert_eq!(day.entries[0]["history"][0]["text"], "yesterday");
            assert_eq!(day.entries[0]["text"], "revision");
            assert!(a.day.entries.is_empty());
            assert!(update(&a.dir, &old, Op::Append("blocked"), None).is_err());
            Ok(())
        })
    }
    #[test]
    fn stale_edit() {
        isolated("stale_edit", || {
            let mut a = setup()?;
            write(&mut a, "original")?;
            a.edit = a.day.entries[0].clone();
            let key = strval(&a.edit["id"]);
            let external = update(&a.dir, &today(), Op::Edit(key, &a.edit, "external"), None)?;
            assert!(write(&mut a, "mine").is_err());
            assert_eq!(a.draft(), "mine");
            assert!(a.tick(true)?);
            assert_eq!(a.day.raw, external.raw);
            assert_eq!(a.draft(), "mine");
            Ok(())
        })
    }
    #[test]
    fn compact_logo() {
        isolated("compact_logo", || {
            let mut a = setup()?;
            let mut t = Terminal::new(TestBackend::new(80, 24))?;
            for mode in [Write, Tutorial(Page::Hello)] {
                a.mode = mode;
                a.speech.finish();
                t.draw(|f| view::draw(f, &mut a))?;
                let b = t.backend().buffer();
                let rows: Vec<String> = (0..24)
                    .map(|y| (0..80).map(|x| b[(x, y)].symbol()).collect())
                    .collect();
                let middle = rows
                    .iter()
                    .position(|s| s.contains("▀ ▀▀▀ ▀  EKO"))
                    .unwrap();
                assert!(rows[middle - 1].contains("▄▀▄▀▄"));
                assert!(rows[middle + 1].contains("▀▄▀▄▀"));
            }
            Ok(())
        })
    }
    #[test]
    fn welcome_prioritizes_writing() {
        isolated("welcome_prioritizes_writing", || {
            let mut a = setup()?;
            for (w, h, cue) in [
                (16, 12, "Enter saves"),
                (16, 24, "Enter saves"),
                (32, 13, "Type and press Enter."),
                (150, 46, "Type and press Enter."),
            ] {
                let mut t = Terminal::new(TestBackend::new(w, h))?;
                t.draw(|f| view::draw(f, &mut a))?;
                let b = t.backend().buffer();
                let rows: Vec<String> = (0..h)
                    .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect())
                    .collect();
                assert!(rows.iter().any(|row| row.contains(cue)), "{rows:?}");
                let screen = rows.join("\n");
                assert!(!screen.contains(&crate::folder::display(&a.dir)));
                let title = concat!("EKO v", env!("CARGO_PKG_VERSION"));
                assert_eq!(screen.contains(title), h > 12, "{screen}");
                if w >= 80 {
                    assert_eq!(screen.matches(&a.day.date).count(), 1);
                }
            }
            Ok(())
        })
    }
    #[test]
    fn tutorial_dialogue() {
        isolated("tutorial_dialogue", || {
            let mut a = App::new(false)?;
            a.process(Event::Paste("ignored".into()))?;
            use Page::*;
            for (step, expected) in [
                (Hello, "Eko"),
                (DailyFile, "JSONL"),
                (Preview, "logged"),
                (Folder, "Where"),
                (Goodbye, "See you"),
            ] {
                assert!(a.mode == Tutorial(step), "{step:?}");
                assert!(a.speech.speaking());
                a.process(press(Enter))?;
                assert!(a.mode == Tutorial(step) && !a.speech.speaking());
                for (w, h) in [
                    (16, 9),
                    (16, 19),
                    (34, 9),
                    (40, 12),
                    (40, 14),
                    (72, 11),
                    (50, 20),
                    (50, 19),
                    (80, 24),
                    (120, 35),
                ] {
                    let mut t = Terminal::new(TestBackend::new(w, h))?;
                    t.draw(|f| view::draw(f, &mut a))?;
                    let b = t.backend().buffer();
                    let rows: Vec<String> = (0..h)
                        .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect())
                        .collect();
                    let screen = rows.join("\n");
                    assert!(
                        screen.contains("EKO")
                            && screen.contains("Enter")
                            && screen.contains("Esc"),
                        "{screen}"
                    );
                    let typing = matches!(step, Folder);
                    let frames = if typing && matches!(h, 10 | 11 | 14..) {
                        2
                    } else {
                        1
                    };
                    assert_eq!(screen.matches('┌').count(), frames, "{screen}");
                    assert_eq!(screen.matches('┘').count(), frames, "{screen}");
                    if typing {
                        assert!(!b.content.iter().any(|cell| {
                            cell.modifier.contains(ratatui::style::Modifier::UNDERLINED)
                        }));
                    }
                    if h >= 12 {
                        let title = rows.iter().position(|r| r.contains("EKO")).unwrap();
                        let name = rows[title].find("EKO").unwrap();
                        assert!(rows[title][..name].contains(['▀', '▄']));
                    }
                    assert!(screen.contains(expected), "{step:?} {screen}");
                    assert!(!screen.contains('◆'));
                    if step == Preview {
                        let prompt = rows.iter().position(|r| r.contains("logged")).unwrap();
                        let entry = rows.iter().position(|r| r.contains("Walked")).unwrap();
                        assert!(prompt + 2 < entry, "{screen}");
                        assert!(rows[entry].contains('│'));
                        if w >= 80 {
                            assert!(
                                screen.contains("Sample entry. This isn't saved."),
                                "{screen}"
                            );
                            assert!(screen.contains("Enter  Next"), "{screen}");
                        }
                    }
                    if step == Goodbye {
                        assert!(
                            screen.contains("Run eko")
                                && screen.contains("journaling.")
                                && screen.contains("See you"),
                            "{screen}"
                        );
                    }
                    if step == DailyFile {
                        assert!(screen.contains("timestamp"), "{screen}");
                        assert!(
                            !screen.contains("Where") && !screen.contains("Tab"),
                            "{screen}"
                        );
                    }
                    if step == Folder {
                        assert!(
                            screen.contains("Tab") && screen.contains("journal?"),
                            "{screen}"
                        );
                        assert!(!screen.contains("JSONL"), "{screen}");
                    }
                }
                if step == Folder {
                    a.process(press(Tab))?;
                    assert!(a.mode == Browse);
                    a.process(press(Esc))?;
                    assert!(a.mode == Tutorial(Folder));
                }
                a.process(press(Enter))?;
            }
            assert!(a.mode == Write && a.day.entries.is_empty());
            assert!(a.draft().is_empty());
            assert!(Shared::acquire()?.read()? == Some(V::Null));
            a.command("tutorial")?;
            assert!(a.mode == Write);
            a.dev = true;
            a.command("tutorial")?;
            for _ in 0..2 {
                a.process(press(Enter))?;
            }
            assert!(a.mode == Tutorial(DailyFile));
            a.process(press(Char('x')))?;
            a.process(press(Esc))?;
            assert!(a.mode == Write && a.input.lines()[0].is_empty());
            Ok(())
        })
    }
    #[test]
    fn tutorial_replay_leaves_folder_unchanged() {
        isolated("tutorial_replay_leaves_folder_unchanged", || {
            let mut a = setup()?;
            let original = a.dir.clone();
            for dev in [false, true] {
                a.dev = dev;
                a.process(press(Char('/')))?;
                assert!(a.options().iter().any(|c| c.0 == "help"));
                assert_eq!(a.options().iter().any(|c| c.0 == "tutorial"), dev);
                a.process(press(Esc))?;
            }
            a.process(press(Char('/')))?;
            a.process(Event::Paste("tutorial".into()))?;
            a.process(press(Enter))?;
            assert!(a.mode == Tutorial(Page::Hello));
            for _ in 0..2 {
                a.process(press(Enter))?;
            }
            assert!(a.mode == Tutorial(Page::DailyFile));
            for _ in 0..2 {
                a.process(press(Enter))?;
            }
            assert!(a.mode == Tutorial(Page::Preview));
            for _ in 0..2 {
                a.process(press(Enter))?;
            }
            assert!(a.mode == Tutorial(Page::Folder));
            a.process(Event::Paste("~/other".into()))?;
            for _ in 0..4 {
                a.process(press(Enter))?;
            }
            assert!(a.mode == Write && a.day.entries.is_empty());
            assert_eq!(configured()?, Some(original));
            assert!(!expand("~/other")?.exists());
            Ok(())
        })
    }

    #[test]
    fn archive_draft() {
        isolated("archive_draft", || {
            let mut a = setup()?;
            let old = yesterday(&mut a)?;
            a.open(&today())?;
            a.editor = field("unsent");
            a.open(&old)?;
            a.key(KeyEvent::new(Enter, M::NONE))?;
            assert_eq!(a.day.entries.len(), 1);
            for c in "/today".chars() {
                a.key(KeyEvent::new(Char(c), M::NONE))?
            }
            a.key(KeyEvent::new(Enter, M::NONE))?;
            assert_eq!(a.day.date, today());
            assert_eq!(a.draft(), "unsent");
            Ok(())
        })
    }
    #[test]
    fn history_and_delete() {
        isolated("history_and_delete", || {
            let mut a = setup()?;
            for text in ["A", "B", "C"] {
                write(&mut a, text)?
            }
            let id = a.day.entries[1]["id"].as_str().unwrap().to_owned();
            for text in ["B1", "B2", "B2"] {
                a.edit = a.day.entries[1].clone();
                write(&mut a, text)?
            }
            let e = &a.day.entries[1];
            assert_eq!(e["history"].as_array().unwrap().len(), 2);
            assert_eq!(e["history"][1]["text"], "B1");
            update(&a.dir, &today(), Op::Label(&id, "idea"), None)?;
            update(&a.dir, &today(), Op::Cursor(&id), None)?;
            let day = update(&a.dir, &today(), Op::Delete(&id, e), None)?;
            assert_eq!(day.entries[1]["parentId"], day.entries[0]["id"]);
            assert_eq!(day.leaf, day.entries[0]["id"]);
            assert!(day.labels.is_empty() && day.issues.is_empty());
            Ok(())
        })
    }
    fn press(code: crossterm::event::KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, M::NONE))
    }
    fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: M::NONE,
        })
    }
    fn clipboard() -> Result<String> {
        Ok(fs::read_to_string(
            std::path::Path::new(&std::env::var("HOME")?).join("clipboard"),
        )?)
    }
    fn rendered(t: &Terminal<TestBackend>) -> String {
        let b = t.backend().buffer();
        let area = *b.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| b[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn cell_for(a: &App, line: usize, byte: usize) -> (u16, u16) {
        let layout = a.feed.as_ref().expect("feed layout");
        for (j, row) in layout.rows.iter().enumerate() {
            for (col, cell) in row.iter().enumerate() {
                if *cell == Some(view::SourcePos { line, byte }) {
                    return (layout.x + col as u16, layout.top + j as u16);
                }
            }
        }
        panic!("no feed cell for source {line}:{byte}");
    }
    #[test]
    fn wheel_scrolls_feed_only() {
        isolated("wheel_scrolls_feed_only", || {
            let mut a = setup()?;
            for i in 0..12 {
                write(&mut a, &format!("entry number {i}"))?;
            }
            let mut t = Terminal::new(TestBackend::new(80, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            a.process(mouse_event(MouseEventKind::ScrollUp, 10, 4))?;
            assert_eq!(a.scroll, 3);
            assert!(a.draft().is_empty());
            for _ in 0..20 {
                a.process(mouse_event(MouseEventKind::ScrollUp, 10, 4))?;
                t.draw(|f| view::draw(f, &mut a))?;
            }
            let screen = rendered(&t);
            assert!(screen.contains("entry number 0"), "{screen}");
            assert!(!screen.contains("entry number 11"), "{screen}");
            assert!(a.draft().is_empty());
            for _ in 0..20 {
                a.process(mouse_event(MouseEventKind::ScrollDown, 10, 4))?;
                t.draw(|f| view::draw(f, &mut a))?;
            }
            assert_eq!(a.scroll, 0);
            let screen = rendered(&t);
            assert!(screen.contains("entry number 11"), "{screen}");
            Ok(())
        })
    }
    #[test]
    fn drag_selection_copies_clean_source() {
        isolated("drag_selection_copies_clean_source", || {
            let mut a = setup()?;
            let first = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu";
            let second = "second entry\nwith newline";
            write(&mut a, first)?;
            write(&mut a, second)?;
            let mut t = Terminal::new(TestBackend::new(60, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let gamma = first.find("gamma").unwrap();
            let lambda_end = first.find("lambda").unwrap() + "lambda".len();
            let (x1, y1) = cell_for(&a, 0, gamma);
            let (x2, y2) = cell_for(&a, 0, lambda_end);
            a.process(mouse_event(MouseEventKind::Down(MouseButton::Left), x1, y1))?;
            a.process(mouse_event(MouseEventKind::Drag(MouseButton::Left), x2, y2))?;
            let expected = &first[gamma..lambda_end];
            assert_eq!(a.selection_text().as_deref(), Some(expected));
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            assert_eq!(b[(x1, y1)].bg, ratatui::style::Color::Rgb(244, 244, 244));
            a.process(mouse_event(MouseEventKind::Up(MouseButton::Left), x2, y2))?;
            assert_eq!(a.notice, "Copied");
            assert_eq!(clipboard()?, expected);
            t.draw(|f| view::draw(f, &mut a))?;
            let (sx, sy) = cell_for(&a, 0, 0);
            let (ex, ey) = cell_for(&a, 1, second.len());
            a.process(mouse_event(MouseEventKind::Down(MouseButton::Left), sx, sy))?;
            a.process(mouse_event(MouseEventKind::Up(MouseButton::Left), ex, ey))?;
            assert_eq!(clipboard()?, format!("{first}\n{second}"));
            a.process(press(Char('x')))?;
            assert!(a.selection.is_none());
            assert_eq!(a.draft(), "x");
            Ok(())
        })
    }
    #[test]
    fn wheel_moves_popup_selection() {
        isolated("wheel_moves_popup_selection", || {
            let mut a = setup()?;
            a.command("help")?;
            assert!(a.mode == Help);
            a.process(mouse_event(MouseEventKind::ScrollDown, 4, 4))?;
            assert_eq!(a.selected, 1);
            a.process(mouse_event(MouseEventKind::ScrollUp, 4, 4))?;
            assert_eq!(a.selected, 0);
            a.process(press(Esc))?;
            assert!(a.mode == Write);
            write(&mut a, "line one")?;
            write(&mut a, "line two")?;
            a.command("tree")?;
            a.process(mouse_event(MouseEventKind::ScrollDown, 4, 4))?;
            assert_eq!(a.selected, 1);
            Ok(())
        })
    }
    #[test]
    fn independent_list_items() {
        isolated("independent_list_items", || {
            let mut a = setup()?;
            write(&mut a, "#goal #fitness six pullups")?;
            let old = yesterday(&mut a)?;
            let past = Day::load(&a.dir, &old)?.raw;
            a.open(&today())?;
            let today_bytes = a.day.raw.clone();
            a.command("lists:goal")?;
            let file = a.dir.join("lists.jsonl");
            a.process(press(Char('e')))?;
            a.process(Event::Paste("ignore".into()))?;
            a.process(press(Esc))?;
            assert!(!file.exists());
            a.process(press(Char('e')))?;
            a.list_editor = field("ten pullups");
            a.process(Event::Paste("\n#other".into()))?;
            let mut t = Terminal::new(TestBackend::new(42, 14))?;
            t.draw(|f| view::draw(f, &mut a))?;
            a.process(press(Enter))?;
            assert_eq!(a.lists.items()[0].text, "ten pullups\n#other");
            a.process(press(Char('o')))?;
            assert!(a.mode == TagList);
            a.process(press(Enter))?;
            assert!(a.mode == TagList && a.selected == 0);
            a.process(press(Char('d')))?;
            a.process(press(Esc))?;
            assert_eq!(a.lists.items().len(), 1);
            a.process(press(Char('d')))?;
            a.process(press(Enter))?;
            assert!(a.lists.items().is_empty());
            a.process(press(Esc))?;
            let mut b = App::new(false)?;
            b.command("lists")?;
            assert_eq!(
                b.list_names().map(String::as_str).collect::<Vec<_>>(),
                ["fitness", "goal"]
            );
            assert_eq!(
                b.lists.groups["fitness"].active[0].text,
                "#goal #fitness six pullups"
            );
            b.process(press(Down))?;
            b.process(press(Enter))?;
            b.process(press(Char('r')))?;
            assert_eq!(b.lists.items()[0].text, "ten pullups\n#other");
            b.process(press(Enter))?;
            b.process(press(Esc))?;
            assert_eq!(b.lists.items()[0].text, "ten pullups\n#other");
            a.command("lists:goal")?;
            assert_eq!(a.lists.items()[0].text, "ten pullups\n#other");
            assert_eq!(Day::load(&a.dir, &old)?.raw, past);
            assert_eq!(Day::load(&a.dir, &today())?.raw, today_bytes);
            assert!(Deleted::list()?.is_empty());
            Ok(())
        })
    }
    #[test]
    fn list_write_conflicts() {
        isolated("list_write_conflicts", || {
            let mut a = setup()?;
            write(&mut a, "#todo #goal read")?;
            let mut b = App::new(false)?;
            a.command("lists:todo")?;
            b.command("lists:todo")?;
            a.lists.change(&a.dir, 0, Change::Edit("new".into()))?;
            assert!(b.lists.change(&b.dir, 0, Change::Remove).is_err());
            b.command("lists:goal")?;
            b.lists.change(&b.dir, 0, Change::Remove)?;
            a.command("lists:todo")?;
            assert_eq!(a.lists.items()[0].text, "new");
            let file = a.dir.join("lists.jsonl");
            fs::write(&file, "bad data")?;
            assert!(a.lists.change(&a.dir, 0, Change::Remove).is_err());
            assert_eq!(fs::read_to_string(file)?, "bad data");
            assert_eq!(a.lists.items()[0].text, "new");
            Ok(())
        })
    }
    #[test]
    fn wrapped_list_entries() {
        isolated("wrapped_list_entries", || {
            let mut a = setup()?;
            write(&mut a, "#todo older")?;
            write(&mut a, "#todo read attention is all you need today\n第二行")?;
            a.command("lists:todo")?;
            for (width, expected) in [
                (
                    26,
                    vec!["read attention is", "all you need today", "第 二 行"],
                ),
                (90, vec!["read attention is all you need today", "第 二 行"]),
            ] {
                let mut t = Terminal::new(TestBackend::new(width, 30))?;
                t.draw(|f| view::draw(f, &mut a))?;
                let b = t.backend().buffer();
                let text = |y| {
                    (4..width - 2)
                        .map(|x| b[(x, y)].symbol())
                        .collect::<String>()
                };
                let first = (0..30)
                    .find(|&y| text(y).starts_with("read attention"))
                    .unwrap();
                let prefix = (2..4).map(|x| b[(x, first)].symbol()).collect::<String>();
                assert_eq!(prefix, "• ");
                for (i, line) in expected.iter().enumerate() {
                    let y = first + i as u16;
                    assert_eq!(text(y).trim_end(), *line);
                    assert_eq!(b[(4, y)].bg, ratatui::style::Color::Rgb(244, 244, 244));
                }
                let older = first + expected.len() as u16;
                assert_eq!(text(older).trim_end(), "older");
                assert_eq!(b[(2, older)].symbol(), "•");
            }
            a.process(press(Down))?;
            a.process(press(Char('i')))?;
            assert!(a.mode == ListInfo);
            let mut t = Terminal::new(TestBackend::new(60, 20))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let screen: String = t
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(screen.contains(&today()));
            assert!(screen.contains(&strval(&a.day.entries[0]["ts"])[11..16]));
            a.process(press(Esc))?;
            assert!(a.mode == TagList && a.selected == 1);
            a.process(press(Enter))?;
            assert!(a.mode == TagList && a.selected == 1);
            Ok(())
        })
    }
    #[test]
    fn hashtag_lists() {
        isolated("hashtag_lists", || {
            let mut a = setup()?;
            write(&mut a, "#TODO earlier")?;
            let old = yesterday(&mut a)?;
            let past = Day::load(&a.dir, &old)?;
            a.open(&today())?;
            write(&mut a, "#todo read the paper #ToDo #goal")?;
            write(&mut a, "#tree #trash #todo side branch")?;
            let root = strval(&a.day.entries[0]["id"]);
            update(&a.dir, &today(), Op::Cursor(root), None)?;
            write(&mut a, "#goal do 6 pullups")?;
            let before = a.day.raw.clone();
            for c in "/lists".chars() {
                a.process(press(Char(c)))?;
            }
            a.process(press(Enter))?;
            assert!(a.mode == Lists);
            assert_eq!(
                a.list_names().map(String::as_str).collect::<Vec<_>>(),
                ["goal", "todo", "trash", "tree"]
            );
            assert_eq!(a.lists.groups["goal"].active.len(), 2);
            let mut t = Terminal::new(TestBackend::new(40, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            assert!((0..24).any(|y| {
                let row: String = (2..38).map(|x| b[(x, y)].symbol()).collect();
                row == format!("{:<35}2", "#goal")
            }));
            a.process(press(Char('t')))?;
            a.process(press(Enter))?;
            assert!(a.mode == TagList);
            let items = a.lists.items();
            assert_eq!(items.len(), 3);
            assert!(items[0].text.contains("side branch"));
            assert_eq!(items[2].date(), old);
            a.process(press(Down))?;
            a.process(press(Enter))?;
            assert!(a.mode == TagList && a.selected == 1);
            a.process(press(Esc))?;
            assert!(a.mode == Lists && a.list_names().count() == 3);
            a.process(press(Esc))?;
            assert!(a.mode == Write && a.lists.groups.is_empty());
            assert_eq!(Day::load(&a.dir, &old)?.raw, past.raw);
            assert_eq!(Day::load(&a.dir, &today())?.raw, before);

            let e = &a.day.entries[1].clone();
            let id = strval(&e["id"]);
            let edited = update(&a.dir, &today(), Op::Edit(id, e, "#trash only"), None)?;
            for c in "/lists:TrEE".chars() {
                a.process(press(Char(c)))?;
            }
            a.process(press(Enter))?;
            assert!(a.mode == TagList && a.lists.items().is_empty());
            a.process(press(Esc))?;
            assert!(a.mode == Write);
            a.command("lists:trash")?;
            assert_eq!(a.lists.items()[0].text, "#trash only");
            a.process(press(Esc))?;
            update(&a.dir, &today(), Op::Delete(id, &edited.entries[1]), None)?;
            a.command("lists:trash")?;
            assert!(a.lists.items().is_empty());
            Ok(())
        })
    }
    #[test]
    fn draft_sessions() {
        isolated("draft_sessions", || {
            let mut a = setup()?;
            a.process(Event::Paste("hello\n世界".into()))?;
            a.process(press(crossterm::event::KeyCode::Left))?;
            let mut b = App::new(false)?;
            b.recover(None)?;
            assert_eq!(b.draft(), "hello\n世界");
            assert_eq!(b.editor.cursor(), (1, 1));
            b.process(press(Char('!')))?;
            assert!(a.sync_draft()?);
            assert_eq!(a.draft(), "hello\n世!界");
            a.process(press(Enter))?;
            b.process(press(Enter))?;
            assert_eq!(b.draft(), "");
            assert_eq!(Day::load(&a.dir, &today())?.entries.len(), 1);
            b.process(Event::Paste("discard".into()))?;
            a.sync_draft()?;
            a.process(Event::Key(KeyEvent::new(Char('c'), M::CONTROL)))?;
            b.sync_draft()?;
            assert_eq!(b.draft(), "");
            assert!(Shared::acquire()?.read()? == Some(V::Null));
            Ok(())
        })
    }
    #[test]
    fn shared_conflicts() {
        isolated("shared_conflicts", || {
            let mut a = setup()?;
            let mut b = App::new(false)?;
            a.process(press(Char('a')))?;
            b.process(press(Char('b')))?;
            assert_eq!(b.draft(), "ab");
            // An Enter from a stale screen must not post unseen text.
            a.process(press(Enter))?;
            assert_eq!(a.draft(), "ab");
            assert!(a.day.entries.is_empty());
            a.save()?; // exit after append and before clearing the snapshot
            drop(a);
            let mut c = App::new(false)?;
            c.recover(None)?;
            assert_eq!(c.draft(), "");
            assert!(Shared::acquire()?.read()? == Some(V::Null));
            b.process(press(Enter))?;
            assert_eq!(Day::load(&b.dir, &today())?.entries.len(), 1);
            Ok(())
        })
    }
    #[test]
    fn local_commands() {
        isolated("local_commands", || {
            let mut a = setup()?;
            let mut b = App::new(false)?;
            b.process(Event::Paste("shared".into()))?;
            a.process(press(Char('/')))?;
            assert!(!b.sync_draft()?);
            assert!(!a.sync_draft()?);
            assert_eq!(a.draft(), "/");
            a.process(press(Esc))?;
            assert_eq!(a.draft(), "shared");
            a.process(press(Enter))?;
            b.sync_draft()?;
            a.process(Event::Key(KeyEvent::new(Char('t'), M::CONTROL)))?;
            a.process(press(Char('e')))?;
            a.process(press(Char('!')))?;
            assert!(!b.sync_draft()?);
            b.process(Event::Paste("new".into()))?;
            assert_eq!(a.draft(), "shared!");
            a.process(press(Esc))?;
            assert_eq!(a.draft(), "new");
            Ok(())
        })
    }
    #[test]
    fn slash_prose_sync() {
        isolated("slash_prose_sync", || {
            let mut a = setup()?;
            let mut b = App::new(false)?;
            for cmd in [
                "/",
                "/tr",
                "/tree",
                "/lists:todo",
                "/help",
                "/dir /tmp/example",
                "/change-directory /tmp/example",
                "/back",
                "/exit",
                "/q",
            ] {
                for c in cmd.chars() {
                    a.process(press(Char(c)))?;
                    assert!(a.command_mode, "{cmd}");
                    assert!(!b.sync_draft()?);
                }
                a.process(press(Esc))?;
            }
            for s in [
                "/ hello",
                "/hello",
                "hello /",
                "/ac",
                "/tree notes",
                "/reload",
            ] {
                for c in s.chars() {
                    a.process(press(Char(c)))?;
                }
                b.sync_draft()?;
                assert_eq!(b.draft(), s);
                let mut reopened = App::new(false)?;
                reopened.recover(None)?;
                assert_eq!(reopened.draft(), s);
                reopened.process(press(Enter))?;
                assert_eq!(reopened.day.entries.last().unwrap()["text"], s);
                a.sync_draft()?;
                b.sync_draft()?;
            }
            a.process(Event::Paste("first\n".into()))?;
            a.process(press(Char('/')))?;
            a.process(press(Char(' ')))?;
            b.sync_draft()?;
            assert_eq!(b.draft(), "first\n/ ");
            b.process(press(Enter))?;
            a.sync_draft()?;
            a.process(press(Char('/')))?;
            b.process(Event::Paste("remote ".into()))?;
            a.process(Event::Paste("hello".into()))?;
            b.sync_draft()?;
            assert_eq!(b.draft(), "remote /hello");
            Ok(())
        })
    }
    #[test]
    fn blank_line_commands() {
        isolated("blank_line_commands", || {
            let mut a = setup()?;
            for text in ["", "  ", "\u{200b}", "my draft\n"] {
                if !text.is_empty() {
                    a.process(Event::Paste(text.into()))?;
                }
                for slash in [press(Char('/')), Event::Paste("/".into())] {
                    a.process(slash)?;
                    assert_eq!(a.options()[0].0, "tree");
                    let mut other = App::new(false)?;
                    other.recover(None)?;
                    assert_eq!(other.draft(), text);
                    a.process(press(Esc))?;
                    assert_eq!(a.draft(), text);
                }
                a.process(Event::Key(KeyEvent::new(Char('c'), M::CONTROL)))?;
            }
            Ok(())
        })
    }
    #[test]
    fn literal_slash_draft() {
        isolated("literal_slash_draft", || {
            let mut a = setup()?;
            let mut b = App::new(false)?;
            a.process(Event::Paste("quit".into()))?;
            a.process(press(crossterm::event::KeyCode::Home))?;
            a.process(press(Char('/')))?;
            assert!(a.options().is_empty());
            b.sync_draft()?;
            assert_eq!(b.draft(), "/quit");
            drop(a);
            drop(b);
            let mut c = App::new(false)?;
            c.recover(None)?;
            assert_eq!(c.draft(), "/quit");
            c.process(press(Enter))?;
            assert!(!c.quit);
            assert_eq!(c.day.entries[0]["text"], "/quit");
            c.process(Event::Paste("/tree".into()))?;
            c.process(press(Enter))?;
            assert_eq!(c.day.entries[1]["text"], "/tree");
            Ok(())
        })
    }
    #[test]
    fn quarantine_damaged_drafts() {
        isolated("quarantine_damaged_drafts", || {
            let mut a = setup()?;
            a.process(Event::Paste("still here".into()))?;
            let dir = config_path()?.with_file_name("config.json.recovery");
            let path = dir.join("writing.json");
            let mut invalid = a.shared.clone();
            invalid["id"] = json!("bad");
            fs::write(&path, invalid.to_string())?;
            a.sync_draft()?;
            assert!(a.notice.contains("Damaged"));
            assert_eq!(a.draft(), "still here");
            drop(a);
            let mut b = App::new(false)?;
            b.recover(None)?;
            assert_eq!(b.draft(), "still here");
            b.process(press(Enter))?;
            drop(b);
            fs::write(&path, b"{")?;
            fs::write(dir.join(format!("{}.draft", uuid::Uuid::now_v7())), [0xff])?;
            let mut c = App::new(false)?;
            c.recover(None)?;
            assert!(c.notice.contains("Damaged"));
            let copies = fs::read_dir(&dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "corrupt"))
                .map(fs::read)
                .collect::<std::io::Result<Vec<_>>>()?;
            assert_eq!(copies.len(), 3);
            assert!(copies.contains(&vec![0xff]));
            assert!(copies.contains(&vec![b'{']));
            assert!(copies.contains(&invalid.to_string().into_bytes()));
            c.process(Event::Paste("new entry".into()))?;
            c.process(press(Enter))?;
            assert_eq!(c.day.entries[1]["text"], "new entry");
            Ok(())
        })
    }
    #[test]
    fn legacy_snapshot() {
        isolated("legacy_snapshot", || {
            let mut a = setup()?;
            a.editor = field("legacy");
            a.recovery.save(a.snapshot())?;
            drop(a);
            let mut b = App::new(false)?;
            b.recover(None)?;
            assert_eq!(b.draft(), "legacy");
            let mut c = App::new(false)?;
            c.recover(None)?;
            assert_eq!(c.draft(), "legacy");
            assert!(Draft::default().claim(None)?.is_none());
            Ok(())
        })
    }
    #[test]
    fn draft_midnight() {
        isolated("draft_midnight", || {
            let mut a = setup()?;
            let d = yesterday(&mut a)?;
            a.editor = field("continued");
            a.checkpoint(&Shared::acquire()?)?;
            drop(a);
            let mut b = App::new(false)?;
            b.recover(None)?;
            assert_eq!(b.day.date, d);
            b.save()?;
            assert_eq!(b.day.header["continuedFrom"]["date"], d);
            assert_eq!(b.day.entries[0]["text"], "continued");
            Ok(())
        })
    }
    #[test]
    fn restore_tree() {
        isolated("restore_tree", || {
            let mut a = setup()?;
            for s in ["A", "B", "C"] {
                write(&mut a, s)?
            }
            a.edit = a.day.entries[1].clone();
            write(&mut a, "revised #tag")?;
            let b = a.day.entries[1].clone();
            let key = strval(&b["id"]);
            update(&a.dir, &today(), Op::Label(key, "idea"), None)?;
            update(&a.dir, &today(), Op::Cursor(key), None)?;
            let branch = update(&a.dir, &today(), Op::Append("D"), None)?;
            let after = update(&a.dir, &today(), Op::Delete(key, &b), None)?;
            assert!(!String::from_utf8_lossy(&after.raw).contains("revised"));
            assert_eq!(after.entries[1]["parentId"], after.entries[0]["id"]);
            let later = update(&a.dir, &today(), Op::Append("E"), None)?;
            a.command("trash")?;
            assert_eq!(a.trash.len(), 1);
            a.key(KeyEvent::new(Enter, M::NONE))?;
            let restored = Day::load(&a.dir, &today())?;
            assert_eq!(&restored.entries[..4], branch.entries);
            assert_eq!(restored.labels, branch.labels);
            assert_eq!(restored.leaf, later.leaf);
            assert_eq!(restored.entries[4], later.entries[3]);
            assert!(Deleted::list()?.is_empty());
            assert_eq!(restored.active(), vec![0, 1, 3, 4]);
            Ok(())
        })
    }
    #[test]
    fn purge_confirmation() {
        isolated("purge_confirmation", || {
            let mut a = setup()?;
            for text in ["keep", "discard"] {
                write(&mut a, text)?;
                let entry = &a.day.entries[0];
                a.day = update(
                    &a.dir,
                    &today(),
                    Op::Delete(strval(&entry["id"]), entry),
                    None,
                )?;
            }
            a.command("trash")?;
            a.process(press(Down))?;
            let selected = a.trash[1].recovery_id().to_owned();
            a.process(press(Char('d')))?;
            assert!(a.mode == Purge);
            a.process(press(Esc))?;
            assert!(a.mode == Trash && Deleted::list()?.len() == 2);
            a.process(press(Char('d')))?;
            update(&a.dir, &today(), Op::Append("external"), None)?;
            a.tick(true)?;
            a.process(press(Char('y')))?;
            assert!(a.mode == Trash && a.trash.len() == 1 && a.selected == 0);
            assert_ne!(Deleted::list()?[0].recovery_id(), selected);
            assert_eq!(Day::load(&a.dir, &today())?.entries[0]["text"], "external");
            Ok(())
        });
    }
    #[test]
    fn trash_past_day() {
        isolated("trash_past_day", || {
            let mut a = setup()?;
            let d = yesterday(&mut a)?;
            let item = Deleted::backup(&a.day, &a.day.entries[0])?;
            let path = a.dir.join(format!("{d}.jsonl"));
            fs::write(&path, format!("{}\n", a.day.header))?;
            a.open(&today())?;
            a.command("trash")?;
            a.key(KeyEvent::new(Enter, M::NONE))?;
            assert_eq!(a.day.date, today());
            assert_eq!(Day::load(&a.dir, &d)?.entries[0]["text"], "yesterday");
            assert!(update(&a.dir, &d, Op::Restore(&item), None).is_err());
            assert!(update(&a.dir, &d, Op::Append("no"), None).is_err());
            Ok(())
        })
    }
    #[test]
    fn trash_retention() {
        isolated("trash_retention", || {
            let mut a = setup()?;
            write(&mut a, "private")?;
            let e = &a.day.entries[0];
            let d = update(&a.dir, &today(), Op::Delete(strval(&e["id"]), e), None)?;
            let root = config_path()?.with_file_name("config.json.recovery");
            let path = fs::read_dir(root)?
                .filter_map(|f| f.ok())
                .map(|f| f.path())
                .find(|p| p.extension().is_some_and(|x| x == "trash"))
                .unwrap();
            let mut copy: V = serde_json::from_slice(&fs::read(&path)?)?;
            copy["deleted"] = json!(chrono::Utc::now().timestamp() - 29 * 86400);
            fs::write(&path, serde_json::to_vec(&copy)?)?;
            assert_eq!(Deleted::list()?[0].remaining_days(), 1);
            copy["deleted"] = json!(chrono::Utc::now().timestamp() - 30 * 86400);
            fs::write(&path, serde_json::to_vec(&copy)?)?;
            assert!(Deleted::list()?.is_empty());
            assert!(!path.exists());
            assert_eq!(d.raw, Day::load(&a.dir, &today())?.raw);
            Ok(())
        })
    }
    #[test]
    fn failed_backup_blocks_delete() {
        isolated("failed_backup_blocks_delete", || {
            let mut a = setup()?;
            write(&mut a, "keep")?;
            let e = &a.day.entries[0];
            fs::write(
                config_path()?.with_file_name("config.json.recovery"),
                "obstruction",
            )?;
            assert!(update(&a.dir, &today(), Op::Delete(strval(&e["id"]), e), None).is_err());
            assert_eq!(Day::load(&a.dir, &today())?.raw, a.day.raw);
            Ok(())
        })
    }
    #[test]
    fn folder_browser() {
        isolated("folder_browser", || {
            let mut a = setup()?;
            let original = a.dir.clone();
            let cloud = expand("~/Library/Mobile Documents/com~apple~CloudDocs")?;
            let journal = cloud.join("My Journal");
            fs::create_dir_all(&journal)?;
            fs::create_dir(cloud.join(".private"))?;
            fs::write(cloud.join("notes.txt"), "ignore")?;
            a.process(press(Char('/')))?;
            a.process(Event::Paste("change-directory".into()))?;
            a.process(press(Enter))?;
            assert!(a.mode == Browse);
            assert_eq!(a.browser.path, original);
            for _ in 0..a.browser.rows.len() {
                if a.browser.rows[a.browser.cursor].1 == cloud {
                    break;
                }
                a.process(press(Down))?;
            }
            a.process(press(Enter))?;
            assert_eq!(a.browser.path, cloud);
            assert!(
                !a.browser
                    .rows
                    .iter()
                    .any(|(s, _)| s.contains(".private") || s.contains("notes.txt"))
            );
            for (w, h) in [(18, 9), (40, 16), (74, 28)] {
                let mut t = Terminal::new(TestBackend::new(w, h))?;
                t.draw(|f| view::draw(f, &mut a))?;
                if w == 74 {
                    let b = t.backend().buffer();
                    let rendered: String = (0..h)
                        .flat_map(|y| (0..w).map(move |x| b[(x, y)].symbol()))
                        .collect();
                    assert!(rendered.contains("iCloud Drive") && rendered.contains("My Journal/"));
                }
            }
            a.process(press(Char('.')))?;
            assert!(a.browser.rows.iter().any(|(s, _)| s.contains(".private")));
            a.process(press(PageDown))?;
            a.process(press(Right))?;
            assert_eq!(a.browser.path, journal);
            a.process(press(Left))?;
            assert_eq!(a.browser.rows[a.browser.cursor].1, journal);
            a.process(press(Char(' ')))?;
            assert!(a.mode == Review);
            a.process(press(Esc))?;
            assert!(a.mode == Browse);
            assert_eq!(a.browser.rows[a.browser.cursor].1, journal);
            assert_eq!(configured()?, Some(original));
            assert_eq!(fs::read_dir(&journal)?.count(), 0);
            a.process(press(Char('p')))?;
            assert!(a.mode == Dir);
            a.process(press(Esc))?;
            a.process(press(Enter))?;
            a.process(press(Enter))?;
            assert!(a.mode == Review);
            a.process(press(Enter))?;
            assert_eq!(configured()?, Some(journal));
            assert!(a.mode == Write);
            Ok(())
        });
    }
    #[test]
    fn cloud_paths() {
        isolated("cloud_paths", || {
            let mut app = setup()?;
            let escaped = r"~/Library/Mobile\ Documents/com~apple~CloudDocs/Journal";
            let correct = expand("~/Library/Mobile Documents/com~apple~CloudDocs/Journal")?;
            assert!(crate::folder::input(escaped).is_err());
            fs::create_dir_all(&correct)?;
            assert_eq!(
                crate::folder::input(&format!("'{}'", correct.display()))?,
                correct
            );
            app.command(&format!("change-directory {escaped}"))?;
            app.process(press(Enter))?;
            assert_eq!(app.dir, correct);
            assert!(!expand(escaped)?.exists());
            assert_eq!(crate::folder::display(&app.dir), "iCloud Drive/Journal");
            write(&mut app, "from phone")?;
            let mut t = Terminal::new(TestBackend::new(100, 28))?;
            t.draw(|f| view::draw(f, &mut app))?;
            let b = t.backend().buffer();
            let footer = (0..100).map(|x| b[(x, 27)].symbol()).collect::<String>();
            assert!(footer.contains("iCloud Drive/Journal"));
            let wrong = expand(escaped)?;
            fs::create_dir_all(&wrong)?;
            let cfg = config_path()?;
            fs::write(&cfg, json!({"journalDir":wrong,"custom":true}).to_string())?;
            let empty = update(&wrong, &today(), Op::Open, None)?;
            let placeholder = correct.join(format!(".{}.jsonl.icloud", today()));
            fs::write(&placeholder, [])?;
            let mut pending = App::new(false)?;
            assert_eq!(pending.dir, wrong);
            fs::remove_file(placeholder)?;
            pending.process(Event::Paste("unfinished".into()))?;
            assert_eq!(App::new(false)?.dir, wrong);
            pending.process(Event::Key(KeyEvent::new(Char('c'), M::CONTROL)))?;
            let restored = App::new(false)?;
            assert_eq!(restored.dir, correct);
            assert_eq!(restored.day.entries[0]["text"], "from phone");
            assert_eq!(Day::load(&wrong, &today())?.raw, empty.raw);
            assert_eq!(
                serde_json::from_slice::<V>(&fs::read(&cfg)?)?["custom"],
                true
            );
            fs::write(&cfg, json!({"journalDir":wrong}).to_string())?;
            update(&wrong, &today(), Op::Append("from desktop"), None)?;
            let local = App::new(false)?;
            assert_eq!(local.dir, wrong);
            assert_eq!(local.day.entries[0]["text"], "from desktop");
            assert_eq!(Day::load(&correct, &today())?.entries.len(), 1);
            Ok(())
        });
    }
    #[test]
    fn directory_choices() {
        isolated("directory_choices", || {
            let mut a = setup()?;
            let source = a.dir.clone();
            write(&mut a, "original")?;
            let path = source.join(format!("{}.jsonl", today()));
            let bytes = fs::read(&path)?;
            let key = |code| Event::Key(KeyEvent::new(code, M::NONE));
            let mut second = App::new(false)?;
            a.process(key(Char('/')))?;
            a.process(Event::Paste("change-directory ~/other".into()))?;
            a.process(key(Enter))?;
            assert!(a.mode == Review && !expand("~/other")?.exists());
            a.process(key(Esc))?;
            assert!(a.mode == Dir && !expand("~/other")?.exists());
            a.process(key(Enter))?;
            a.process(key(Enter))?;
            assert!(a.day.entries.is_empty() && a.history.is_empty());
            assert!(second.process(key(Char('x'))).is_err());
            assert_eq!(Shared::acquire()?.read()?, Some(V::Null));
            write(&mut a, "other")?;
            let other = a.dir.clone();
            a.command(&format!("dir {}", source.display()))?;
            a.process(key(Down))?;
            assert!(a.process(key(Enter)).is_err());
            assert_eq!(configured()?, Some(other.clone()));
            a.process(key(Down))?;
            update(&other, &today(), Op::Append("late"), None)?;
            assert!(a.process(key(Enter)).is_err());
            assert_eq!(fs::read(&path)?, bytes);
            a.process(key(Esc))?;
            a.process(key(Enter))?;
            a.process(key(Up))?;
            a.process(key(Enter))?;
            assert_eq!(a.dir, source);
            assert_eq!(a.day.entries.len(), 3);
            assert_eq!(a.day.active(), vec![0]);
            assert_eq!(Day::load(&other, &today())?.entries.len(), 2);
            Ok(())
        });
    }
    #[test]
    fn migration_recovery() {
        isolated("migration_recovery", || {
            let mut a = setup()?;
            write(&mut a, "recover")?;
            let e = &a.day.entries[0];
            update(&a.dir, &today(), Op::Delete(strval(&e["id"]), e), None)?;
            a.editor = field("unfinished");
            a.checkpoint(&Shared::acquire()?)?;
            a.move_dir("~/moved")?;
            assert!(a.key(KeyEvent::new(Enter, M::NONE)).is_err());
            a.key(KeyEvent::new(Down, M::NONE))?;
            a.key(KeyEvent::new(Enter, M::NONE))?;
            assert_eq!(a.dir, expand("~/moved")?);
            drop(a);
            let mut b = App::new(false)?;
            b.recover(None)?;
            assert_eq!(b.draft(), "unfinished");
            let item = Deleted::list()?.remove(0);
            let day = update(&b.dir, &today(), Op::Restore(&item), None)?;
            assert_eq!(day.entries[0]["text"], "recover");
            Ok(())
        })
    }
    #[test]
    fn adjacent_deletions() {
        isolated("adjacent_deletions", || {
            let mut a = setup()?;
            for text in ["A", "B", "C"] {
                write(&mut a, text)?
            }
            let original = a.day.entries.clone();
            for _ in 0..2 {
                let e = &a.day.entries[0];
                a.day = update(&a.dir, &today(), Op::Delete(strval(&e["id"]), e), None)?;
            }
            let mut deleted = Deleted::list()?;
            deleted.sort_by_key(|item| strval(&item.data["entry"]["text"]).to_owned());
            for item in deleted {
                a.day = update(&a.dir, &today(), Op::Restore(&item), None)?
            }
            assert_eq!(a.day.entries, original);
            assert_eq!(a.day.active(), vec![0, 1, 2]);
            Ok(())
        })
    }
    #[test]
    fn slash_menu() {
        use ratatui::style::{Color, Modifier};
        isolated("slash_menu", || {
            let mut a = setup()?;
            a.key(KeyEvent::new(Char('/'), M::NONE))?;
            let mut short = Terminal::new(TestBackend::new(40, 9))?;
            short.draw(|f| view::draw(f, &mut a))?;
            assert_eq!(short.backend().buffer()[(3, 7)].symbol(), "→");
            for (w, expected) in [
                (
                    140,
                    "→ /tree       Navigate, branch, edit, or label entries in this day",
                ),
                (
                    80,
                    "→ /tree       Navigate, branch, edit, or label entries in this day",
                ),
                (52, "→ /tree       Navigate, branch, edit, or"),
                (40, "→ /tree"),
            ] {
                let mut t = Terminal::new(TestBackend::new(w, 24))?;
                t.draw(|f| view::draw(f, &mut a))?;
                let b = t.backend().buffer();
                let row = |y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>();
                assert_eq!(row(16).trim_end(), format!("   {expected}"));
                assert_eq!(row(22).trim_end(), "     (1/11)");
                assert_eq!(b[(1, 11)].symbol(), "┌");
                assert_eq!(b[(w - 2, 15)].symbol(), "┘");
                assert_eq!(b[(1, 11)].fg, Color::Rgb(74, 74, 74));
                assert_eq!(b[(6, 13)].symbol(), "/");
                assert_eq!(b[(6, 13)].fg, Color::Rgb(214, 210, 204));
                assert_eq!(b[(6, 13)].bg, Color::Rgb(22, 22, 22));
                assert_eq!(b[(5, 17)].fg, Color::Rgb(214, 210, 204));
                for x in 0..w {
                    let c = &b[(x, 16)];
                    if (3..3 + expected.chars().count() as u16).contains(&x) {
                        assert_eq!(c.bg, Color::Rgb(244, 244, 244));
                        assert_eq!(c.fg, Color::Rgb(17, 17, 17));
                        assert!(!c.modifier.contains(Modifier::BOLD));
                    } else {
                        assert_eq!(c.bg, Color::Rgb(22, 22, 22))
                    }
                }
                if w > 50 {
                    assert_eq!(b[(17, 17)].fg, Color::Rgb(138, 138, 138));
                }
            }
            a.key(KeyEvent::new(Up, M::NONE))?;
            let mut t = Terminal::new(TestBackend::new(140, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            assert_eq!(b[(3, 21)].symbol(), "→");
            assert_eq!(b[(6, 22)].symbol(), "1");
            a.key(KeyEvent::new(Down, M::NONE))?;
            assert!(!a.options().iter().any(|(name, _)| *name == "archive"));
            a.key(KeyEvent::new(Char('o'), M::NONE))?;
            assert_eq!(a.options()[0].0, "open");
            a.key(KeyEvent::new(Tab, M::NONE))?;
            assert_eq!(a.draft(), "/open");
            a.process(press(Enter))?;
            assert!(a.mode == Archive);
            a.process(press(Esc))?;
            a.process(Event::Key(KeyEvent::new(Char('o'), M::CONTROL)))?;
            assert!(a.mode == Archive);
            Ok(())
        })
    }
    #[test]
    fn edit_cancel() {
        isolated("edit_cancel", || {
            let mut a = setup()?;
            write(&mut a, "original")?;
            a.command("tree")?;
            a.key(KeyEvent::new(Char('e'), M::NONE))?;
            a.editor = field("unsaved");
            let mut t = Terminal::new(TestBackend::new(80, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            assert!(
                (0..80)
                    .map(|x| b[(x, 17)].symbol())
                    .collect::<String>()
                    .contains("Esc cancel")
            );
            a.key(KeyEvent::new(Esc, M::NONE))?;
            assert!(a.draft().is_empty() && a.edit.is_null());
            assert_eq!(a.day.entries[0]["text"], "original");
            Ok(())
        })
    }
    #[test]
    fn wrap_shared_draft() {
        isolated("wrap_shared_draft", || {
            let mut a = setup()?;
            let text = "hello quiet world\nsecond  line";
            a.process(Event::Paste(text.into()))?;
            a.editor.move_cursor(CursorMove::Jump(0, 8));
            let mut t = Terminal::new(TestBackend::new(20, 24))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            let row = |y| (6..16).map(|x| b[(x, y)].symbol()).collect::<String>();
            assert_eq!(row(15).trim_end(), "hello");
            assert_eq!(row(16).trim_end(), "quiet");
            assert_eq!(row(17).trim_end(), "world");
            assert_eq!(t.get_cursor_position()?, (8, 16).into());
            a.process(press(Char('X')))?;
            let mut b = App::new(false)?;
            b.recover(None)?;
            let mut wide = Terminal::new(TestBackend::new(80, 24))?;
            wide.draw(|f| view::draw(f, &mut b))?;
            assert_eq!(b.editor.cursor(), (0, 9));
            assert_eq!(wide.get_cursor_position()?, (15, 18).into());
            b.process(press(Enter))?;
            assert_eq!(b.day.entries[0]["text"], "hello quXiet world\nsecond  line");
            Ok(())
        })
    }
    #[test]
    fn render() {
        isolated("render", || {
            let mut a = setup()?;
            write(&mut a, "first #tag")?;
            write(&mut a, "next")?;
            let mut t = Terminal::new(TestBackend::new(140, 32))?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            use ratatui::style::Color;
            assert_eq!(b[(24, 4)].symbol(), "f");
            assert_eq!(b[(1, 0)].fg, Color::Rgb(244, 244, 244));
            assert_eq!(b[(7, 0)].fg, Color::Rgb(214, 210, 204));
            assert_eq!(b[(24, 4)].bg, Color::Rgb(22, 22, 22));
            assert_eq!(b[(24, 4)].fg, Color::Rgb(214, 210, 204));
            assert_eq!(b[(24, 3)].fg, Color::Rgb(138, 138, 138));
            assert_eq!(b[(30, 4)].fg, Color::Rgb(189, 189, 189));
            assert_eq!(b[(24, 5)].symbol(), " ");
            assert_eq!(b[(24, 7)].symbol(), "n");
            assert_eq!(b[(1, 25)].symbol(), "┌");
            assert_eq!(b[(138, 29)].symbol(), "┘");
            a.command("tree")?;
            t.draw(|f| view::draw(f, &mut a))?;
            let b = t.backend().buffer();
            assert_eq!(b[(19, 12)].symbol(), "┌");
            assert_eq!(b[(19, 12)].fg, Color::Rgb(244, 244, 244));
            assert_eq!(b[(20, 13)].bg, Color::Rgb(74, 74, 74));
            assert_eq!(b[(20, 14)].bg, Color::Rgb(0, 0, 0));
            assert_eq!(b[(1, 0)].fg, Color::Rgb(58, 58, 58));
            assert_eq!(b[(1, 0)].bg, Color::Rgb(5, 5, 5));
            assert_eq!(b[(7, 0)].fg, Color::Rgb(51, 50, 48));
            for (w, h) in [(12, 8), (16, 9), (40, 16), (80, 24), (112, 34)] {
                let mut t = Terminal::new(TestBackend::new(w, h))?;
                for mode in [
                    Tree,
                    Archive,
                    Dir,
                    Tutorial(Page::Preview),
                    Tutorial(Page::Folder),
                    Write,
                    Label,
                    Delete,
                    Help,
                    Filter,
                ] {
                    a.mode = mode;
                    t.draw(|f| view::draw(f, &mut a))?;
                    let buffer = t.backend().buffer();
                    for cell in &buffer.content {
                        assert_ne!(cell.bg, Color::Reset, "unpainted background at {w}x{h}");
                        assert_ne!(cell.fg, Color::Reset, "terminal foreground at {w}x{h}");
                    }
                    if mode == Write {
                        assert_eq!(buffer[(0, h - 1)].bg, Color::Rgb(22, 22, 22));
                    }
                }
            }
            Ok(())
        })
    }
}
