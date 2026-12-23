use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub fn expand(input: &str) -> Result<PathBuf> {
    let s = input.trim();
    ensure!(!s.is_empty(), "Empty directory");
    let path = if s == "~" || s.starts_with("~/") {
        PathBuf::from(env::var("HOME")?).join(s.get(2..).unwrap_or(""))
    } else {
        s.into()
    };
    Ok(std::path::absolute(path)?)
}
pub fn config_path() -> Result<PathBuf> {
    if let Some(p) = env::var_os("EKO_CONFIG_PATH") {
        return Ok(std::path::absolute(p)?);
    }
    Ok(match env::var_os("XDG_CONFIG_HOME") {
        Some(p) => PathBuf::from(p),
        None => expand("~/.config")?,
    }
    .join("eko/config.json"))
}
pub fn configured() -> Result<Option<PathBuf>> {
    let p = config_path()?;
    if !p.try_exists()? {
        return Ok(None);
    }
    let cfg: Value = serde_json::from_slice(&fs::read(p)?)?;
    Ok(Some(expand(
        cfg["journalDir"].as_str().context("Missing journalDir")?,
    )?))
}
pub fn days(dir: &Path) -> Result<Vec<String>> {
    let mut out = vec![];
    for file in fs::read_dir(dir)? {
        let file = file?;
        if let Some(name) = file
            .file_name()
            .to_str()
            .and_then(|s| s.strip_suffix(".jsonl"))
            && name.len() == 10
            && name.bytes().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
            && file.file_type()?.is_file()
        {
            out.push(name.to_owned())
        }
    }
    out.sort();
    Ok(out)
}
pub fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)?.sync_all()?;
    Ok(())
}
pub fn replace(path: &Path, data: &[u8], expected: Option<&[u8]>) -> Result<()> {
    let dir = path.parent().context("No parent")?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    if let Some(bytes) = expected {
        ensure!(
            fs::read(path)? == bytes,
            "Journal changed externally. Retry."
        )
    }
    tmp.persist(path)?;
    sync_dir(dir)
}
pub fn lock(path: &Path, shared: bool) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if shared {
        file.lock_shared()?
    } else {
        file.lock()?
    }
    Ok(file)
}
pub fn migrate(from: Option<&Path>, to: &Path) -> Result<usize> {
    let cfg = config_path()?;
    let parent = cfg.parent().unwrap();
    fs::create_dir_all(parent)?;
    let _guard = lock(&parent.join(".eko-move.lock"), false)?;
    ensure!(
        configured()?.as_deref() == from,
        "Journal directory changed. Reopen Eko."
    );
    fs::create_dir_all(to)?;
    let mut staged = vec![];
    if let Some(src) = from
        && src.canonicalize()? != to.canonicalize()?
    {
        let names = days(src)?;
        for d in &names {
            ensure!(
                to.join(format!("{d}.jsonl")).symlink_metadata().is_err(),
                "Collision on {d}.jsonl"
            )
        }
        // Keep originals until every verified copy and the new config are durable.
        for d in names {
            let name = format!("{d}.jsonl");
            let mut tmp = NamedTempFile::new_in(to)?;
            let source = src.join(&name);
            let bytes = std::io::copy(&mut File::open(&source)?, &mut tmp)?;
            tmp.as_file().sync_all()?;
            ensure!(
                bytes == source.metadata()?.len() && bytes == tmp.as_file().metadata()?.len(),
                "Copy failed for {name}"
            );
            staged.push((source, to.join(name), tmp.into_temp_path()));
        }
    }
    let mut copied = vec![];
    for (src, dst, temp) in staged {
        temp.persist_noclobber(&dst)?;
        copied.push((src, dst));
    }
    sync_dir(to)?;
    replace(
        &cfg,
        format!("{}\n", json!({"version":1,"journalDir":to})).as_bytes(),
        None,
    )?;
    for (src, dst) in &copied {
        ensure!(
            fs::read(src)? == fs::read(dst)?,
            "Source changed, kept both copies"
        );
        fs::remove_file(src)?;
    }
    if let Some(src) = from {
        sync_dir(src)?
    }
    Ok(copied.len())
}
