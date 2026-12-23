//! Paths pasted into the TUI have not passed through a shell.
use crate::{
    config::*,
    recovery::Shared,
    store::{Day, today},
};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const CLOUD: &str = "Library/Mobile Documents/com~apple~CloudDocs";
const ESCAPED_CLOUD: &str = r"Library/Mobile\ Documents/com~apple~CloudDocs";

pub fn input(s: &str) -> Result<PathBuf> {
    let s = s.trim();
    let s = ['\'', '"']
        .into_iter()
        .find_map(|q| s.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(s);
    let path = expand(&s.replace(r"\ ", " "))?;
    if let Some(home) = env::var_os("HOME") {
        let cloud = Path::new(&home).join(CLOUD);
        if path.starts_with(&cloud) {
            ensure!(
                cloud.is_dir(),
                "iCloud Drive is unavailable. Check Finder first."
            );
        }
    }
    Ok(path)
}

pub fn display(path: &Path) -> String {
    if let Some(home) = env::var_os("HOME")
        && let Ok(rel) = path.strip_prefix(home)
    {
        if let Ok(tail) = rel.strip_prefix(CLOUD) {
            return Path::new("iCloud Drive")
                .join(tail)
                .display()
                .to_string()
                .trim_end_matches('/')
                .into();
        }
        return format!("~/{}", rel.display());
    }
    path.display().to_string()
}

// Restrict legacy repair to the exact macOS iCloud prefix. Never move files
// or redirect a populated journal just because a path includes a backslash.
pub fn corrected(path: &Path) -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let tail = path.strip_prefix(home.join(ESCAPED_CLOUD)).ok()?;
    Some(home.join(CLOUD).join(tail.to_str()?.replace(r"\ ", " ")))
}

pub fn reconnect(from: &Path, to: &Path) -> Result<()> {
    ensure!(
        to.is_dir(),
        "iCloud folder unavailable. Check /change-directory."
    );
    let cfg = config_path()?;
    let channel = Shared::acquire()?;
    let _guard = lock(
        &cfg.parent()
            .context("No config directory")?
            .join(".eko-move.lock"),
        false,
    )?;
    let bytes = fs::read(&cfg)?;
    ensure!(
        configured()?.as_deref() == Some(from),
        "Directory changed. Reopen Eko."
    );
    let mut recovery = cfg.file_name().context("Missing config name")?.to_owned();
    recovery.push(".recovery");
    for entry in fs::read_dir(cfg.with_file_name(recovery))? {
        let path = entry?.path();
        ensure!(
            path.extension().is_none_or(|ext| ext != "draft"),
            "Recover drafts before switching to iCloud with /change-directory."
        );
    }
    ensure!(
        channel.read()? == Some(serde_json::Value::Null),
        "Finish your draft, then use /change-directory for iCloud."
    );
    for date in days(from)? {
        let day = Day::load(from, &date)?;
        ensure!(
            day.issues.is_empty()
                && day.entries.is_empty()
                && day.header.get("continuedFrom").is_none(),
            "Local journal has data. Use /change-directory to review iCloud."
        );
    }
    ensure!(
        !days(to)?.is_empty(),
        "No downloaded iCloud journals. Check Finder and /change-directory."
    );
    let date = today();
    ensure!(
        !to.join(format!(".{date}.jsonl.icloud")).try_exists()?,
        "Download today's journal in Finder and reopen Eko."
    );
    let mut config: serde_json::Value = serde_json::from_slice(&bytes)?;
    config["journalDir"] = serde_json::json!(to);
    replace(&cfg, &serde_json::to_vec_pretty(&config)?, Some(&bytes))
}

#[derive(Default)]
pub struct Browser {
    pub path: PathBuf,
    pub rows: Vec<(String, PathBuf)>,
    pub cursor: usize,
    pub hidden: bool,
}

impl Browser {
    // Read only the visible level. Opening or highlighting folders never creates files.
    pub fn open(&mut self, path: PathBuf, hidden: bool) -> Result<()> {
        let mut children = Vec::new();
        for item in
            fs::read_dir(&path).with_context(|| format!("Cannot open {}", display(&path)))?
        {
            let item = item?;
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if (!hidden && name.starts_with('.')) || name.contains(char::is_control) {
                continue;
            }
            let kind = item.file_type()?;
            if kind.is_dir() || (kind.is_symlink() && item.path().is_dir()) {
                children.push((name, item.path()));
            }
        }
        children.sort_by_cached_key(|(name, _)| name.to_lowercase());
        let mut rows = vec![("Use this folder".into(), path.clone())];
        if let Some(parent) = path.parent() {
            rows.push(("..".into(), parent.into()));
        }
        if let Some(home) = env::var_os("HOME") {
            let home = PathBuf::from(home);
            for (label, target) in [("Home", home.clone()), ("iCloud Drive", home.join(CLOUD))] {
                if target != path && target.is_dir() && !rows.iter().any(|(_, p)| p == &target) {
                    rows.push((format!("{label}  ·  shortcut"), target));
                }
            }
        }
        rows.extend(
            children
                .into_iter()
                .map(|(name, target)| (format!("{name}/"), target)),
        );
        let cursor = if self.path.parent() == Some(&path) {
            rows.iter().position(|(_, p)| p == &self.path).unwrap_or(0)
        } else {
            0
        };
        *self = Self {
            path,
            rows,
            cursor,
            hidden,
        };
        Ok(())
    }
}
