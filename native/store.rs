use crate::config::*;
use crate::recovery::Deleted;
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local, NaiveDate};
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::Path,
    sync::LazyLock,
};
use uuid::Uuid;

pub fn today() -> String {
    Local::now().date_naive().to_string()
}
pub fn stamp() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}
pub fn date(d: &str) -> Result<NaiveDate> {
    let n = NaiveDate::parse_from_str(d, "%Y-%m-%d")?;
    ensure!(n.to_string() == d, "Invalid date");
    Ok(n)
}
pub fn tags(s: &str) -> Vec<String> {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?:^|[\s(])#([a-zA-Z0-9][a-zA-Z0-9/_-]*)").unwrap());
    let mut seen = HashSet::new();
    RE.captures_iter(s)
        .map(|c| c[1].to_ascii_lowercase())
        .filter(|s| seen.insert(s.clone()))
        .collect()
}
pub fn strval(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
fn timestamp(v: &V) -> bool {
    DateTime::parse_from_rfc3339(strval(v)).is_ok()
}
fn id(v: &V) -> bool {
    !strval(v).trim().is_empty()
}
fn validate(v: &V, n: usize, d: &str) -> Result<()> {
    if v["type"] == "day" {
        ensure!(
            n == 1
                && v["schema"] == "eko/v1"
                && v["date"] == d
                && timestamp(&v["createdAt"])
                && v["tz"].is_string(),
            "Invalid or unsupported day header"
        );
        if let Some(c) = v.get("continuedFrom") {
            let day = strval(&c["date"]);
            date(day)?;
            ensure!(
                c["file"] == format!("{day}.jsonl")
                    && c.get("entryId").is_some()
                    && (c["entryId"].is_null() || id(&c["entryId"])),
                "Invalid continuation"
            );
        }
        return Ok(());
    }
    ensure!(timestamp(&v["ts"]), "Invalid timestamp");
    match strval(&v["type"]) {
        "entry" => {
            ensure!(
                id(&v["id"])
                    && v["text"].is_string()
                    && v.get("parentId").is_some()
                    && (v["parentId"].is_null() || id(&v["parentId"]))
                    && v["tags"]
                        .as_array()
                        .is_some_and(|a| a.iter().all(V::is_string)),
                "Invalid entry"
            );
            if let Some(t) = v.get("editedAt") {
                ensure!(timestamp(t), "Invalid edit time")
            }
            if let Some(h) = v.get("history") {
                ensure!(
                    h.as_array().is_some_and(|a| a
                        .iter()
                        .all(|x| timestamp(&x["ts"]) && x["text"].is_string())),
                    "Invalid history"
                )
            }
        }
        "label" => ensure!(
            id(&v["id"]) && id(&v["targetId"]) && v["label"].is_string(),
            "Invalid label"
        ),
        "cursor" => ensure!(
            v.get("leafId").is_some() && (v["leafId"].is_null() || id(&v["leafId"])),
            "Invalid cursor"
        ),
        _ => bail!("Unknown record type"),
    }
    Ok(())
}

#[derive(Default)]
pub struct Day {
    pub date: String,
    pub header: V,
    pub entries: Vec<V>,
    pub labels: HashMap<String, String>,
    pub leaf: V,
    pub issues: Vec<V>,
    pub raw: Vec<u8>,
    pub positions: HashMap<String, usize>,
    pub children: HashMap<String, Vec<usize>>,
}
impl Day {
    pub fn load(dir: &Path, d: &str) -> Result<Self> {
        date(d)?;
        Ok(Self::parse(d, fs::read(dir.join(format!("{d}.jsonl")))?))
    }
    fn issue(&mut self, n: usize, msg: &str) {
        self.issues
            .push(json!({"date":self.date,"line":n,"message":msg}))
    }
    pub fn parse(d: &str, raw: Vec<u8>) -> Self {
        let mut day = Day {
            date: d.into(),
            ..Default::default()
        };
        let mut ids = HashSet::new();
        for (i, line) in raw.split(|b| *b == b'\n').enumerate() {
            let n = i + 1;
            if line.trim_ascii().is_empty() {
                continue;
            }
            let v: V = match serde_json::from_slice(line) {
                Ok(v) => v,
                Err(_) => {
                    day.issue(n, "Malformed JSON");
                    continue;
                }
            };
            if let Err(e) = validate(&v, n, d) {
                day.issue(n, &e.to_string());
                continue;
            }
            let key = strval(&v["id"]).to_owned();
            if !key.is_empty() && !ids.insert(key.clone()) {
                day.issue(n, "Duplicate ID");
                continue;
            }
            match strval(&v["type"]) {
                "day" => day.header = v,
                "entry" => {
                    let mut parent = strval(&v["parentId"]);
                    if !parent.is_empty() && !day.positions.contains_key(parent) {
                        day.issue(n, "Missing or forward parent");
                        parent = ""
                    }
                    if v["tags"] != json!(tags(strval(&v["text"]))) {
                        day.issue(n, "Tags disagree with text")
                    }
                    let pos = day.entries.len();
                    day.children.entry(parent.into()).or_default().push(pos);
                    day.positions.insert(key, pos);
                    day.leaf = v["id"].clone();
                    day.entries.push(v)
                }
                "label" => {
                    let target = strval(&v["targetId"]);
                    if !day.positions.contains_key(target) {
                        day.issue(n, "Missing label target")
                    }
                    let label = strval(&v["label"]).trim();
                    if label.is_empty() {
                        day.labels.remove(target);
                    } else {
                        day.labels.insert(target.into(), label.into());
                    }
                }
                "cursor" => {
                    if v["leafId"].is_null() || day.positions.contains_key(strval(&v["leafId"])) {
                        day.leaf = v["leafId"].clone()
                    } else {
                        day.issue(n, "Missing cursor target")
                    }
                }
                _ => unreachable!(),
            }
        }
        if day.header.is_null() {
            day.issue(1, "Missing day header")
        }
        day.raw = raw;
        day
    }
    pub fn active(&self) -> Vec<usize> {
        let mut path = vec![];
        let mut current = strval(&self.leaf);
        while let Some(&i) = self.positions.get(current) {
            if path.last().is_some_and(|&last| last <= i) {
                break;
            }
            path.push(i);
            current = strval(&self.entries[i]["parentId"]);
        }
        path.reverse();
        path
    }
    pub fn branches(&self) -> usize {
        let revised: HashSet<_> = self
            .entries
            .iter()
            .filter_map(|e| e["revises"].as_str())
            .collect();
        self.entries
            .iter()
            .filter(|e| {
                let k = strval(&e["id"]);
                !self.children.contains_key(k) && !revised.contains(k)
            })
            .count()
            .max(usize::from(!self.entries.is_empty()))
    }
    pub fn caption(&self, root: usize) -> &str {
        let own = self.label(root);
        if !own.is_empty() {
            return own;
        }
        let mut found = "";
        let mut todo = vec![root];
        while let Some(i) = todo.pop() {
            let label = self.label(i);
            if !label.is_empty() {
                if !found.is_empty() {
                    return "";
                }
                found = label
            }
            if let Some(children) = self.children.get(strval(&self.entries[i]["id"])) {
                todo.extend(children.iter().copied());
            }
        }
        found
    }
    pub fn label(&self, i: usize) -> &str {
        self.labels
            .get(strval(&self.entries[i]["id"]))
            .map_or("", String::as_str)
    }
}
pub enum Op<'a> {
    Open,
    Append(&'a str),
    Commit(&'a str, &'a str),
    Cursor(&'a str),
    Label(&'a str, &'a str),
    Edit(&'a str, &'a V, &'a str),
    Delete(&'a str, &'a V),
    Restore(&'a Deleted),
}
pub fn update(dir: &Path, d: &str, op: Op, continuation: Option<V>) -> Result<Day> {
    date(d)?;
    let cfg = config_path()?;
    let _migration = lock(&cfg.parent().unwrap().join(".eko-move.lock"), true)?;
    ensure!(
        configured()?.as_deref() == Some(dir),
        "Journal directory changed. Reopen Eko."
    );
    let _writer = lock(&dir.join(format!(".{d}.lock")), false)?;
    ensure!(
        d == today() || matches!(op, Op::Edit(..) | Op::Restore(_)),
        "Read only"
    );
    let file = dir.join(format!("{d}.jsonl"));
    let ts = stamp();
    if !file.try_exists()? || file.metadata()?.len() == 0 {
        ensure!(
            matches!(op, Op::Open | Op::Append(_) | Op::Commit(..)),
            "Journal missing"
        );
        let mut header =
            json!({"type":"day","schema":"eko/v1","createdAt":ts,"tz":&ts[19..],"date":d});
        if let Some(c) = &continuation {
            header["continuedFrom"] = c.clone()
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(tmp, "{header}")?;
        tmp.as_file().sync_all()?;
        if file.try_exists()? {
            ensure!(file.metadata()?.len() == 0, "Journal changed");
            tmp.persist(&file)?;
        } else {
            tmp.persist_noclobber(&file)?;
        }
        sync_dir(dir)?;
    }
    let mut day = Day::load(dir, d)?;
    // Another open terminal may have created today's header at midnight.
    // Preserve the first continuation without replacing any existing link.
    if let Some(link) = continuation
        && day.header.get("continuedFrom").is_none()
        && day.issues.is_empty()
    {
        day.header["continuedFrom"] = link;
        let mut bytes = format!("{}\n", day.header).into_bytes();
        if let Some(end) = day.raw.iter().position(|b| *b == b'\n') {
            bytes.extend(&day.raw[end + 1..])
        }
        replace(&file, &bytes, Some(&day.raw))?;
        day.raw = bytes;
    }
    if matches!(op, Op::Open) {
        return Ok(day);
    }
    ensure!(
        day.issues.is_empty(),
        "Journal needs attention. Run eko doctor"
    );
    let lookup = |key: &str| {
        day.positions
            .get(key)
            .map(|i| &day.entries[*i])
            .context("Entry disappeared")
    };
    let record = match op {
        Op::Open => unreachable!(),
        Op::Restore(item) => return item.restore(&day, &file),
        Op::Append(text) | Op::Commit(text, _) => {
            let id = if let Op::Commit(_, id) = op {
                if let Some(&i) = day.positions.get(id) {
                    ensure!(
                        day.entries[i]["text"] == text,
                        "Draft already saved with different text"
                    );
                    return Ok(day);
                }
                id.to_owned()
            } else {
                Uuid::now_v7().to_string()
            };
            json!({"type":"entry","id":id,"ts":ts,"parentId":day.leaf,"text":text,"tags":tags(text)})
        }
        Op::Label(key, label) => {
            lookup(key)?;
            json!({"type":"label","id":Uuid::now_v7().to_string(),"ts":ts,"targetId":key,"label":label.trim()})
        }
        Op::Cursor(key) => {
            lookup(key)?;
            if day.leaf == key {
                return Ok(day);
            }
            json!({"type":"cursor","ts":ts,"leafId":key})
        }
        Op::Edit(key, original, _) | Op::Delete(key, original) => {
            let current = lookup(key)?;
            ensure!(
                current == original,
                "Entry changed externally. Draft preserved."
            );
            let mut out = Vec::new();
            for line in day.raw.split_inclusive(|b| *b == b'\n') {
                if line.trim_ascii().is_empty() {
                    out.extend(line);
                    continue;
                }
                let mut v: V = serde_json::from_slice(line)?;
                if v["type"] == "entry" && v["id"] == key {
                    let Op::Edit(_, _, text) = op else { continue };
                    if v["text"] == text {
                        return Ok(day);
                    }
                    let prior =
                        json!({"text":v["text"],"ts":v.get("editedAt").unwrap_or(&v["ts"])});
                    if v.get("history").is_none() {
                        v["history"] = json!([])
                    }
                    v["history"].as_array_mut().unwrap().push(prior);
                    v["text"] = json!(text);
                    v["editedAt"] = json!(ts);
                    v["tags"] = json!(tags(text));
                } else if matches!(op, Op::Delete(..))
                    && v["type"] == "label"
                    && v["targetId"] == key
                {
                    continue;
                } else if matches!(op, Op::Delete(..))
                    && v["type"] == "entry"
                    && v["parentId"] == key
                {
                    v["parentId"] = current["parentId"].clone()
                } else if matches!(op, Op::Delete(..))
                    && v["type"] == "cursor"
                    && v["leafId"] == key
                {
                    v["leafId"] = current["parentId"].clone()
                } else {
                    out.extend(line);
                    continue;
                }
                writeln!(out, "{v}")?;
            }
            // Write the recovery record before the destructive rename.
            let backup = if matches!(op, Op::Delete(..)) {
                Some(Deleted::backup(&day, current)?)
            } else {
                None
            };
            if let Err(err) = replace(&file, &out, Some(&day.raw)) {
                if let Some(item) = backup
                    && fs::read(&file).is_ok_and(|raw| raw == day.raw)
                {
                    item.discard()?
                }
                return Err(err);
            }
            return Ok(Day::parse(d, out));
        }
    };
    let mut f = fs::OpenOptions::new().append(true).open(&file)?;
    ensure!(
        fs::read(&file)? == day.raw,
        "Journal changed externally. Retry."
    );
    let prefix = if day.raw.ends_with(b"\n") { "" } else { "\n" };
    let data = format!("{prefix}{record}\n");
    f.write_all(data.as_bytes())?;
    f.sync_all()?;
    let mut raw = day.raw;
    raw.extend(data.as_bytes());
    Ok(Day::parse(d, raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_records() {
        let d = "2026-01-01";
        let ts = "2026-01-01T09:00:00+05:30";
        let entry =
            json!({"type":"entry","ts":ts,"id":"aabbccdd","parentId":null,"text":"A","tags":[]});
        let lines = [
            json!({"type":"day","schema":"eko/v1","date":d,"tz":"+05:30","createdAt":ts}),
            entry.clone(),
            entry,
            json!({"type":"cursor","leafId":"bad","ts":ts}),
            json!({"type":"label","id":"key","targetId":"bad","ts":ts,"label":"label"}),
            json!({"type":"entry","ts":ts,"id":"orphan","parentId":"orphan","text":"B","tags":[]}),
            json!({"type":"entry","ts":"invalid"}),
        ];
        let raw = lines
            .iter()
            .map(V::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n{";
        let day = Day::parse(d, raw.as_bytes().to_vec());
        assert_eq!(
            day.issues
                .iter()
                .map(|v| v["line"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            vec![3, 4, 5, 6, 7, 8]
        );
        assert_eq!(day.active(), vec![1]);
        assert_eq!(day.raw, raw.as_bytes());
    }
    #[test]
    fn tags_and_dates() {
        assert_eq!(
            tags("#Hi (#hi) #deep/work https://x/#skip"),
            ["hi", "deep/work"]
        );
        assert!(date("2026-02-29").is_err());
        assert!(date("2024-02-29").is_ok());
        assert!(crate::range("2026-12-10..2026-12-01").unwrap().0 == "2026-12-01");
    }
}
