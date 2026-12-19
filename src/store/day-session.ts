import fs from "node:fs";
import path from "node:path";
import { ensureJournalDir, JOURNAL_FILENAME_RE, listJournalFiles } from "../config.js";
import {
  countWords,
  extractTags,
  formatLocalIso,
  formatTimeHHMM,
  getLocalTzOffset,
} from "../utils/time.js";
import { generateId, JournalTree } from "./tree.js";
import {
  EKO_SCHEMA_VERSION,
  type ContinuedFromRef,
  type CursorRecord,
  type DayHeaderRecord,
  type DaySummary,
  type EntryNode,
  type EntryRecord,
  type JournalRecord,
  type LabelRecord,
} from "./types.js";

export function getDayFilePath(journalDir: string, date: string): string {
  return path.join(journalDir, `${date}.jsonl`);
}

export function parseJournalLines(raw: string): {
  header: DayHeaderRecord | null;
  records: JournalRecord[];
} {
  const records: JournalRecord[] = [];
  let header: DayHeaderRecord | null = null;
  const lines = raw.split(/\r?\n/);
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    try {
      const parsed = JSON.parse(trimmed) as JournalRecord;
      if (!parsed || typeof parsed !== "object" || typeof parsed.type !== "string") {
        continue;
      }
      if (parsed.type === "day" && !header) {
        header = parsed;
      }
      records.push(parsed);
    } catch {
      // Skip malformed trailing lines defensively rather than crashing the whole journal.
    }
  }
  return { header, records };
}

/**
 * Single-day in-memory session.
 * All mutations append immediately to the backing `YYYY-MM-DD.jsonl` file.
 * Calling `dispose()` drops the in-memory tree when switching days via `/resume`.
 */
export class DaySession {
  readonly date: string;
  private _journalDir: string;
  header: DayHeaderRecord;
  readonly tree: JournalTree;
  private disposed = false;
  private lastSize = 0;
  private lastMtimeMs = 0;
  private watcher: fs.FSWatcher | null = null;
  private watchDebounce: ReturnType<typeof setTimeout> | null = null;
  private onExternalChange: (() => void) | null = null;

  private constructor(
    journalDir: string,
    date: string,
    header: DayHeaderRecord,
    tree: JournalTree,
  ) {
    this._journalDir = journalDir;
    this.date = date;
    this.header = header;
    this.tree = tree;
    this.snapshotFileStat();
  }

  get journalDir(): string {
    return this._journalDir;
  }

  get filePath(): string {
    return getDayFilePath(this._journalDir, this.date);
  }

  /**
   * Opens today's (or a specific date's) journal, auto-creating `YYYY-MM-DD.jsonl`
   * with a `day` header if it does not yet exist.
   * When `continuedFrom` is provided on a midnight rollover, it is recorded in the
   * new day's header so both the TUI and LLM agents can follow the cross-midnight link.
   */
  static openOrCreate(
    journalDir: string,
    date: string,
    now: Date = new Date(),
    continuedFrom?: ContinuedFromRef,
  ): DaySession {
    const dir = ensureJournalDir(journalDir);
    const filePath = getDayFilePath(dir, date);

    if (!fs.existsSync(filePath)) {
      const header: DayHeaderRecord = {
        type: "day",
        schema: EKO_SCHEMA_VERSION,
        date,
        tz: getLocalTzOffset(now),
        createdAt: formatLocalIso(now),
        ...(continuedFrom ? { continuedFrom } : {}),
      };
      fs.writeFileSync(filePath, JSON.stringify(header) + "\n", { encoding: "utf8", flag: "wx" });
      return new DaySession(dir, date, header, new JournalTree());
    }

    const raw = fs.readFileSync(filePath, "utf8");
    const { header: parsedHeader, records } = parseJournalLines(raw);
    let header = parsedHeader;
    if (!header) {
      header = {
        type: "day",
        schema: EKO_SCHEMA_VERSION,
        date,
        tz: getLocalTzOffset(now),
        createdAt: formatLocalIso(now),
        ...(continuedFrom ? { continuedFrom } : {}),
      };
      if (raw.trim().length === 0) {
        fs.writeFileSync(filePath, JSON.stringify(header) + "\n", "utf8");
      }
    }
    const tree = JournalTree.fromRecords(records);
    return new DaySession(dir, date, header, tree);
  }

  /**
   * Opens an existing journal file without creating a new one if missing.
   */
  static openExisting(journalDir: string, date: string): DaySession | null {
    const filePath = getDayFilePath(journalDir, date);
    if (!fs.existsSync(filePath)) return null;
    const raw = fs.readFileSync(filePath, "utf8");
    const { header: parsedHeader, records } = parseJournalLines(raw);
    const header: DayHeaderRecord = parsedHeader ?? {
      type: "day",
      schema: EKO_SCHEMA_VERSION,
      date,
      tz: getLocalTzOffset(),
      createdAt: formatLocalIso(),
    };
    const tree = JournalTree.fromRecords(records);
    return new DaySession(journalDir, date, header, tree);
  }

  private snapshotFileStat(): void {
    try {
      const st = fs.statSync(this.filePath);
      this.lastSize = st.size;
      this.lastMtimeMs = st.mtimeMs;
    } catch {
      // Ignore transient missing file (e.g., mid atomic rename in an external editor).
    }
  }

  private needsLeadingNewline(): boolean {
    try {
      const st = fs.statSync(this.filePath);
      if (st.size === 0) return false;
      const fd = fs.openSync(this.filePath, "r");
      try {
        const buf = Buffer.alloc(1);
        const bytesRead = fs.readSync(fd, buf, 0, 1, st.size - 1);
        return bytesRead === 1 && buf[0] !== 0x0a;
      } finally {
        fs.closeSync(fd);
      }
    } catch {
      return false;
    }
  }

  /**
   * Checks whether `YYYY-MM-DD.jsonl` was modified externally (another `eko` terminal,
   * editor, or script) and reloads the tree in-place if so. Returns true when reloaded.
   */
  reloadIfChanged(): boolean {
    if (this.disposed) return false;
    let st: fs.Stats;
    try {
      st = fs.statSync(this.filePath);
    } catch {
      return false;
    }

    if (st.size === this.lastSize && st.mtimeMs === this.lastMtimeMs) {
      return false;
    }

    try {
      const raw = fs.readFileSync(this.filePath, "utf8");
      const { header, records } = parseJournalLines(raw);
      if (header) {
        this.header = header;
      }
      this.tree.clear();
      for (const record of records) {
        this.tree.applyRecord(record);
      }
      this.lastSize = st.size;
      this.lastMtimeMs = st.mtimeMs;
      return true;
    } catch {
      return false;
    }
  }

  /**
   * Watches the parent directory for changes to `YYYY-MM-DD.jsonl` (survives atomic
   * save-and-rename used by vim/VS Code). Ignores writes made by this instance.
   */
  watchExternalChanges(onExternalChange: () => void): void {
    this.assertActive();
    this.stopWatching();
    this.onExternalChange = onExternalChange;
    const targetName = `${this.date}.jsonl`;

    try {
      this.watcher = fs.watch(this._journalDir, { persistent: false }, (_eventType, filename) => {
        if (this.disposed) return;
        if (filename && filename.toString() !== targetName) return;
        if (this.watchDebounce) {
          clearTimeout(this.watchDebounce);
        }
        this.watchDebounce = setTimeout(() => {
          this.watchDebounce = null;
          if (!this.disposed && this.reloadIfChanged()) {
            this.onExternalChange?.();
          }
        }, 60);
      });
      this.watcher.on("error", () => {
        // Non-fatal: periodic stat fallback still keeps the session in sync.
      });
    } catch {
      // Non-fatal on filesystems that do not support fs.watch.
    }
  }

  stopWatching(): void {
    if (this.watchDebounce) {
      clearTimeout(this.watchDebounce);
      this.watchDebounce = null;
    }
    if (this.watcher) {
      try {
        this.watcher.close();
      } catch {
        // Ignore close errors.
      }
      this.watcher = null;
    }
    this.onExternalChange = null;
  }

  private assertActive(): void {
    if (this.disposed) {
      throw new Error(`DaySession for ${this.date} has already been disposed.`);
    }
  }

  private appendRecord(record: JournalRecord): void {
    this.assertActive();
    const prefix = this.needsLeadingNewline() ? "\n" : "";
    fs.appendFileSync(this.filePath, prefix + JSON.stringify(record) + "\n", "utf8");
    this.tree.applyRecord(record);
    this.snapshotFileStat();
  }

  /**
   * Rebind after `/dir` migration moves the backing files to a new folder.
   */
  rebindDirectory(newJournalDir: string): void {
    this.assertActive();
    const prevCallback = this.onExternalChange;
    this.stopWatching();
    this._journalDir = newJournalDir;
    this.snapshotFileStat();
    if (prevCallback) {
      this.watchExternalChanges(prevCallback);
    }
  }

  /**
   * Append a new entry onto the currently active leaf.
   * Refreshes from disk first so concurrent `eko` terminals never accidentally fork.
   */
  appendEntry(text: string, now: Date = new Date()): EntryRecord {
    this.assertActive();
    this.reloadIfChanged();
    const record: EntryRecord = {
      type: "entry",
      id: generateId(),
      parentId: this.tree.activeLeafId,
      ts: formatLocalIso(now),
      text,
      tags: extractTags(text),
    };
    this.appendRecord(record);
    return record;
  }

  /**
   * Atomically edits an existing entry in place inside `YYYY-MM-DD.jsonl`.
   * Appends the previous version to `history` (oldest -> newest) and records `editedAt`
   * while preserving original `id`, `ts`, `parentId`, children, and `activeLeafId`.
   * No-op when `newText` matches the existing text.
   */
  editEntry(
    targetId: string,
    newText: string,
    now: Date = new Date(),
  ): { entry: EntryRecord; changed: boolean } {
    this.assertActive();
    this.reloadIfChanged();
    const target = this.tree.getNode(targetId);
    if (!target) {
      throw new Error(`Entry not found: ${targetId}`);
    }
    if (target.entry.text === newText) {
      return { entry: target.entry, changed: false };
    }

    const prevTs = target.entry.editedAt ?? target.entry.ts;
    const nextHistory = [
      ...(target.entry.history ?? []),
      { ts: prevTs, text: target.entry.text },
    ];
    const updated: EntryRecord = {
      ...target.entry,
      text: newText,
      tags: extractTags(newText),
      editedAt: formatLocalIso(now),
      history: nextHistory,
    };

    const raw = fs.readFileSync(this.filePath, "utf8");
    const lines = raw.split(/\r?\n/);
    let replaced = false;
    const nextLines: string[] = [];

    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      if (!replaced) {
        try {
          const parsed = JSON.parse(trimmed) as Partial<JournalRecord>;
          if (parsed.type === "entry" && parsed.id === targetId) {
            nextLines.push(JSON.stringify(updated));
            replaced = true;
            continue;
          }
        } catch {
          // Keep malformed lines untouched.
        }
      }
      nextLines.push(line);
    }

    if (!replaced) {
      throw new Error(`Entry line not found on disk: ${targetId}`);
    }

    const tmpPath = `${this.filePath}.tmp.${process.pid}.${Date.now()}`;
    fs.writeFileSync(tmpPath, nextLines.join("\n") + "\n", "utf8");
    fs.renameSync(tmpPath, this.filePath);

    target.entry = updated;
    this.snapshotFileStat();
    return { entry: updated, changed: true };
  }

  /**
   * Removes an entry from the daily file. Labels aimed at it are dropped.
   * Its children are reattached to its parent. A cursor that pointed at it
   * moves to that parent. The line is gone; this is not an edit with history.
   */
  deleteEntry(targetId: string): void {
    this.assertActive();
    this.reloadIfChanged();
    const target = this.tree.getNode(targetId);
    if (!target) {
      throw new Error(`Entry not found: ${targetId}`);
    }
    const parentId = target.entry.parentId;

    const raw = fs.readFileSync(this.filePath, "utf8");
    const lines = raw.split(/\r?\n/);
    let removed = false;
    const nextLines: string[] = [];

    for (const line of lines) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      try {
        const parsed = JSON.parse(trimmed) as JournalRecord;
        if (parsed.type === "entry" && parsed.id === targetId) {
          removed = true;
          continue;
        }
        if (parsed.type === "label" && parsed.targetId === targetId) {
          continue;
        }
        if (parsed.type === "entry" && parsed.parentId === targetId) {
          nextLines.push(JSON.stringify({ ...parsed, parentId }));
          continue;
        }
        if (parsed.type === "cursor" && parsed.leafId === targetId) {
          nextLines.push(JSON.stringify({ ...parsed, leafId: parentId }));
          continue;
        }
      } catch {
        nextLines.push(line);
        continue;
      }
      nextLines.push(line);
    }

    if (!removed) {
      throw new Error(`Entry line not found on disk: ${targetId}`);
    }

    const tmpPath = `${this.filePath}.tmp.${process.pid}.${Date.now()}`;
    fs.writeFileSync(tmpPath, nextLines.join("\n") + "\n", "utf8");
    fs.renameSync(tmpPath, this.filePath);

    const reloaded = parseJournalLines(fs.readFileSync(this.filePath, "utf8"));
    if (reloaded.header) this.header = reloaded.header;
    this.tree.clear();
    for (const record of reloaded.records) {
      this.tree.applyRecord(record);
    }
    this.snapshotFileStat();
  }

  /**
   * Switch the active leaf pointer (e.g., via `/tree`), persisting a cursor event
   * so reopening the day resumes at the exact same branch.
   */
  selectNode(leafId: string | null, now: Date = new Date()): void {
    this.assertActive();
    this.reloadIfChanged();
    if (leafId !== null && !this.tree.getNode(leafId)) {
      throw new Error(`Entry not found: ${leafId}`);
    }
    if (this.tree.activeLeafId === leafId) return;
    const record: CursorRecord = {
      type: "cursor",
      leafId,
      ts: formatLocalIso(now),
    };
    this.appendRecord(record);
  }

  /**
   * Show another branch in memory without writing a cursor line.
   * Reopening the day returns to the last saved branch.
   */
  previewNode(leafId: string): void {
    this.assertActive();
    this.reloadIfChanged();
    if (!this.tree.getNode(leafId)) {
      throw new Error(`Entry not found: ${leafId}`);
    }
    this.tree.activeLeafId = leafId;
  }

  /**
   * Set or clear a Pi-style label/bookmark on an entry.
   */
  setLabel(targetId: string, label: string, now: Date = new Date()): LabelRecord {
    this.assertActive();
    this.reloadIfChanged();
    if (!this.tree.getNode(targetId)) {
      throw new Error(`Entry not found: ${targetId}`);
    }
    const record: LabelRecord = {
      type: "label",
      id: generateId(),
      targetId,
      ts: formatLocalIso(now),
      label: label.trim(),
    };
    this.appendRecord(record);
    return record;
  }

  getActiveBranch(): EntryNode[] {
    return this.tree.getActiveBranch();
  }

  getActiveWordCount(): number {
    let words = 0;
    for (const node of this.tree.getActiveBranch()) {
      words += countWords(node.entry.text);
    }
    return words;
  }

  /**
   * Stop watching and drop all in-memory tree state when unloading this day.
   */
  dispose(): void {
    if (this.disposed) return;
    this.stopWatching();
    this.tree.clear();
    this.disposed = true;
  }
}

/**
 * Reads lightweight summaries of daily journals in `journalDir` for the `/resume` explorer.
 * Processes files one by one without retaining trees in memory.
 */
export function listDaySummaries(journalDir: string): DaySummary[] {
  const files = listJournalFiles(journalDir);
  const summaries: DaySummary[] = [];

  for (const fileName of files) {
    const match = fileName.match(JOURNAL_FILENAME_RE);
    if (!match) continue;
    const date = match[1];
    const filePath = path.join(journalDir, fileName);

    let entryCount = 0;
    let activeEntryCount = 0;
    let wordCount = 0;
    let branchCount = 0;
    let preview = "(empty)";
    let lastTime: string | undefined;

    try {
      const raw = fs.readFileSync(filePath, "utf8");
      const { records } = parseJournalLines(raw);
      const tree = JournalTree.fromRecords(records);
      entryCount = tree.getEntryCount();
      branchCount = tree.getBranchCount();
      const branch = tree.getActiveBranch();
      activeEntryCount = branch.length;
      for (const node of branch) {
        wordCount += countWords(node.entry.text);
      }
      if (branch.length > 0) {
        const last = branch[branch.length - 1];
        lastTime = formatTimeHHMM(last.entry.ts);
        const firstLine = last.entry.text.split("\n")[0]?.trim() ?? "";
        preview = firstLine || "(blank)";
      }
      tree.clear();
    } catch {
      preview = "(unreadable)";
    }

    summaries.push({
      date,
      fileName,
      filePath,
      entryCount,
      activeEntryCount,
      wordCount,
      branchCount,
      preview,
      lastTime,
    });
  }

  return summaries;
}
