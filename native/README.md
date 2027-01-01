# Eko for Rust and Ratatui

Cargo fetches the shared [eko_core](https://github.com/caliperdynamics/eko_core) library at the Git revision pinned in `Cargo.toml`. To update the shared library, change the revision, run `cargo check` and commit both Cargo files.

Build from the repository root with stable Rust and Cargo. The executable runs without Node.js or Cargo. The installer downloads a precompiled release. The npm scripts build the legacy TypeScript implementation for compatibility tests.

```sh
cargo build --locked --release
./target/release/eko help
```

## Appearance

Eko draws the journal with a charcoal background (`#161616`) and warm text (`#D6D2CC`) in the alternate screen. For the closest match to the iPhone app, use a terminal with 24-bit RGB support and set its font to Monaco at 14 pt. The terminal controls the font, cursor, window padding and any color adjustments. Eko leaves your terminal settings unchanged and honors `NO_COLOR`.

## Try a private test journal

The two implementations normally share the same configuration and daily files. For an isolated trial, run the following commands in a terminal and accept the proposed folder. The shell variable keeps the same trial journal available for the rest of this session.

```sh
trial=$(mktemp -d)
HOME="$trial" EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko
EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko read today --json
EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko doctor
```

Temporary directories may disappear after reboot. Choose a permanent directory for real entries.

Enter saves a thought. Shift+Enter inserts a newline in terminals that send a distinct key event. Ctrl+J also works. Ctrl+C cancels an edit or clears a draft. Use /quit to exit. Ctrl+T opens the tree and /open or Ctrl+O opens the day picker. Use /help for the remaining commands. Run with --dev to enable Ctrl+R and /reload after rebuilding. Scroll with the wheel or PgUp/PgDn. Drag over the feed to select text; releasing copies the clean entry text without timestamps or screen wraps. Hold Shift (Option in iTerm2, Fn in Terminal.app) to use the terminal's own selection instead.

## First launch

Press Enter to reveal the rest of a message, then Enter to continue. Eko explains the daily JSONL file and shows a sample stamped entry. Accept the suggested folder, paste a path or press Tab to browse. Esc skips the dialogue. If you still need a folder, Eko will ask for one.

To replay the tutorial, start `eko --dev` and type `/tutorial` at an empty prompt. Replay shows your current folder and leaves it unchanged. Normal sessions include `/help` and command suggestions. Tutorial replay is available only in dev mode.

## Recovery

Rust Eko sessions using the same config share one writing prompt. Type in any terminal and the others follow the text and cursor. Simultaneous keystrokes take effect in order at the shared cursor. Closing a terminal leaves the draft available, even if every terminal closes. Enter logs the draft once and clears all connected prompts. Ctrl+C discards the shared draft everywhere.

To start a command on today's writing screen, type or paste a single `/` on a blank line. Commands and their prefixes stay local. For example, `/he` suggests `/help`. Esc returns to your draft. As soon as the text no longer matches a command, Eko inserts it into the shared draft at the current shared cursor. This includes `/ hello` and `/hello`. Command names use prefix matching, so type `/op` for `/open`.

### Change directory

Open `/change-directory` (shortcut `/dir`) to browse folders. Use ↑/↓ to highlight a folder, Enter or → to open it and ← to go up. Space selects the highlighted folder for review. Inside a folder, Enter on **Use this folder** does the same. Esc goes back. Press `.` to toggle hidden folders. Press `p` to enter a path, paste one directly, or pass it after the command. On first launch, Tab opens the browser from the folder prompt.

Review the destination and choose with ↑/↓. Enter confirms and Esc goes back.

- Switch opens the destination without transferring files. As usual, opening today creates a daily file if needed.
- Move verifies daily files before removing originals. A matching filename blocks the move.
- Merge copies missing entries, keeping the source. Separate roots remain branches in `/tree`. The destination branch stays active. Conflicting records with the same ID block the merge.

The TUI accepts paths pasted with spaces, surrounding quotes or shell-escaped spaces. On macOS, `~/Library/Mobile Documents/com~apple~CloudDocs/Journal` appears as `iCloud Drive/Journal`. Use `eko dir` for the full path. If a previous version saved a literal backslash before the space in `Mobile Documents`, Eko reconnects on launch when the local journal is empty, no draft is pending and daily files are available in iCloud. Both folders stay in place.

Finish any shared draft before switching or merging. The noninteractive `eko dir set <path>` still moves files.

Inserting `/` on a line with text or pasting a string such as `/quit` keeps it as journal text, even after a restart. Slash commands and revisions stay local. Esc cancels a revision. When you return to today's prompt, it catches up with the shared draft. If another writer changed an entry during an interrupted revision, Eko recovers the text as a new draft.

If Eko detects a malformed draft or revision snapshot, it preserves the original bytes in a uniquely named `.corrupt` file in the recovery folder. These files stay there until you remove them. The session that detects a damaged shared draft republishes its in-memory copy if available. Otherwise you can start writing again with an empty prompt. Eko leaves unreadable files and drafts from another journal in place.

Restart older builds to enable sharing. When the shared prompt is empty, Eko can recover an unfinished revision or import a draft left by an older build. If the old terminal is still closing, Eko retries for up to ten seconds. Typing or pasting stops the retry. Use `/recover` at an empty prompt to check again.

Use `/trash` to browse recently deleted entries. Press d and then y to permanently remove the selected recovery copy and its edit history. Esc cancels. Select a row and press Enter to restore the entry to its original day with its ID, timestamp, revisions, labels and branch links. Later entries are preserved. If a parent is also missing, restore it first. Use `/tree` to view a restored side branch. The original day file must still exist. This explicit restore is allowed on past days. Deletion through older binaries or external editors bypasses the trash.

Recovery files are local, unencrypted JSON in `config.json.recovery/` beside the active config. On Unix the directory is created with mode 0700 and snapshots with mode 0600. Keep this directory private. The daily journal files and `eko read` exclude recovery data. Each changed draft is replaced atomically and flushed on a 100 ms timer. A sudden power failure can lose recent keystrokes. Drafts remain until saved or discarded. Trash expires 30 days after deletion. Eko removes expired files on TUI startup, when opening /trash and hourly while running. Backups outside Eko may retain their own copies.

## Storage guarantees and limits

- Day files keep the eko/v1 schema. IDs are opaque strings. New entries and labels use UUIDv7. Use the original date with short legacy IDs when referencing entries across days.
- Native writers hold an advisory lock on a hidden file for each date across reading, validating, updating and syncing. A separate configuration lock coordinates directory moves. The OS releases the locks when the process exits. Leave the small lock files in place.
- The TypeScript app and external editors do not participate in these locks. Avoid simultaneous writes with those tools. External file comparisons can detect many conflicts but cannot close the last race before a rename.
- Appends sync the file before clearing the draft. Revisions and deletions sync a temporary file, rename it and sync its parent. Revisions preserve old text. Confirmed deletion saves a trash copy before removing that entry and its history from the daily file. A sync failure can mean the write reached disk even though durability was unconfirmed. Check the file before retrying.
- Directory moves stage verified copies before updating the config and removing the originals. They require space for another copy. An interruption can leave duplicates in both locations.
- The directory watcher has a periodic fallback. The feed stays on the selected branch. A past-day preview does not write a cursor.
- The logo uses terminal half blocks. The native editor uses tui-textarea, so terminal shortcuts and wrapping can differ from Pi.

## Diagnosing a damaged journal

Run `eko doctor` or `eko doctor --json`. Exit status 0 means no issues, 2 means issues were found and 1 means the command failed. The check never modifies the journal. Valid entries remain readable when other records fail validation. The writer blocks changes to a day with local errors. Back up the original file before correcting a reported line, then run the check again. Missing bytes cannot be reconstructed from JSONL alone.

## Verification

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
sh native/test-install.sh target/release/eko
python3 native/smoke.py target/release/eko
```

The Unix terminal test uses temporary configuration and journal folders. If dist/index.js is present it also checks the TypeScript reader against the Rust output. Run `npm run build && npm test` to refresh and test that reference.


## Publishing

Use a new version in Cargo.toml and Cargo.lock for each release. After verification, push a matching tag such as `v0.1.0` on the tested commit. The native release workflow builds and tests macOS and Linux on ARM64 and x86_64, checks the tag against the binary version, and publishes all four executables with SHA256SUMS. A manual workflow run on a branch tests the build without publishing. If a tag push produces no run, updating `.github/release-tag` on main requests a build of that existing tag. The workflow checks that the tagged commit belongs to main and never moves a tag.

Keep the website copy at `caliper_web/static/eko/install.sh` identical to the root installer. Check both latest and pinned installs in temporary directories before deploying installer changes.

### Verify the public installer

Once the repository and release are public, run the **Check public installer** workflow from GitHub Actions. It tests anonymous downloads on Apple Silicon, Intel Macs, and Linux ARM64 and x86_64. Each runner checks that the website serves the repository's installer, installs into a temporary home, runs the binary, and reinstalls the same version by tag. A private release will fail this check.

To run the same check on one machine, use `sh native/check-public-install.sh` from the repository root.
