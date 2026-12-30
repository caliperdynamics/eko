use crate::{
    config::{config_path, configured, days, lock, replace},
    store::{Day, date, strval, tags},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, rc::Rc};

const FILE: &str = "lists.jsonl";
// Legacy entry IDs can recur on different days. Each tag owns its own override.
type Key = (String, String, String);
type Records = BTreeMap<Key, Value>;

fn read(dir: &Path) -> Result<(Option<Vec<u8>>, Records)> {
    let path = dir.join(FILE);
    let mut records = Records::new();
    if !path.try_exists()? {
        return Ok((None, records));
    }
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular lists.jsonl file"
    );
    let bytes = fs::read(path)?;
    for (i, line) in std::str::from_utf8(&bytes)?.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(line)
            .with_context(|| format!("Cannot read lists.jsonl line {}", i + 1))?;
        let day = strval(&row["date"]);
        let id = strval(&row["entryId"]);
        let tag = strval(&row["tag"]);
        ensure!(
            row["schema"] == "eko/lists/v1"
                && date(day).is_ok()
                && !id.is_empty()
                && !tag.is_empty()
                && row["removed"].is_boolean()
                && (row.get("text").is_none() || row["text"].is_string()),
            "Invalid lists.jsonl line {}",
            i + 1
        );
        let key = (day.to_owned(), id.to_owned(), tag.to_owned());
        ensure!(
            records.insert(key, row).is_none(),
            "Duplicate lists.jsonl line {}",
            i + 1
        );
    }
    Ok((Some(bytes), records))
}

fn encode(records: &Records) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for record in records.values() {
        serde_json::to_writer(&mut bytes, record)?;
        bytes.push(b'\n');
    }
    Ok(bytes)
}

pub struct Item {
    pub time: String,
    original: Rc<str>,
    pub text: String,
    key: Key,
    saved: Option<Value>,
    order: usize,
}

impl Item {
    pub fn date(&self) -> &str {
        &self.key.0
    }
}

#[derive(Default)]
pub struct Group {
    pub active: Vec<Item>,
    pub removed: Vec<Item>,
}

#[derive(Default)]
pub struct Lists {
    pub groups: BTreeMap<String, Group>,
    pub tag: String,
    pub back: Option<usize>,
    pub removed: bool,
}

pub enum Change {
    Edit(String),
    Remove,
    Restore,
}

impl Lists {
    pub fn load(dir: &Path, tag: &str) -> Result<Self> {
        let mut lists = Self {
            tag: tag.into(),
            ..Self::default()
        };
        let (_, mut records) = read(dir)?;
        let mut order = 0;
        for day_name in days(dir)?.into_iter().rev() {
            let day = Day::load(dir, &day_name)?;
            for entry in day.entries.iter().rev() {
                let text = strval(&entry["text"]);
                let names = tags(text);
                if names.is_empty() || (!tag.is_empty() && !names.iter().any(|name| name == tag)) {
                    continue;
                }
                let original: Rc<str> = text.into();
                for name in names {
                    if !tag.is_empty() && tag != name {
                        continue;
                    }
                    let key = (
                        day_name.clone(),
                        strval(&entry["id"]).to_owned(),
                        name.clone(),
                    );
                    let saved = records.remove(&key);
                    let removed = saved.as_ref().is_some_and(|r| r["removed"] == true);
                    let item = Item {
                        time: strval(&entry["ts"]).get(11..16).unwrap_or("??:??").into(),
                        original: original.clone(),
                        text: saved
                            .as_ref()
                            .and_then(|r| r["text"].as_str())
                            .unwrap_or(text)
                            .into(),
                        key,
                        saved,
                        order,
                    };
                    let group = lists.groups.entry(name).or_default();
                    if removed {
                        group.removed.push(item)
                    } else {
                        group.active.push(item)
                    }
                }
                order += 1;
            }
        }
        Ok(lists)
    }

    pub fn items(&self) -> &[Item] {
        let Some(group) = self.groups.get(&self.tag) else {
            return &[];
        };
        if self.removed {
            &group.removed
        } else {
            &group.active
        }
    }

    pub fn change(&mut self, dir: &Path, index: usize, change: Change) -> Result<()> {
        let item = self.items().get(index).context("No list item selected")?;
        let (day, id, tag) = &item.key;
        let cfg = config_path()?;
        let _transfer = lock(&cfg.with_file_name(".eko-lists.lock"), false)?;
        let _migration = lock(&cfg.with_file_name(".eko-move.lock"), true)?;
        ensure!(
            configured()?.as_deref() == Some(dir),
            "Directory changed. Reopen Eko."
        );
        let _writer = lock(&dir.join(".lists.lock"), false)?;
        let _day = lock(&dir.join(format!(".{day}.lock")), true)?;
        let source = Day::load(dir, day)?;
        let current = source
            .positions
            .get(id)
            .map(|&i| strval(&source.entries[i]["text"]));
        let (bytes, mut records) = read(dir)?;
        ensure!(
            current == Some(item.original.as_ref())
                && records.get(&item.key) == item.saved.as_ref(),
            "Item changed elsewhere. Reopen the list."
        );
        let mut row = item.saved.clone().unwrap_or_else(|| {
            json!({
                "schema":"eko/lists/v1", "date":day, "entryId":id, "tag":tag, "removed":false
            })
        });
        match &change {
            Change::Edit(text) => {
                ensure!(!text.trim().is_empty(), "Enter text or press Esc to cancel");
                if *text == item.text {
                    return Ok(());
                }
                row["text"] = json!(text);
            }
            Change::Remove => row["removed"] = json!(true),
            Change::Restore => row["removed"] = json!(false),
        }
        // Restoring an unedited item needs no override.
        let saved = if row["removed"] == false && row.get("text").is_none() {
            records.remove(&item.key);
            None
        } else {
            records.insert(item.key.clone(), row.clone());
            Some(row)
        };
        replace(&dir.join(FILE), &encode(&records)?, bytes.as_deref())?;
        let group = self.groups.get_mut(&self.tag).unwrap();
        let (from, to) = if self.removed {
            (&mut group.removed, &mut group.active)
        } else {
            (&mut group.active, &mut group.removed)
        };
        from[index].saved = saved;
        if let Change::Edit(text) = change {
            from[index].text = text;
        } else {
            let moved = from.remove(index);
            let pos = to.partition_point(|other| other.order < moved.order);
            to.insert(pos, moved);
        }
        Ok(())
    }
}

// The shared core moves only daily journals. Stage list data separately and
// publish it only if the destination became active. Never delete the source.
pub fn with_transfer<T>(src: &Path, dst: &Path, apply: impl FnOnce() -> Result<T>) -> Result<T> {
    use std::io::Write;
    let _guard = lock(&config_path()?.with_file_name(".eko-lists.lock"), false)?;
    let (_, source) = read(src)?;
    if source.is_empty() || (dst.try_exists()? && src.canonicalize()? == dst.canonicalize()?) {
        return apply();
    }
    let (before, mut combined) = read(dst)?;
    for (key, value) in source {
        if let Some(existing) = combined.get(&key) {
            ensure!(
                *existing == value,
                "Conflicting lists.jsonl edits for #{} on {}",
                key.2,
                key.0
            );
        } else {
            combined.insert(key, value);
        }
    }
    fs::create_dir_all(dst)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dst)?;
    tmp.write_all(&encode(&combined)?)?;
    tmp.as_file().sync_all()?;
    let result = apply();
    if result.is_ok() || configured()?.as_deref() == Some(dst) {
        let path = dst.join(FILE);
        if let Some(old) = before {
            ensure!(
                fs::read(&path)? == old,
                "Destination lists changed. Source lists retained."
            );
            tmp.persist(&path)?;
        } else {
            tmp.persist_noclobber(&path)?;
        }
        crate::config::sync_dir(dst)?;
    }
    result
}
