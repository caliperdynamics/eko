# AGENTS.md — eko

> **North Star:** *Eko is a journaling app that gets out of your way.*  
> A product of **Caliper Dynamics**.

`eko` is a minimalist, Pi-style terminal journal backed by standalone, append-only daily JSONL files (`YYYY-MM-DD.jsonl`). It captures raw timestamped streams of thought locally with zero friction while exposing clean, structured data for humans and LLM agents.

---

## Commands

After every change, build and install the native Rust app locally before handing it back. Run `cargo build --locked --release`, install `target/release/eko` at `~/.local/bin/eko` with mode 755, and verify that `command -v eko` resolves to the new binary and `eko --version` succeeds.

Legacy TypeScript commands from `~/Developer/eko` (Node `>=22.19.0`, ESM, strict TypeScript):

```bash
npm run build      # Compile src/ -> dist/ via tsc (updates globally linked `eko`)
npm run typecheck  # Type-check without emitting
npm test           # Run node:test suite (run `npm run build` first)
npm run dev        # Run via tsx in dev mode (enables /reload and Ctrl+R)
eko --dev          # Run compiled binary in dev mode with supervisor reload loop
```

In `eko --dev`, a supervisor loop restarts the child cleanly on exit code `75` (`EXIT_CODE_RELOAD`) while preserving open date, unsent draft, and active revision state.

---

## Core Principles

1. **Gets out of your way:** Open straight into today's prompt — no startup splash blocking input, no sidebars, no dashboards, no streaks, no guided prompts. The only exception is the first launch, before a journal folder exists: a skippable logo dialog, then the directory prompt. `Ctrl+C` never quits (it cancels revision or clears the current draft); `/quit` exits.
2. **Invisible local logistics:** Silently auto-create daily `YYYY-MM-DD.jsonl` files, enforce strict `00:00` local rollover, record ISO-8601 + UTC offset timestamps, extract `#tags`, maintain lossless tree history, and preserve cross-midnight continuity.
3. **File over app:** Journals are plain UTF-8 `YYYY-MM-DD.jsonl` files in a user-chosen directory (`~/.config/eko/config.json`). Any app or agent can open and edit them directly.

---

## Visual System (Caliper Dynamics Pure Monochrome)

All colors live in `src/tui/theme.ts` (derived from `caliper_web/DESIGN.md`). Do not invent a second palette or add accent colors:

- **Field:** Terminal black (`#000000`).
- **Tokens:** `#f4f4f4` (`paper`), `#e4e4e4` (`inkSoft`), `#bdbdbd` (`linkGray`), `#8a8a8a` (`inkMute`), `#4a4a4a` (`plateBarFg` / `plateBar`), `#3a3a3a` (`hairline`), `#111111` (text on inverted fills).
- **Hard rules:** Square corners only (`┌─ ┐ └─ ┘`, never rounded). No accent colors (including no orange/cyan/green in the default theme), no gradients, no glow, no soft shadows.
- **Selection & stamps:** Active selected rows (`/tree`, `/archive`, `/` autocomplete) and `PAST` / `REVISING` badges use `#f4f4f4` fill with `#111111` ink (no weight change on selected rows).
- **Tree branches (`/tree`):** A straight chain stays flat. A real fork (`├` / `└`) is preceded by an `#8a8a8a` rule. When that subtree has a single label, the name sits on the rule. Entries on the active branch stay bright. Entries off it are `#8a8a8a`.
- **Overlays (`src/tui/overlays/box-frame.ts`):** Caliper window style — `#f4f4f4` square outer frame, closed on every side, plus a solid `#4a4a4a` title bar with uppercase title text. Commands and status (such as `Showing 46-74 of 94`) sit in a matching `#4a4a4a` footer bar above the bottom rule. The list area is a solid black panel. Popup width is the reading measure plus 10 columns, clamped to the terminal. While a popup is open, the journal behind it is drawn at 58/244 of its truecolor values, so paper `#f4f4f4` falls to hairline `#3a3a3a` and the window stays the brightest surface. Overlay frames are left at full ink.
- **Feed (`src/tui/feed.ts`):** 92-char `MAX_READING_MEASURE`, centered on wide terminals (equal gutters via `LEFT_PAD_RATIO` 0.5). `HH:MM` header line above prose, one blank line between entries, `#tags` and links underlined in `#bdbdbd`. An empty today shows the Eko logo, then a muted line with the version, the date, and the journal path, then "Write below and press Enter to log." Header, footer, and the prompt box stay full width.
- **Editor (`src/tui/editor.ts`):** Square bordered box (`┌─ HH:MM ─┐`, `│  > ...  │`, `└─┘`) with 1 blank inner row top/bottom and 2-space inner horizontal padding. The box stays full width. Uses `SlashCommandAutocompleteProvider` (deliberately no `@` or `#` filesystem autocomplete). Past days replace the time tag with `READ ONLY · YYYY-MM-DD` and draw the whole box in `#8a8a8a` so the prompt looks inactive.

---

## Architecture

```text
src/
├── index.ts                  # CLI entrypoint + dev-mode reload supervisor (exit 75)
├── config.ts                 # ~/.config/eko/config.json + safe directory migration
├── utils/
│   └── time.ts               # Local ISO/date/HH:MM formatting, midnight math, #tag extraction
├── store/
│   ├── types.ts              # eko/v1 JSONL record schemas & tree types
│   ├── tree.ts               # JournalTree (nodes, active branch path, flatten)
│   └── day-session.ts        # Single-day append-only store, fs.watch, reloadIfChanged
├── cli/
│   └── commands.ts           # Non-interactive `dir`, `read`, `schema`, `help`
├── tui/
│   ├── app.ts                # EkoApp shell (TuiAltScreen + VStack + ScrollView), slash commands, rollover timer
│   ├── theme.ts              # Caliper Dynamics monochrome tokens & prose styling
│   ├── header.ts             # EKO header bar, date, badges, entry/word count
│   ├── feed.ts               # Active-branch feed with per-entry line caching
│   ├── editor.ts             # Boxed Pi Editor subclass + slash-only autocomplete
│   ├── footer.ts             # Keybind hints & transient status notices
│   └── overlays/
│       ├── box-frame.ts      # Shared Caliper window frame helper
│       ├── tree-overlay.ts   # /tree navigator (switch, revise, label, delete, filter, refresh)
│       ├── resume-overlay.ts # /archive day picker (fuzzy filter, newest-first)
│       ├── dir-overlay.ts    # First-run journalDir setup & /dir migration modal
│       └── tutorial-overlay.ts # First-run logo dialog before the directory prompt
└── test/
    └── eko.test.ts           # Unit, TUI render, watcher/sync, and CLI end-to-end tests
```

---

## Storage & Runtime Invariants

- **Single session in memory:** Only one `DaySession` is loaded at a time. Switching days (`/archive`, `/prev`, `/next`, `/today`, midnight rollover) calls `session.dispose()` first.
- **JSONL schema (`eko/v1`):**
  - `day` (line 1): `{ type, schema, date, tz, createdAt, continuedFrom? }`
  - `entry`: `{ type, id, parentId, ts, text, tags, editedAt?, history? }` (`history` is oldest → newest `[{ ts, text }]`, only present on edited entries; `text` is always latest, `ts` is original creation time)
  - `label`: `{ type, id, targetId, ts, label }` (empty `label` clears)
  - `cursor`: `{ type, leafId, ts }`
  - Keep any schema change reflected in `src/cli/commands.ts` (`eko read`, `eko schema`).
- **In-place edits with lossless history:** `/tree` → `e` atomically updates the entry's line in place (`write tmp → rename`), appending the prior version to `history` (oldest → newest) and setting `editedAt`. It never creates a branch, keeps `id`/`ts`/`parentId`/children/`activeLeafId` intact, and is a no-op if text is unchanged. Normal `Enter` entries stay strictly append-only. `e`, `l`, and `d` work on today only.
- **Delete an entry:** `/tree` → `d`, then Enter, removes that entry's line and any labels aimed at it. Children are reattached to its parent. A cursor that pointed at it moves to the parent. The text is not kept in `history`.
- **Past days are read-only:** A loaded day other than today accepts slash commands and `/tree` branch viewing, and refuses appends, in-place edits, labels, deletes, and cursor writes. Viewing a branch does not change the branch that opens next time. A draft carried in from today stays in the editor until `/today` or Ctrl+C. An edit already in progress still saves to its original day across midnight.
- **Midnight rollover:** Strict `00:00` local time. If the editor is empty, roll over immediately with no link. If the user is mid-draft, defer the visual flip until `Enter`, then write `continuedFrom: { date, entryId, file }` on the new day's `day` header. If revising an entry across `00:00`, save the revision to its original day before switching.
- **External edit safety:** `DaySession` watches the parent `journalDir` (survives vim/VS Code atomic save-and-rename), skips self-writes via `(size, mtimeMs)`, calls `reloadIfChanged()` before every write (prevents accidental forks across concurrent terminals), and prepends `\n` if the file lacks a trailing newline.
- **Render caching:** Keep `JournalFeed` per-entry caching keyed by `(id, label, text, editedAt, width)` so `TuiMainScreen` diffs unchanged offscreen lines by reference identity. Call `markDirty()` on appends/edits and `invalidate()` (which clears `entryCache`) on external reloads.
- **Directory migration (`/dir`):** Move only files matching `/^\d{4}-\d{2}-\d{2}\.jsonl$/`, abort with zero moves on any filename collision, handle cross-volume `EXDEV` via copy + byte-size verify + unlink, and update `config.json` atomically.

---

## Testing & Conventions

- Always isolate tests with temp directories and `EKO_CONFIG_PATH` — never read or modify the user's real `~/.config/eko/config.json` or `journalDir`.
- Run `npm run build && npm test` after making changes.
- Check `TODO.md` before introducing parked features (semantic database, switchable themes, optional splash screen, multi-year browsing).
- The hybrid chronological full-day view was rejected. The feed stays the active branch, and `/tree` stays the structural map. Do not interleave branches into clock order.
