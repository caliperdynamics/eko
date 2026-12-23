mod config;
mod recovery;
mod store;
mod ui;
mod view;
use anyhow::{Context, Result, bail};
use config::*;
use serde_json::json;
use std::{collections::HashSet, path::Path};
use store::*;

fn range(s: &str) -> Result<(String, String)> {
    let now = chrono::Local::now().date_naive();
    if let Some((a, b)) = s.split_once("..") {
        date(a)?;
        date(b)?;
        return Ok((a.min(b).into(), a.max(b).into()));
    }
    if let Some(num) = s.strip_suffix(['d', 'D']) {
        let start = now
            .checked_sub_days(chrono::Days::new(num.parse::<u64>()?.saturating_sub(1)))
            .context("Date out of range")?;
        return Ok((start.to_string(), today()));
    }
    let d = match s {
        "today" => today(),
        "yesterday" => now.pred_opt().unwrap().to_string(),
        _ => date(s)?.to_string(),
    };
    Ok((d.clone(), d))
}
fn read(dir: &Path, args: &[String], json_mode: bool) -> Result<()> {
    let all = args.iter().any(|s| s == "--all-branches");
    let (a, b) = range(
        args.iter()
            .find(|s| !s.starts_with('-'))
            .map_or("today", String::as_str),
    )?;
    let mut result = vec![];
    let mut found = false;
    for d in days(dir)?.into_iter().filter(|d| d >= &a && d <= &b) {
        let day = Day::load(dir, &d)?;
        if !day.issues.is_empty() {
            eprintln!("{d} has {} issues. Run eko doctor.", day.issues.len())
        }
        let path = day.active();
        let active: HashSet<_> = path.iter().copied().collect();
        let indices = if all {
            (0..day.entries.len()).collect()
        } else {
            path
        };
        let mut entries = vec![];
        let cont = &day.header["continuedFrom"];
        if !json_mode {
            if found {
                println!()
            }
            println!("# {d}");
            if !cont.is_null() {
                println!("↳ continued from {}", strval(&cont["date"]))
            }
            if indices.is_empty() {
                println!("(no entries)")
            }
        }
        found = true;
        for i in indices {
            let v = &day.entries[i];
            let time = &strval(&v["ts"])[11..16];
            let label = day.label(i);
            if json_mode {
                let mut item = json!({"time":time,"onActiveBranch":active.contains(&i)});
                for k in [
                    "id", "parentId", "ts", "text", "tags", "editedAt", "history", "revises",
                ] {
                    if let Some(x) = v.get(k) {
                        item[k] = x.clone()
                    }
                }
                if !label.is_empty() {
                    item["label"] = json!(label)
                }
                entries.push(item);
            } else {
                let mut lines = strval(&v["text"]).split('\n');
                print!("[{time}] {}", lines.next().unwrap());
                if !label.is_empty() {
                    print!(" [{label}]")
                }
                if !active.contains(&i) {
                    print!(" (side-branch)")
                }
                println!();
                for l in lines {
                    println!("        {l}")
                }
            }
        }
        if json_mode {
            let mut item = json!({"date":d,"activeLeafId":day.leaf,"branchCount":day.branches(),"entries":entries});
            if !cont.is_null() {
                item["continuedFrom"] = cont.clone()
            }
            result.push(item)
        }
    }
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&result)?)
    } else if !found {
        println!("(no journal entries found for the requested date range)")
    }
    Ok(())
}
fn doctor(dir: &Path, json_mode: bool) -> Result<bool> {
    let mut issues = vec![];
    let mut count = 0;
    let files = days(dir)?;
    for d in &files {
        match Day::load(dir, d) {
            Err(e) => issues.push(json!({"date":d,"line":0,"message":e.to_string()})),
            Ok(day) => {
                count += day.entries.len();
                issues.extend(day.issues);
                if let Some(c) = day.header.get("continuedFrom") {
                    let prev = strval(&c["date"]);
                    if prev >= d.as_str()
                        || !Day::load(dir, prev).is_ok_and(|p| {
                            c["entryId"].is_null()
                                || p.positions.contains_key(strval(&c["entryId"]))
                        })
                    {
                        issues.push(json!({"date":d,"line":1,"message":"Broken continuation"}))
                    }
                }
            }
        }
    }
    if json_mode {
        println!(
            "{}",
            json!({"files":files.len(),"entries":count,"issues":issues})
        )
    } else {
        println!(
            "{} daily files · {count} entries · {} issues",
            files.len(),
            issues.len()
        );
        for x in &issues {
            println!(
                "{}.jsonl line {}  {}",
                strval(&x["date"]),
                x["line"],
                strval(&x["message"])
            )
        }
    }
    Ok(issues.is_empty())
}
fn main() -> Result<std::process::ExitCode> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|s| s == "--dev");
    args.retain(|s| s != "--dev");
    let json_mode = args.iter().any(|s| s == "--json");
    let dir = || configured()?.context("Run eko to choose a journal directory");
    match args.first().map(String::as_str) {
        None => ui::run(dev)?,
        Some("--help" | "-h" | "help") => print!("{}", include_str!("help.txt")),
        Some("--version" | "-v") => println!("eko {}", env!("CARGO_PKG_VERSION")),
        Some("schema") => print!("{}", include_str!("schema.txt")),
        Some("dir") if args.get(1).is_some_and(|s| s == "set") => {
            let src = dir()?;
            let dst = expand(&args[2..].join(" "))?;
            let n = migrate(Some(&src), &dst)?;
            println!(
                "Moved {n} daily journal file(s) from {} to {}",
                src.display(),
                dst.display()
            )
        }
        Some("dir") => println!("{}", dir()?.display()),
        Some("doctor") => {
            if !doctor(&dir()?, json_mode)? {
                return Ok(std::process::ExitCode::from(2));
            }
        }
        Some("read") => read(&dir()?, &args[1..], json_mode)?,
        Some(cmd) => bail!("Unknown subcommand: {cmd}"),
    }
    Ok(std::process::ExitCode::SUCCESS)
}
