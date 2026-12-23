# <img src="assets/eko-logo.png" width="40" height="40" align="middle" alt=""> EKO

> **Eko is a journaling app that gets out of your way.**

A calm captain's log for interstitial journaling. Put thoughts down one after another, stamped with the time, in standalone daily JSONL files (`YYYY-MM-DD.jsonl`) for local-first ownership and analysis by you or any LLM agent.

---

## Why `eko`?

Journaling is putting our thoughts down — essentially capturing a stream of thoughts. Without timestamps, a journal reads like an essay, and it becomes difficult to see how one thought originated after another. Timestamps preserve that sequence automatically.

Most journaling setups force a bad tradeoff: heavy apps ask you to act as your own librarian, while quick plain-text notes throw away all the context around *when* and *how* a thought happened.

`eko` is built on three principles:

1. **Gets out of your way:** Open, dump a thought, press `Enter`. No blank-page friction, no formatting, no sidebars, no dashboards.
2. **Invisible local logistics:** `eko` silently captures structure on your machine — daily files, strict `00:00` rollover, timestamps, timezone, lossless tree history, and cross-midnight continuity — without interrupting your flow.
3. **File over app:** Your journals outlive `eko`. Every day is a plain UTF-8 `YYYY-MM-DD.jsonl` file in a folder *you* choose. Open or edit it with vim, VS Code, `jq`, Python, Git, Syncthing, or any LLM agent — it is always yours.

| | **Notion** | **Apple Notes** | **Obsidian** | **`eko`** |
| :--- | :---: | :---: | :---: | :---: |
| **File over app (you own raw files)** | No | No | Yes | **Yes (`.jsonl`)** |
| **100% local & offline-first** | No | Yes (iCloud optional) | Yes | **Yes** |
| **Zero-friction capture (no page/filing)** | No | Yes | No | **Yes** |
| **Automatic logistics (daily file, timestamps, tz, rollover)** | Manual | No | Plugin setup | **Built-in & silent** |
| **Lossless edit history / branching** | Cloud history | No | No (overwrites) | **Yes (`/tree`)** |
| **Structured for LLM agents out of the box** | API only | No | Loose Markdown | **Yes (strict JSONL + CLI)** |

- **vs. Notion:** Notion is a heavy cloud workspace with proprietary storage. By the time it loads and you pick a page, the thought is gone — and your inner life lives on someone else’s servers. `eko` opens instantly in a terminal, works offline, and writes plain local files.
- **vs. Apple Notes:** Fast to open and dump a note, but your thoughts live inside a closed Apple database — not plain files you can script, version-control, or feed to an agent — and it doesn’t manage daily journals, per-entry timestamps, or edit history. `eko` keeps that instant speed while giving you *file over app* and automatic logistics.
- **vs. Obsidian:** Obsidian shares the *file over app* ethos, but it’s a full knowledge base — folders, plugins, graph views, and a blank document that nudges you to format and organize. `eko` strips away the editor: one calm prompt, automatic timestamps/logistics, non-destructive branching, and structured JSONL instead of loose Markdown. *(Obsidian is for curated knowledge; `eko` is for raw, unfiltered thoughts — you can keep both.)*

---

## Why JSONL over Markdown?

JSONL (JSON Lines — one UTF-8 JSON object per line) keeps all the durability of plain text while solving every messiness of Markdown for journaling:

- **Still plain text, still file over app:** Open in any editor, diff in Git, `grep` in the terminal, sync with any tool. No database engine required — even 20 years from now.
- **No fragile parsing:** Markdown forces scripts and agents to guess timestamps (`9:30 PM` vs `21:30` vs `**21:30**`), headings, and multi-line boundaries. JSONL is unambiguous from line one (`eko/v1`).
- **Append-only & crash-safe:** Logging a thought appends a single line without rewriting the file — resistant to corruption and streamable line-by-line in constant memory even after years of logs.
- **Metadata without visual clutter:** Exact seconds, UTC timezone offsets, tree links (`parentId`), `editedAt`/`history`, `label` bookmarks, and `continuedFrom` cross-midnight links live neatly inside each record while the TUI shows only calm, clean prose.
- **Lossless history:** Editing a line in Markdown erases what you originally thought. In `eko`, edits update the entry atomically in place so the file stays strictly sequential while saving every prior version inside `history` (oldest → newest).

## How Your Agents Can Use It

`eko` is designed to plug straight into any local LLM agent (`pi`, `omp`, custom scripts, etc.) with zero vendor lock-in:

1. **Discover & understand automatically:** Run `eko dir` to locate the journal folder and `eko schema` to inspect the `eko/v1` record format.
2. **Read clean, deduplicated context:**
   - `eko read 7d` gives an agent the resolved active branch as compact text — no raw JSON boilerplate and no double-counting revised entries.
   - `eko read 7d --json` gives structured records (`id`, `ts`, `tags`, `label`, `continuedFrom`) for deeper filtering and reasoning.
   - `eko read today --all-branches --json` exposes branches and revisions when you want an agent to see *how* your thinking evolved.
3. **Query raw files directly:** Because every day is a standard `.jsonl` file, agents can also run `jq`, Python, or shell pipelines directly across `<journalDir>/YYYY-MM-DD.jsonl` to surface recurring themes, track time-of-day energy patterns, follow `continuedFrom` links across midnight, or generate weekly reflections.

---

## Install

Eko runs on macOS and Linux (ARM64 and x86_64).

```sh
curl -fsSL https://caliperdynamics.com/eko/install.sh | sh
```

The [installer](install.sh) downloads the native executable from [GitHub Releases](https://github.com/caliperdynamics/eko/releases/latest), checks its SHA-256 checksum and runs `--version` before replacing `~/.local/bin/eko`. It uses curl and either sha256sum or shasum. You can install without sudo, Git, Node.js or a Rust toolchain.

If your shell cannot find Eko or still opens an older copy, put this line in your shell profile and run it in the current terminal.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Run `eko` and choose a journal folder. Eko remembers your choice in `~/.config/eko/config.json` by default. To update, close existing sessions and run the installer again. If you're upgrading from Node, your journal and config stay in place. Use `command -v eko` to check which executable your shell picks.

### Build from source

With Git and current stable Rust installed, run the following commands.

```sh
git clone https://github.com/caliperdynamics/eko.git
cd eko
cargo build --locked --release
./target/release/eko
```

See the [native guide](native/README.md) for isolated test journals, development and recovery. The npm scripts build the legacy TypeScript app.

## Writing and navigation

Type a thought and press Enter to save it with a local timestamp. Use Ctrl+J or Shift+Enter for a new line. Type `/` on a blank line to see commands.

| Command | Action |
| --- | --- |
| `/tree` or Ctrl+T | Switch branches, edit with `e`, label with `l`, or delete with `d` followed by Enter. |
| `/open` or Ctrl+O | Browse past days. |
| `/prev`, `/next`, `/today` | Move between days or return to today. |
| `/trash` | Restore entries deleted in Rust Eko within the last 30 days. |
| `/recover` | Recover an interrupted edit or an older draft. |
| `/change-directory` | Switch folders, move daily files, or merge journals. |
| `/help` | Show commands and the current version. |
| `/quit` | Close Eko. |

Sessions using the same config share a draft. Closing the terminal keeps it. **Ctrl+C discards the shared draft everywhere** or cancels a local edit. Eko stores drafts and trash as unencrypted files beside the config, outside the daily journals.

## Agent CLI

```sh
eko dir                        # Print the journal folder
eko read today                 # Read today's active branch
eko read 7d --json             # Get the last seven days as JSON
eko read 2026-12-01..2026-12-17
eko read today --all-branches  # Include side branches
eko schema                     # Show the JSONL record format
eko doctor --json              # Check for damage without changing files
```

## Credits

Built with [Rust](https://www.rust-lang.org/) and [Ratatui](https://ratatui.rs/). [Pi](https://github.com/earendil-works/pi) inspired the tree navigation and JSONL model.

Made by [Caliper Dynamics](https://caliperdynamics.com/).
