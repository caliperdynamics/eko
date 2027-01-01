# <img src="assets/eko-logo.png" width="40" height="40" align="middle" alt=""> EKO

<a href="https://buymeacoffee.com/caliperdynamics"><img src="assets/buy-me-a-coffee.png" align="right" width="140" alt="Buy me a coffee"></a>

**A changelog for your mind.**

Eko is a journal for your terminal. Type a thought and press **Enter**. Eko adds the current timestamp and saves it in a JSONL file on your computer. Each day gets a new journal.

[![Eko in a Mac terminal showing three timestamped journal entries, a #todo tag, and the writing prompt](assets/eko-preview.png)](https://caliperdynamics.com/embed/eko/)

[Watch Eko in action](https://caliperdynamics.com/embed/eko/)

## Install

On macOS or Linux (ARM64 or x86_64), run this in your terminal.

```sh
curl -fsSL https://caliperdynamics.com/eko/install.sh | sh
```

The [installer](install.sh) downloads a native executable from [GitHub Releases](https://github.com/caliperdynamics/eko/releases/latest), verifies its SHA-256 checksum, and runs `--version` before replacing `~/.local/bin/eko`. It requires `curl` and either `sha256sum` or `shasum`. You can install without sudo, Git, Node.js, or Rust.

<details>
<summary>Finding or updating Eko</summary>

Run `command -v eko` to see which executable your shell uses. If it can't find Eko or opens an older copy, add this line to your shell profile and run it in the current terminal.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

To update, close existing sessions and rerun the installer. If you're upgrading from the Node.js app, Eko uses your existing configuration and journal files.

</details>

## Your first entry

1. Run `eko`. Press **Enter** to step through the introduction or **Esc** to skip it.
2. Press **Enter** to accept `~/Journal/eko` or enter a different folder. Eko remembers it in `~/.config/eko/config.json` by default.
3. Type a thought and press **Enter** to save it. For a line break within an entry, use **Ctrl+J** or **Shift+Enter** if your terminal supports it.
4. Type `/quit` and press **Enter** to exit. Next time, run `eko` from any folder to open today's prompt.

**Ctrl+C clears your draft in every session that shares the same configuration.** Closing the terminal keeps the draft. During an edit, Ctrl+C cancels just that edit.

## Commands

Type `/` on a blank line to see suggestions. Press **Esc** to return to your draft.

These commands are available in Eko 0.2.2. Check `/help` for the commands in your build.

| Command                       | What it does                                                                                       |
| ----------------------------- | -------------------------------------------------------------------------------------------------- |
| `/tree` or Ctrl+T             | Browse branches. On today's entries, press `e` to edit, `l` to label, or `d` then Enter to delete. |
| `/open` or Ctrl+O             | Choose a journal by date.                                                                          |
| `/prev`, `/next`, `/today`    | Go to the previous or next journal, or return to today.                                            |
| `/lists`                      | Browse hashtags across days. Type to filter, then press Enter to open a list.                      |
| `/lists:todo`                 | Open the list for `#todo`. Substitute any tag name.                                                |
| `/trash`                      | Restore a deleted entry within 30 days or permanently delete it with `d` then `y`.                  |
| `/recover`                    | Look for an interrupted edit or older draft when the prompt is empty.                              |
| `/change-directory` or `/dir` | Switch folders, move daily files, or merge journals.                                               |
| `/help`                       | Show commands and the version.                                                                     |
| `/quit`                       | Exit Eko.                                                                                          |

### Copy an entry

Drag over text in the journal feed. Eko copies the clean entry text when you release the mouse button, without the timestamp or the line wraps on screen. To copy a whole entry, press **Ctrl+T**, select it with the arrow keys, and press **c**. That preserves line breaks and works on past days. Press **Esc** to return to writing.

Scroll with the mouse wheel, **Page Up**, or **Page Down**. To use your terminal’s own selection, hold **Shift** while dragging (**Option** in iTerm2, **Fn** in Terminal.app).

Eko uses `pbcopy` on macOS and `wl-copy`, `xclip`, or `xsel` on Linux.

### Branches and revisions

To pick up an earlier train of thought, open `/tree`, select an earlier entry from today, and press **Enter**. Your next entry starts a branch there. The journal shows one branch at a time. Reopen `/tree` to switch back.

To correct an entry, press `e` in the tree. Eko keeps the original timestamp and saves previous versions in the entry's `history`. Editing keeps you on the same branch.

Past days are read-only. You can explore branches without changing which one opens next time. You can still restore an entry to its original day from `/trash` or finish an edit you started before midnight.

### Hashtag lists

Write `#todo read the paper #research` and the entry appears in both `/lists:todo` and `/lists:research`. Lists include every day and branch, newest first. Tags ignore case. Each list hides its own tag and shows the others.

Select an item with the arrow keys. These controls work even for items from past days.

| Key | Action                                                                           |
| --- | -------------------------------------------------------------------------------- |
| `i` | Show the original date and time. Press Esc to return.                            |
| `e` | Edit this list's copy. Enter saves, Ctrl+J adds a line, and Esc cancels.         |
| `d` | Move the item to this list's trash. Press Enter to confirm or Esc to cancel.     |
| `t` | Open this list's trash. Press Enter to restore the selected item with its edits. |

An item follows the journal text until you edit it in a list. Editing or removing the `#todo` item leaves the journal and the `#research` item unchanged. Only tags in the journal determine list membership. Removing the original entry or tag hides the item. Restoring the same entry and tag brings back its saved list edits and removal status.

## Files and backups

Run `eko dir` to find your journal folder. Back up the daily files and `lists.jsonl` together.

- **`YYYY-MM-DD.jsonl`** holds one day of UTF-8 [JSON Lines](https://jsonlines.org/). Each new entry appends one record with the text, local timestamp, UTC offset, and tags. If you start a draft before midnight and save it after midnight, Eko writes it to the new day and links back to the previous day.
- **`lists.jsonl`** stores list edits and removals in plain text. Edited text can remain here even after you permanently delete the journal entry. Moving or merging journals copies list data and leaves the source `lists.jsonl` in place. Switching folders uses the destination's lists.
- **`config.json.recovery/`** sits beside the configuration file, outside the journal folder by default. It holds unencrypted drafts, interrupted edits, and journal trash. Keep it private.

## Reading from scripts and agents

Run these commands in your shell. For a weekly review, start with `eko read 7d`. It prints the latest text of each entry on each day's active branch. Add `--all-branches` to include other threads.

```sh
eko dir                         # Print the journal folder
eko read today                  # Read today's active branch
eko read 7d --json              # Get the last seven days as JSON
eko read 2026-12-01..2026-12-17 # Read a date range
eko read today --all-branches   # Include side branches
eko schema                      # Show the JSONL record format
eko doctor --json               # Check for damage without changing files
```

**Review the output before sharing it.** JSON output can include earlier versions of edited entries in `history`. The `eko read` command reads the daily journals and excludes list edits, drafts, and trash.

## Build from source

Install Git and stable Rust. Cargo fetches the pinned [eko_core](https://github.com/caliperdynamics/eko_core) revision automatically.

```sh
git clone https://github.com/caliperdynamics/eko.git
cd eko
cargo build --locked --release
./target/release/eko
```

See the [native guide](native/README.md) for isolated test journals, development, and recovery. The npm scripts build the legacy TypeScript app.

## Credits

Built with [Rust](https://www.rust-lang.org/) and [Ratatui](https://ratatui.rs/). [Pi](https://github.com/earendil-works/pi) inspired the tree navigation and JSONL model.

Made by [Caliper Dynamics](https://caliperdynamics.com/).
