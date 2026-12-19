# eko TODO / Roadmap

> **North Star:** *Eko is a journaling app that gets out of your way.*  
> Every feature stays invisible until explicitly invoked — never crowding the writing surface or slowing down a thought.

Ideas parked for post-v1 iterations:

## High Priority
- [ ] **Semantic database:** Build a local derived semantic/vector index over all `YYYY-MM-DD.jsonl` files (keeping `.jsonl` as the single source of truth) so both you and LLM agents can retrieve entries by *concept/meaning* across years.
- [ ] **Hybrid view toggle:** Optional chronological full-day view with threaded/indented branches alongside the default Pure Pi active-branch mode.
- [ ] **Themes (`/theme`):** Switchable TUI color palettes stored in `config.json` (default: Caliper Dynamics pure monochrome; future: phosphor-green Matrix/CRT, amber VT100, cyan/slate).
- [ ] **Logo & optional splash screen:** Parked for now (dropped startup splash so `eko` opens instantaneously straight into today's prompt).
- [x] **File-over-app external edit safety:** Trailing-newline guard before appending, pre-write freshness check (prevents accidental forks across concurrent terminals), and live directory-level `fs.watch` + stat fallback reload without touching unsent drafts.

## Multi-Year Browsing & Insights
- [ ] **Full-text search (`/search` / `Ctrl+F`):** Cross-day search overlay with `#tag`, `after:`, `before:`, and `label:` filters.
- [ ] **Cross-day tag & label streams (`/tags`, `/labels`):** View the full multi-year timeline of any `#tag` or bookmarked label in one stream.
- [ ] **On This Day (`/otd`):** Stack the current calendar date across all previous years.
- [ ] **Derived metadata cache (`.eko-index.json`):** Fast `mtime`-keyed summary cache for instant `/archive` and multi-year stats at 1,000+ days.
- [ ] **Local stats (`/stats [day|week|month|year]`):** Entry cadence, hourly activity distribution, top `#tags`, and recurring terms.

## LLM Agent Integration
- [ ] **In-TUI `/reflect`:** Delegate directly from inside `eko` to a configurable agent CLI (`pi`, `omp`, etc.) fed with `eko read` output.
- [ ] **Agent skill file:** Ship a ready-to-install `eko` skill so coding/personal agents automatically know how to query and analyze your journals.
- [x] **Past days are read-only:** Any day other than today refuses new entries, in-place edits, labels, and new roots. Slash commands and `/tree` branch switching still work. No config toggle.

## Wide terminals
- [ ] **Left-weighted entry column:** On a wide monitor, keep the 84-column measure but place it left of center: a minimum gutter of about 6 columns, then about a fifth of the spare width, so the prose eases inward without sitting in the middle. Header, footer, and the prompt stay full width. Parked after trying it — the in-between position felt neither left nor centered. The current layout centers the entries.

## Watchlist / Areas to Keep an Eye On
- [ ] **Raw JSONL `revises` & side-branch handling by LLM agents:** Revisions are currently append-only sibling nodes (`revises: <id>`). `eko read` already resolves only the active branch, and modern agents generally understand `revises` in raw `.jsonl`, but watch for any double-counting or confusion when agents read raw files directly. If needed later: drop an `AGENTS.md` hint in `journalDir`, make `e` rewrite in-place, or add a `/compact` command.
