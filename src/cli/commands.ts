import {
  listJournalFiles,
  loadConfig,
  migrateJournalDirectory,
  JOURNAL_FILENAME_RE,
} from "../config.js";
import { DaySession } from "../store/day-session.js";
import { EKO_SCHEMA_VERSION, type EntryHistoryItem, type EntryNode } from "../store/types.js";
import {
  formatLocalDate,
  formatTimeHHMM,
  isValidDateStr,
  shiftDateStr,
} from "../utils/time.js";

function requireJournalDir(): string {
  const cfg = loadConfig();
  if (!cfg) {
    console.error("eko is not configured yet. Run `eko` in a terminal to choose a journal directory.");
    process.exit(1);
  }
  return cfg.journalDir;
}

export function runDirCommand(args: string[]): void {
  const sub = args[0];
  if (sub === "set" && args[1]) {
    const currentDir = requireJournalDir();
    const targetDir = args.slice(1).join(" ");
    const result = migrateJournalDirectory(currentDir, targetDir);
    console.log(
      `Moved ${result.movedCount} daily journal file(s) from ${result.fromDir} to ${result.toDir}`,
    );
    return;
  }
  const dir = requireJournalDir();
  console.log(dir);
}

interface ReadDateFilter {
  dates: string[];
}

function resolveDatesForRead(journalDir: string, spec: string | undefined): ReadDateFilter {
  const today = formatLocalDate();
  const target = spec ?? "today";

  if (target === "today") {
    return { dates: [today] };
  }
  if (target === "yesterday") {
    return { dates: [shiftDateStr(today, -1)] };
  }

  // Relative window like "7d", "30d"
  const relMatch = target.match(/^(\d+)d$/i);
  if (relMatch) {
    const days = Math.max(1, Number(relMatch[1]));
    const start = shiftDateStr(today, -(days - 1));
    const allDates = listJournalFiles(journalDir)
      .map((f) => f.match(JOURNAL_FILENAME_RE)?.[1])
      .filter((d): d is string => Boolean(d))
      .filter((d) => d >= start && d <= today)
      .sort();
    return { dates: allDates };
  }

  // Range "YYYY-MM-DD..YYYY-MM-DD"
  const rangeMatch = target.match(/^(\d{4}-\d{2}-\d{2})\.\.(\d{4}-\d{2}-\d{2})$/);
  if (rangeMatch) {
    const [, start, end] = rangeMatch;
    if (!isValidDateStr(start) || !isValidDateStr(end)) {
      throw new Error(`Invalid date range: ${target}`);
    }
    const low = start <= end ? start : end;
    const high = start <= end ? end : start;
    const allDates = listJournalFiles(journalDir)
      .map((f) => f.match(JOURNAL_FILENAME_RE)?.[1])
      .filter((d): d is string => Boolean(d))
      .filter((d) => d >= low && d <= high)
      .sort();
    return { dates: allDates };
  }

  // Single exact date "YYYY-MM-DD"
  if (isValidDateStr(target)) {
    return { dates: [target] };
  }

  throw new Error(
    `Invalid date specifier "${target}". Use today, yesterday, YYYY-MM-DD, Nd (e.g. 7d), or YYYY-MM-DD..YYYY-MM-DD.`,
  );
}

interface SerializedEntry {
  id: string;
  parentId: string | null;
  ts: string;
  time: string;
  text: string;
  tags: string[];
  label?: string;
  editedAt?: string;
  history?: EntryHistoryItem[];
  revises?: string;
  onActiveBranch: boolean;
}

function serializeNodes(nodes: EntryNode[], activeIds: Set<string>): SerializedEntry[] {
  return nodes.map((node) => ({
    id: node.entry.id,
    parentId: node.entry.parentId,
    ts: node.entry.ts,
    time: formatTimeHHMM(node.entry.ts),
    text: node.entry.text,
    tags: node.entry.tags,
    ...(node.label ? { label: node.label } : {}),
    ...(node.entry.editedAt ? { editedAt: node.entry.editedAt } : {}),
    ...(node.entry.history && node.entry.history.length > 0
      ? { history: node.entry.history }
      : {}),
    ...(node.entry.revises ? { revises: node.entry.revises } : {}),
    onActiveBranch: activeIds.has(node.entry.id),
  }));
}

export function runReadCommand(args: string[]): void {
  const journalDir = requireJournalDir();
  let asJson = false;
  let allBranches = false;
  let dateSpec: string | undefined;

  for (const arg of args) {
    if (arg === "--json") {
      asJson = true;
    } else if (arg === "--all-branches") {
      allBranches = true;
    } else if (!arg.startsWith("-") && !dateSpec) {
      dateSpec = arg;
    }
  }

  const { dates } = resolveDatesForRead(journalDir, dateSpec);

  const jsonOutput: Array<{
    date: string;
    activeLeafId: string | null;
    branchCount: number;
    continuedFrom?: { date: string; entryId: string | null; file: string };
    entries: SerializedEntry[];
  }> = [];

  const textBlocks: string[] = [];

  for (const date of dates) {
    const session = DaySession.openExisting(journalDir, date);
    if (!session) continue;

    const activeIds = session.tree.getActiveBranchIds();
    const nodes = allBranches
      ? Array.from(session.tree.nodes.values())
      : session.tree.getActiveBranch();

    if (asJson) {
      jsonOutput.push({
        date,
        activeLeafId: session.tree.activeLeafId,
        branchCount: session.tree.getBranchCount(),
        ...(session.header.continuedFrom ? { continuedFrom: session.header.continuedFrom } : {}),
        entries: serializeNodes(nodes, activeIds),
      });
    } else {
      const lines: string[] = [`# ${date}`];
      if (session.header.continuedFrom) {
        lines.push(`↳ continued from ${session.header.continuedFrom.date}`);
      }
      if (nodes.length === 0) {
        lines.push("(no entries)");
      } else {
        for (const node of nodes) {
          const hhmm = formatTimeHHMM(node.entry.ts);
          const labelSuffix = node.label ? ` [${node.label}]` : "";
          const branchNote =
            allBranches && !activeIds.has(node.entry.id) ? " (side-branch)" : "";
          const rawLines = node.entry.text.split("\n");
          lines.push(`[${hhmm}] ${rawLines[0]}${labelSuffix}${branchNote}`);
          for (let i = 1; i < rawLines.length; i++) {
            lines.push(`        ${rawLines[i]}`);
          }
        }
      }
      textBlocks.push(lines.join("\n"));
    }

    session.dispose();
  }

  if (asJson) {
    console.log(JSON.stringify(jsonOutput, null, 2));
  } else if (textBlocks.length === 0) {
    console.log("(no journal entries found for the requested date range)");
  } else {
    console.log(textBlocks.join("\n\n"));
  }
}

export function runSchemaCommand(): void {
  const doc = `# eko Journal Format (${EKO_SCHEMA_VERSION})

Daily journals are standalone append-only JSONL files named \`YYYY-MM-DD.jsonl\`
inside the configured journal directory (discoverable via \`eko dir\`).

## Record Types
1. Day header (line 1):
   {"type":"day","schema":"${EKO_SCHEMA_VERSION}","date":"YYYY-MM-DD","tz":"+05:30","createdAt":"ISO-8601","continuedFrom":{"date":"YYYY-MM-DD","entryId":"8-hex|null","file":"YYYY-MM-DD.jsonl"}}
   - \`continuedFrom\` is optional; present when an entry started before midnight was submitted after 00:00 rollover.

2. Entry node (tree node):
   {"type":"entry","id":"8-hex","parentId":"8-hex|null","ts":"ISO-8601","text":"...","tags":["tag"],"editedAt":"optional-ISO","history":[{"ts":"ISO-8601","text":"..."}]}
   - \`parentId\` links entries into a Pi-style session tree.
   - \`text\` is always the latest version; \`ts\` is the original creation time.
   - \`editedAt\` and \`history\` (oldest -> newest prior versions) are added only on edited entries.

3. Label node (bookmark):
   {"type":"label","id":"8-hex","targetId":"entry-id","ts":"ISO-8601","label":"name"}
   - Empty \`label\` clears the bookmark.

4. Cursor node (active branch pointer):
   {"type":"cursor","leafId":"entry-id|null","ts":"ISO-8601"}

## Agent CLI Commands
- \`eko dir\`                              Print journal directory path
- \`eko read [today|yesterday|YYYY-MM-DD|7d|YYYY-MM-DD..YYYY-MM-DD] [--json] [--all-branches]\`
                                         Read resolved active-branch entries (deduplicated)
- \`eko schema\`                           Print this specification
`;
  console.log(doc.trimEnd());
}

export function runHelpCommand(): void {
  console.log(`eko — Pi-style daily terminal journal (JSONL tree)

Usage:
  eko                                    Open today's journal TUI
  eko --dev                              Open in dev mode (enables /reload & Ctrl+R)
  eko dir                                Print current journal directory
  eko dir set <path>                     Move all daily journals to <path>
  eko read [spec] [--json] [--all-branches]
                                         Read entries (spec: today, yesterday, 7d, YYYY-MM-DD, A..B)
  eko schema                             Print JSONL schema & agent usage guide
  eko --help | --version

In-TUI commands:
  /tree    Navigate branches; on today, edit, label, or delete (Ctrl+T)
  /archive Open archive of past journals (Ctrl+O, alias: /open)
  /prev    Jump to the linked previous journal (or prior day)
  /next    Jump to the next newer journal
  /today   Return to today's journal
  /dir     Change journal directory and move all daily journals
  /help    Show commands and the current version
  /tutorial Replay the first-run dialog (dev mode only)
  /reload  Reload latest build in-place (dev mode only, Ctrl+R)
  /quit    Exit eko

Past days are read-only: no new entries, edits, labels, or saved branch switches. /today writes again.`);
}
