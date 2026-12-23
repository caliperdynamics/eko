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

## Install & Run

**Quick install (macOS & Linux):**

```bash
curl -fsSL https://caliperdynamics.com/eko/install.sh | sh
```

*(Inspect it first with `curl -fsSL … -o /tmp/eko-install.sh`, then run `sh /tmp/eko-install.sh`. The script installs a compatible Node.js if needed and links `eko` into `~/.local/bin` — no `sudo` required. Full manual steps below.)*

### From source

```bash
cd ~/Developer/eko
npm install
npm run build
npm link   # exposes `eko` globally on your PATH
```

Then run:

```bash
eko
```

On first run, `eko` asks where to store your daily journals (saved to `~/.config/eko/config.json`). You can change the folder later anytime with `/dir` — all `YYYY-MM-DD.jsonl` files are safely migrated.

### Linux / Ubuntu

`eko` needs **Node.js 22.19 or newer** — its terminal UI library (`@earendil-works/pi-tui`) requires `>=22.19.0`, and Ubuntu's bundled Node is far older (22.04 ships 12.x, 24.04 ships 18.x), so a plain `sudo apt install nodejs` won't work. Install a current LTS first.

**Option A — nvm (recommended for a desktop; lets `npm link` work without `sudo`):**

```bash
curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.42.0/install.sh | bash
export NVM_DIR="$HOME/.nvm"
[ -s "$NVM_DIR/nvm.sh" ] && . "$NVM_DIR/nvm.sh"
nvm install --lts
nvm use --lts
node -v   # must be v22.19+ (v26/v24/v22 LTS all work)
```

**Option B — NodeSource apt repo (servers / one pinned LTS line):**

```bash
sudo apt update && sudo apt install -y curl ca-certificates gnupg
curl -fsSL https://deb.nodesource.com/setup_24.x | sudo -E bash -
sudo apt install -y nodejs
node -v
```

Then clone, build, and link:

```bash
git clone https://github.com/caliperdynamics/eko.git
cd eko
npm install
npm run build
npm link     # exposes `eko` on your PATH
eko
```

#### If `npm link` fails with `EACCES`

Global installs write to npm's global prefix (`/usr/local/lib/node_modules` by default), which a normal user can't write to. `nvm` sets that prefix under `~/.nvm`, so it works without `sudo`; with system npm, either set a user prefix:

```bash
npm config set prefix "$HOME/.npm-global"
echo 'export PATH="$HOME/.npm-global/bin:$PATH"' >> ~/.bashrc
source ~/.bashrc
npm link
```

or run `sudo npm install -g .` (works, but a user prefix avoids touching system dirs).

## Keybindings & Slash Commands

- `Enter` — log an entry on today (with a 24-hour `HH:MM` timestamp). Past days are read-only.
- `Shift+Enter` — insert newline inside an entry
- `/tree` (`Ctrl+T`) — Pi-style tree navigator: switch branch (`Enter`), edit in place with history (`e`), bookmark label (`l`), delete (`d`, then Enter), filter (`/`). On a past day, `Enter` only views a branch.
- `/archive` (`Ctrl+O`, alias `/open`) — open the archive of past journals (drops current day from memory)
- `/prev` (alias `/back`) — jump to the linked previous journal (or prior day)
- `/next` — jump to the next newer journal
- `/today` — jump back to today’s journal
- `/dir` — change journal directory and migrate all daily journals
- `/help` — show commands and the current version
- `/quit` — exit cleanly (`Ctrl+C` clears the current input without quitting)

## Agent CLI

```bash
eko dir                           # Print journal directory path
eko read today                    # Read today's resolved active branch
eko read 7d --json                # Read last 7 days as structured JSON
eko read 2026-12-01..2026-12-17   # Read a date range
eko read today --all-branches     # Include side branches & revisions
eko schema                        # Print JSONL schema & usage guide for agents
```

---

## Credits

- [`@earendil-works/pi-tui`](https://github.com/earendil-works/pi) (MIT, created by Mario Zechner): terminal UI library powering `eko`.
- [`pi`](https://github.com/earendil-works/pi): inspiration for the tree-based session navigation and JSONL model.
- Built on [Node.js](https://nodejs.org/) with [TypeScript](https://www.typescriptlang.org/).

Made by [Caliper Dynamics](https://caliperdynamics.com/).
