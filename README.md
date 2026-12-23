# <img src="assets/eko-logo.png" width="40" height="40" align="middle" alt=""> EKO

**A changelog for your mind.**

Eko is a minimal journal where you simply enter your thoughts. Eko handles all the bookkeeping: it creates daily journals automatically and timestamps every entry as you enter it. All you do is run `eko` and start typing.

All your daily journals are stored as JSONL files on your local computer. Each entry is a new line appended to that day's JSONL file. Because it is JSONL, it is very easy for your agents to access your journals and get deep insights about you — how you have grown and how your ideas have changed across time. You can also use your agents with Eko to track how you utilise your day and find the most efficient time blocks for when you are most productive at certain types of tasks. Eko is designed to be easily accessible by your agents and comes with built-in tools that your agents can use to retrieve journal context from any day or date range.

---

## What Eko is

Eko is a quiet command-line journal for the thoughts in between: after a meeting, on the walk back, before the next thing. Type a line and press `Enter`. Eko handles the logistics:

- stamps the entry with the local time and UTC offset;
- appends it to today's `YYYY-MM-DD.jsonl`;
- opens a fresh day file at `00:00`;
- keeps a lossless tree of edits and branches.

There are no pages, titles, folders, or dashboards to maintain. Every day is one plain UTF-8 file in a folder you choose. Open it with vim, `jq`, Python, Git, Syncthing, or any LLM agent. Your journals outlive Eko.

## Three principles

1. **Gets out of your way.** `eko` opens straight into today's prompt. No startup splash, no sidebars, no streaks. `Ctrl+C` cancels a revision or clears the current draft instead of quitting; `/quit` exits.
2. **Invisible local logistics.** Daily files, strict `00:00` rollover, ISO-8601 timestamps, timezone offsets, `#tags`, lossless edit history, and cross-midnight continuity are recorded without asking you to manage any of them.
3. **File over app.** Journals are standalone `.jsonl` files you own. `eko` is optional to read them. No account, server, or sync service required.

## A changelog, not a notebook

A notebook asks you to phrase things for later. A changelog records what happened while it is happening. In `eko`:

- **One thought is one entry.** Press `Enter` to log it. `Shift+Enter` inserts a line break inside the same entry.
- **Every entry is stamped.** The wall-clock time and UTC offset live in the record, never typed into the prose.
- **Edits keep history.** Revising an entry preserves every earlier version in `history`; the original thought is not erased.
- **Thoughts can branch.** Use `/tree` (`Ctrl+T`) to switch branches, edit in place, label an entry, or delete it. Appending after switching starts a new branch from that entry.
- **Midnight is automatic.** A new day starts a new file. An entry begun before midnight and submitted after it stays linked to the previous day through `continuedFrom`.
- **Past days are read-only.** Only today accepts new entries, edits, labels, and deletes. Slash commands and branch viewing still work on earlier days.

Each day starts with a `day` header record (`eko/v1`), followed by `entry`, `label`, and `cursor` records. Editing updates an entry atomically in place; new entries append. Every prior version lives in the entry's `history`.

## Why JSONL over Markdown?

JSONL (JSON Lines: one UTF-8 JSON object per line) keeps the durability of plain text while removing the ambiguity of Markdown for journaling:

- **Still plain text, still file over app.** Open in any editor, diff in Git, `grep` in the terminal, sync with any tool. No database engine required.
- **No fragile parsing.** Markdown forces scripts and agents to guess timestamps (`9:30 PM` vs `21:30` vs `**21:30**`), headings, and multi-line boundaries. JSONL is unambiguous from line one (`eko/v1`).
- **Append-friendly and crash-safe.** Logging a new thought appends one line; edits replace a line atomically through a temp file and rename. Files stay streamable line-by-line in constant memory even after years of logs.
- **Metadata without visual clutter.** Exact seconds, UTC timezone offsets, tree links (`parentId`), `editedAt`/`history`, `label` bookmarks, and `continuedFrom` links live inside each record while the TUI shows only prose.
- **Lossless history.** Editing a line in Markdown erases what you originally thought. In `eko`, revisions are kept in `history` alongside the current entry.

## Agents

`eko` is designed to plug straight into any local LLM agent (`pi`, `omp`, custom scripts) with zero vendor lock-in:

1. **Discover and understand automatically:** `eko dir` prints the journal folder; `eko schema` prints the full `eko/v1` record format and agent guide.
2. **Read clean, deduplicated context:**
   - `eko read 7d` returns the resolved active branch as compact text, with no raw JSON boilerplate and no double-counted revisions.
   - `eko read 7d --json` returns structured records (`id`, `ts`, `tags`, `label`, `continuedFrom`).
   - `eko read today --all-branches --json` exposes side branches and revisions when an agent should see how your thinking evolved.
3. **Query raw files directly:** Every day is a standard `.jsonl` file. Use `jq`, Python, or shell pipelines across `<journalDir>/YYYY-MM-DD.jsonl` to surface recurring themes, follow `continuedFrom` links across midnight, or generate weekly reflections.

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

Install Git and current stable Rust. Cargo fetches the pinned [eko_core](https://github.com/caliperdynamics/eko_core) revision automatically.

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
| `/trash` | Restore or permanently delete entries from the last 30 days. |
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
