use anyhow::{Context, Result, bail};
use std::{
    io::{ErrorKind, Write},
    process::{Command, Stdio},
};

// Send only the entry body through stdin, never through argv or a shell.
pub fn copy(text: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    let tools: &[(&str, &[&str])] = &[("pbcopy", &[])];
    #[cfg(not(target_os = "macos"))]
    let tools: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];

    for (tool, args) in tools {
        let mut child = match Command::new(tool)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e).context("Cannot start clipboard helper"),
        };
        let result = child.stdin.take().unwrap().write_all(text.as_bytes());
        if child.wait()?.success() {
            result.context("Could not write to clipboard")?;
            return Ok(());
        }
    }
    #[cfg(target_os = "macos")]
    bail!("Copy failed · pbcopy unavailable");
    #[cfg(not(target_os = "macos"))]
    bail!("Copy failed · check wl-copy, xclip or xsel");
}
