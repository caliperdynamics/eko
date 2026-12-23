//! Private recovery data is never part of a journal scan or agent export.
use crate::{
    config::{config_path, replace, sync_dir},
    store::{Day, date, strval},
};
use anyhow::{Context, Result, ensure};
use chrono::Utc;
use serde_json::{Value as V, json};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

fn root() -> Result<PathBuf> {
    let config = config_path()?;
    let mut name = config
        .file_name()
        .context("Invalid config path")?
        .to_owned();
    name.push(".recovery");
    let dir = config.with_file_name(name);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&dir)?;
    Ok(dir)
}

fn files(extension: &str) -> Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for item in fs::read_dir(root()?)? {
        let item = item?;
        let path = item.path();
        if item.file_type()?.is_file()
            && path.extension().is_some_and(|x| x == extension)
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| Uuid::parse_str(s).is_ok())
        {
            paths.push(path);
        }
    }
    paths.sort_unstable_by(|a, b| b.cmp(a));
    Ok(paths)
}
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => sync_dir(path.parent().unwrap()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

// Only quarantine invalid contents. Read errors and journal mismatches
// must leave the original file in place for a later retry.
fn read_snapshot(path: &Path, bytes: &[u8], shared: bool) -> Result<Option<V>> {
    if let Ok(state) = serde_json::from_slice::<V>(bytes)
        && state["text"].is_string()
        && state["journal"].is_string()
        && date(strval(&state["date"])).is_ok()
        && date(strval(&state["source"])).is_ok()
        && (state["edit"].is_null() || (!shared && state["edit"]["id"].is_string()))
        && (!shared || Uuid::parse_str(strval(&state["id"])).is_ok())
    {
        return Ok(Some(state));
    }
    let backup = path.with_extension(format!("{}.corrupt", Uuid::now_v7()));
    fs::rename(path, backup).context("Cannot set aside damaged draft")?;
    sync_dir(path.parent().unwrap())?;
    Ok(None)
}

// Lock the replacement before publishing it. Another terminal can only claim
// a snapshot once its owner exits, even across atomic file replacement.
#[derive(Default)]
pub struct Draft {
    owned: Option<(PathBuf, File)>,
    last: V,
    pending_sync: bool,
    pub blocked: Option<String>,
    pub quarantined: bool,
}
impl Draft {
    pub fn id(&self) -> Option<&str> {
        self.owned.as_ref()?.0.file_stem()?.to_str()
    }
    pub fn claim(&mut self, preferred: Option<&str>) -> Result<Option<V>> {
        ensure!(self.owned.is_none(), "Already editing a draft");
        self.blocked = None;
        let mut paths = files("draft")?;
        paths.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
        for p in paths {
            if preferred.is_some_and(|id| p.file_stem().unwrap() != id) {
                continue;
            }
            let file = match File::options().read(true).write(true).open(&p) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            match file.try_lock() {
                Ok(()) => {}
                Err(fs::TryLockError::WouldBlock) => {
                    if self.blocked.is_none() {
                        self.blocked = p.file_stem().and_then(|id| id.to_str()).map(str::to_owned);
                    }
                    continue;
                }
                Err(fs::TryLockError::Error(e)) => return Err(e.into()),
            }
            // A waiting reader might have opened the previous inode.
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if !p
                    .metadata()
                    .is_ok_and(|m| file.metadata().is_ok_and(|f| f.ino() == m.ino()))
                {
                    if self.blocked.is_none() {
                        self.blocked = p.file_stem().and_then(|id| id.to_str()).map(str::to_owned);
                    }
                    continue;
                }
            }
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut &file, &mut bytes)?;
            let Some(v) = read_snapshot(&p, &bytes, false)? else {
                self.quarantined = true;
                continue;
            };
            self.blocked = None;
            self.owned = Some((p, file));
            self.last = v.clone();
            return Ok(Some(v));
        }
        Ok(None)
    }
    // Publish each changed draft atomically. Batch disk barriers on the UI
    // timer so a slow full sync never runs once per keystroke.
    pub fn flush(&mut self) -> Result<()> {
        if self.pending_sync
            && let Some((p, f)) = &self.owned
        {
            f.sync_all()?;
            sync_dir(p.parent().unwrap())?;
            self.pending_sync = false;
        }
        Ok(())
    }
    pub fn save(&mut self, state: V) -> Result<()> {
        if state == self.last {
            return Ok(());
        }
        if state.is_null() {
            if let Some((p, _)) = &self.owned {
                remove(p)?
            }
            self.owned = None;
        } else {
            let dir = root()?;
            let path = self
                .owned
                .as_ref()
                .map(|(p, _)| p.clone())
                .unwrap_or_else(|| dir.join(format!("{}.draft", Uuid::now_v7())));
            let mut tmp = NamedTempFile::new_in(&dir)?;
            tmp.as_file().lock()?;
            writeln!(tmp, "{state}")?;

            let file = tmp.persist(&path)?;
            self.owned = Some((path, file));
            self.pending_sync = true;
        }
        self.last = state;
        Ok(())
    }
}

// Ordinary writing has one durable snapshot per config. Serialize the entire
// read -> apply one input event -> publish (or append and clear) operation.
// The lock is on a stable sibling, never the inode replaced by rename.
pub struct Shared {
    _lock: File,
    path: PathBuf,
}
impl Shared {
    pub fn acquire() -> Result<Self> {
        let dir = root()?;
        let guard = crate::config::lock(&dir.join("writing.lock"), false)?;
        Ok(Self {
            _lock: guard,
            path: dir.join("writing.json"),
        })
    }
    // A missing file means the draft was cleared. None means damage,
    // in which case a live terminal can republish its in-memory copy.
    pub fn read(&self) -> Result<Option<V>> {
        match fs::read(&self.path) {
            Ok(bytes) => read_snapshot(&self.path, &bytes, true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(V::Null)),
            Err(e) => Err(e.into()),
        }
    }
    pub fn publish(&self, state: &V) -> Result<Option<File>> {
        if state.is_null() {
            remove(&self.path)?;
            return Ok(None);
        }
        let mut tmp = NamedTempFile::new_in(self.path.parent().unwrap())?;
        writeln!(tmp, "{state}")?;
        Ok(Some(tmp.persist(&self.path)?))
    }
    pub fn flush(file: &File) -> Result<()> {
        file.sync_all()?;
        sync_dir(&root()?)
    }
}

const RETENTION: i64 = 30 * 24 * 60 * 60;
pub struct Deleted {
    path: PathBuf,
    pub data: V,
}
impl Deleted {
    pub fn day(&self) -> &str {
        strval(&self.data["date"])
    }
    pub fn remaining_days(&self) -> i64 {
        let expires = self.data["deleted"]
            .as_i64()
            .unwrap_or_default()
            .saturating_add(RETENTION);
        let seconds = expires
            .saturating_sub(Utc::now().timestamp())
            .clamp(0, RETENTION);
        (seconds + 86399) / 86400
    }
    fn expired(&self) -> bool {
        self.remaining_days() == 0
    }
    pub fn discard(&self) -> Result<()> {
        remove(&self.path)
    }
    pub fn list() -> Result<Vec<Self>> {
        let mut out = vec![];
        for path in files("trash")? {
            let data: V = match fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            ensure!(
                data["deleted"].is_i64() && data["entry"]["type"] == "entry",
                "Invalid trash record"
            );
            let item = Self { path, data };
            if item.expired() {
                item.discard()?
            } else {
                out.push(item)
            }
        }
        Ok(out)
    }
    pub fn backup(day: &Day, entry: &V) -> Result<Self> {
        let key = &entry["id"];
        let mut labels = vec![];
        let mut children = vec![];
        let mut cursors = vec![];
        let mut ordinal = 0;
        let mut position = 0;
        let mut preceding = vec![];
        for (i, line) in day.raw.split(|b| *b == b'\n').enumerate() {
            if line.trim_ascii().is_empty() {
                continue;
            }
            let v: V = serde_json::from_slice(line)?;
            match strval(&v["type"]) {
                "entry" if v["id"] == *key => position = i,
                "entry" if position == 0 => preceding.push(v["id"].clone()),
                "entry" if v["parentId"] == *key => children.push(v["id"].clone()),
                "label" if v["targetId"] == *key => labels.push(v),
                "cursor" => {
                    if v["leafId"] == *key {
                        cursors.push(json!([ordinal, v["ts"]]))
                    }
                    ordinal += 1
                }
                _ => {}
            }
        }
        // The parent may already be in trash. Remember the missing links
        // so restoring the parent before this child still repairs the chain.
        let mut ancestors = vec![];
        let mut child = key.clone();
        let mut pending = Self::list()?;
        pending.retain(|item| {
            item.day() == day.date && item.data["createdAt"] == day.header["createdAt"]
        });
        while let Some(i) = pending.iter().position(|item| {
            item.data["children"]
                .as_array()
                .is_some_and(|ids| ids.contains(&child))
        }) {
            child = pending.swap_remove(i).data["entry"]["id"].clone();
            ancestors.push(child.clone());
        }
        let data = json!({
            "ancestors":ancestors,
            "date":day.date,"createdAt":day.header["createdAt"],"deleted":Utc::now().timestamp(),
            "entry":entry,"position":position,"preceding":preceding,"labels":labels,"children":children,"cursors":cursors
        });
        let path = root()?.join(format!("{}.trash", Uuid::now_v7()));
        replace(&path, &serde_json::to_vec(&data)?, None)?;
        Ok(Self { path, data })
    }
    // Merge only this deletion's changes. Never replace a journal with a
    // snapshot of the whole day, which would undo subsequent writing.
    pub fn restore(&self, day: &Day, path: &Path) -> Result<Day> {
        ensure!(
            !self.expired() && self.path.try_exists()?,
            "Trash item expired or already restored"
        );
        let v = &self.data;
        ensure!(
            self.day() == day.date && v["createdAt"] == day.header["createdAt"],
            "Original journal changed"
        );
        let mut entry = v["entry"].clone();
        if let Some(restored) = v["ancestors"]
            .as_array()
            .and_then(|ids| ids.iter().find(|id| day.positions.contains_key(strval(id))))
        {
            entry["parentId"] = restored.clone();
        }
        let key = strval(&entry["id"]);
        ensure!(!day.positions.contains_key(key), "Entry already exists");
        let parent = &entry["parentId"];
        ensure!(
            parent.is_null() || day.positions.contains_key(strval(parent)),
            "Restore the parent entry first"
        );
        let children = v["children"].as_array().context("Invalid children")?;
        let cursors = v["cursors"].as_array().context("Invalid cursors")?;
        let mut pos = v["position"].as_u64().context("Missing entry position")? as usize;
        let preceding = v["preceding"].as_array().context("Invalid entry order")?;
        let mut lines = vec![];
        let mut ordinal = 0;
        let mut first_child = None;
        for line in day.raw.split_inclusive(|b| *b == b'\n') {
            if !line.trim_ascii().is_empty() {
                let mut r: V = serde_json::from_slice(line)?;
                if r["type"] == "entry" {
                    // Other deletes and restores can shift line numbers. Preserve
                    // relative order even if the adjacent entries have changed.
                    if preceding.contains(&r["id"]) || r["id"] == *parent {
                        pos = pos.max(lines.len() + 1)
                    } else {
                        pos = pos.min(lines.len())
                    }
                }
                if r["type"] == "entry"
                    && children.contains(&r["id"])
                    && (r["parentId"] == *parent || r["parentId"] == v["entry"]["parentId"])
                {
                    first_child.get_or_insert(lines.len());
                    r["parentId"] = json!(key);
                    lines.push(format!("{r}\n").into_bytes());
                    continue;
                }
                if r["type"] == "cursor" {
                    let restore = cursors.contains(&json!([ordinal, r["ts"]]))
                        && (r["leafId"] == *parent || r["leafId"] == v["entry"]["parentId"]);
                    ordinal += 1;
                    if restore {
                        pos = pos.min(lines.len());
                        r["leafId"] = json!(key);
                        lines.push(format!("{r}\n").into_bytes());
                        continue;
                    }
                }
            }
            lines.push(line.to_vec())
        }
        pos = pos.min(first_child.unwrap_or(lines.len()));
        let mut insert = format!("{entry}\n").into_bytes();
        for label in v["labels"].as_array().context("Invalid labels")? {
            writeln!(insert, "{label}")?
        }
        if pos > 0 && !lines[pos - 1].ends_with(b"\n") {
            insert.insert(0, b'\n')
        }
        lines.insert(pos, insert);
        let result = Day::parse(self.day(), lines.concat());
        ensure!(
            result.issues.is_empty() && result.positions.contains_key(key),
            "Cannot restore without a conflict"
        );
        replace(path, &result.raw, Some(&day.raw))?;
        self.discard()?;
        Ok(result)
    }
}
