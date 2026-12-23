# Eko for Rust and Ratatui

Build from the repository root with stable Rust and Cargo. The executable runs without Node.js or Cargo. The existing npm commands and install.sh continue to build the TypeScript version.

```sh
cargo build --locked --release
./target/release/eko help
```

## Try a private test journal

The two implementations normally share the same configuration and daily files. For an isolated trial, run the following commands in a terminal and accept the proposed folder. The shell variable keeps the same trial journal available for the rest of this session.

```sh
trial=$(mktemp -d)
HOME="$trial" EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko
EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko read today --json
EKO_CONFIG_PATH="$trial/config.json" ./target/release/eko doctor
```

Temporary directories may disappear after reboot. Choose a permanent directory for real entries.

Enter saves a thought. Shift+Enter inserts a newline in terminals that send a distinct key event. Ctrl+J also works. Ctrl+C cancels an edit or clears a draft. Use /quit to exit. Ctrl+T opens the tree and Ctrl+O opens the archive. Use /help for the remaining commands. Run with --dev to enable Ctrl+R and /reload after rebuilding.

## Storage guarantees and limits

- Day files keep the eko/v1 schema. IDs are opaque strings. New entries and labels use UUIDv7. Use the original date with short legacy IDs when referencing entries across days.
- Native writers hold an advisory lock on a hidden file for each date across reading, validating, updating and syncing. A separate configuration lock coordinates directory moves. The OS releases the locks when the process exits. Leave the small lock files in place.
- The TypeScript app and external editors do not participate in these locks. Avoid simultaneous writes with those tools. External file comparisons can detect many conflicts but cannot close the last race before a rename.
- Appends sync the file before clearing the draft. Revisions and deletions sync a temporary file, rename it and sync its parent. Revisions preserve old text. Confirmed deletion removes that entry and its history. A sync failure can mean the write reached disk even though durability was unconfirmed. Check the file before retrying.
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
python3 native/smoke.py target/release/eko
```

The Unix terminal test uses temporary configuration and journal folders. If dist/index.js is present it also checks the TypeScript reader against the Rust output. Run `npm run build && npm test` to refresh and test that reference.
