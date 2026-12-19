import fs from "node:fs";
import {
  type Component,
  Key,
  matchesKey,
  type OverlayHandle,
  type OverlayOptions,
  ProcessTerminal,
  ScrollView,
  type SlashCommand,
  TuiAltScreen,
  VStack,
} from "@earendil-works/pi-tui";
import {
  ensureJournalDir,
  getDefaultJournalDir,
  JOURNAL_FILENAME_RE,
  listJournalFiles,
  neighborJournalDate,
  loadConfig,
  migrateJournalDirectory,
  saveConfig,
  shortenHomePath,
} from "../config.js";
import { DaySession, listDaySummaries } from "../store/day-session.js";
import type { ContinuedFromRef } from "../store/types.js";
import { formatLocalDate, formatTimeHHMM, msUntilNextMidnight } from "../utils/time.js";
import { JournalEditor, type ReviseState } from "./editor.js";
import { JournalFeed, popupWidth as readingPopupWidth } from "./feed.js";
import { FooterBar, type StatusNotice } from "./footer.js";
import { HeaderBar } from "./header.js";
import { DirOverlay } from "./overlays/dir-overlay.js";
import { HelpOverlay } from "./overlays/help-overlay.js";
import { TutorialOverlay } from "./overlays/tutorial-overlay.js";
import { ResumeOverlay } from "./overlays/resume-overlay.js";
import { TreeOverlay } from "./overlays/tree-overlay.js";
import { caliper, fieldChrome, paintField, setFieldScrim } from "./theme.js";

export const EXIT_CODE_RELOAD = 75;

export interface ReloadState {
  date: string;
  draft: string;
  reviseState: ReviseState | null;
}

export interface EkoAppOptions {
  version?: string;
  devMode?: boolean;
  reloadStatePath?: string;
}

const BASE_SLASH_COMMANDS: SlashCommand[] = [
  { name: "tree", description: "Navigate, branch, edit, or label entries in this day" },
  { name: "archive", description: "Open archive of past journals" },
  { name: "open", description: "Alias for /archive" },
  { name: "prev", description: "Jump to the linked previous journal (or prior day)" },
  { name: "next", description: "Jump to the next newer journal" },
  { name: "today", description: "Return to today's journal" },
  { name: "dir", description: "Change journal directory and move all daily journals" },
  { name: "help", description: "Show commands and the current version" },
  { name: "quit", description: "Exit eko" },
];

const DEV_SLASH_COMMANDS: SlashCommand[] = [
  ...BASE_SLASH_COMMANDS.slice(0, -1),
  { name: "tutorial", description: "Replay the first-run tutorial (dev only)" },
  { name: "reload", description: "Reload eko in-place with latest build (dev only)" },
  BASE_SLASH_COMMANDS[BASE_SLASH_COMMANDS.length - 1],
];

export class EkoApp {
  private readonly terminal: ProcessTerminal;
  private readonly tui: TuiAltScreen;
  private readonly version: string;
  private readonly devMode: boolean;
  private readonly reloadStatePath?: string;

  private journalDir: string | null = null;
  private todayDate: string = formatLocalDate();
  private pendingRolloverDate: string | null = null;
  private session: DaySession | null = null;

  private header: HeaderBar | null = null;
  private feed: JournalFeed | null = null;
  private scrollView: ScrollView | null = null;
  private editor: JournalEditor | null = null;
  private footer: FooterBar | null = null;

  private activeOverlay: OverlayHandle | null = null;
  private activeTreeOverlay: TreeOverlay | null = null;
  private midnightTimer: ReturnType<typeof setTimeout> | null = null;
  private clockTimer: ReturnType<typeof setInterval> | null = null;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;
  private stopped = false;

  constructor(options: EkoAppOptions = {}) {
    this.version = options.version ?? "0.1.0";
    this.devMode = Boolean(options.devMode);
    this.reloadStatePath = options.reloadStatePath;
    this.terminal = new ProcessTerminal();
    this.tui = new TuiAltScreen(this.terminal, true, undefined, {
      mouse: true,
      wheelScrollLines: "auto",
      copyOnSelect: true,
      scrollToEndIndicator: () => paintField(caliper.stamp(" ↓ latest ")),
    });
  }

  start(): void {
    this.terminal.setTitle("eko");
    this.tui.start();
    this.terminal.setProgramStatus({ state: "idle", app: "eko" });

    const existingConfig = loadConfig();
    if (!existingConfig) {
      this.showTutorial();
    } else {
      this.initializeWorkspace(existingConfig.journalDir);
    }
  }

  private mountWorkspaceComponents(): void {
    if (!this.header || !this.feed || !this.editor || !this.footer) return;
    this.scrollView = new ScrollView(this.feed, {
      axis: "vertical",
      follow: "end",
      primary: true,
      scrollbar: "auto",
      scrollbarTrackStyle: fieldChrome(caliper.hairline),
      scrollbarThumbStyle: fieldChrome(caliper.inkMute),
    });
    const layout = new VStack([
      { component: this.header, shrink: 0 },
      { component: this.scrollView, grow: 1, shrink: 1, minSize: 1 },
      { component: this.editor, shrink: 0 },
      { component: this.footer, shrink: 0 },
    ]);
    this.tui.clear();
    this.tui.setLayoutRoot(layout);
    this.tui.setFocus(this.editor);
    this.tui.requestRender(true);
  }

  private showTutorial(replay = false): void {
    this.closeOverlay();
    if (replay) this.clearWorkspaceBackground();
    const overlay = new TutorialOverlay({
      replay,
      onDone: () => {
        this.closeOverlay();
        if (replay) this.mountWorkspaceComponents();
        else this.showFirstRunSetup();
        this.tui.requestRender(true);
      },
      onCleanupImage: (seq) => {
        if (process.stdout.writable) process.stdout.write(seq);
      },
    });
    this.activeOverlay = this.openModal(overlay, {
      width: this.popupWidth(),
      maxHeight: "90%",
      anchor: "center",
    });
    this.tui.requestRender(true);
  }

  private showFirstRunSetup(): void {
    const defaultDir = shortenHomePath(getDefaultJournalDir());
    const setupOverlay = new DirOverlay({
      mode: "setup",
      initialPath: defaultDir,
      onConfirm: (targetDir) => {
        try {
          const resolved = ensureJournalDir(targetDir);
          saveConfig({ version: 1, journalDir: resolved });
          this.closeOverlay();
          this.initializeWorkspace(resolved);
          this.showNotice(`Journal directory set to ${shortenHomePath(resolved)}`, "success");
          return null;
        } catch (err) {
          return err instanceof Error ? err.message : String(err);
        }
      },
      onCancel: () => {
        this.shutdown();
      },
    });

    this.activeOverlay = this.openModal(setupOverlay, {
      width: this.popupWidth(),
      anchor: "center",
    });
    this.tui.requestRender(true);
  }

  private consumeReloadState(): ReloadState | null {
    if (!this.devMode || !this.reloadStatePath || !fs.existsSync(this.reloadStatePath)) {
      return null;
    }
    try {
      const raw = fs.readFileSync(this.reloadStatePath, "utf8");
      fs.rmSync(this.reloadStatePath, { force: true });
      const parsed = JSON.parse(raw) as Partial<ReloadState>;
      if (typeof parsed.date !== "string") return null;
      return {
        date: parsed.date,
        draft: typeof parsed.draft === "string" ? parsed.draft : "",
        reviseState: parsed.reviseState ?? null,
      };
    } catch {
      fs.rmSync(this.reloadStatePath, { force: true });
      return null;
    }
  }

  private initializeWorkspace(journalDir: string): void {
    this.journalDir = ensureJournalDir(journalDir);
    this.todayDate = formatLocalDate();
    const restored = this.consumeReloadState();

    if (restored && restored.date !== this.todayDate) {
      this.session =
        DaySession.openExisting(this.journalDir, restored.date) ??
        DaySession.openOrCreate(this.journalDir, this.todayDate);
    } else {
      this.session = DaySession.openOrCreate(this.journalDir, this.todayDate);
    }

    const isPast = this.session.date !== this.todayDate;
    const commands = this.devMode ? DEV_SLASH_COMMANDS : BASE_SLASH_COMMANDS;

    this.header = new HeaderBar(this.session, this.todayDate, this.devMode);
    this.feed = new JournalFeed(this.session, isPast, {
      version: this.version,
      journalPathLabel: shortenHomePath(this.journalDir),
      getViewportRows: () => Math.max(8, (this.terminal.rows || process.stdout.rows || 24) - 10),
      onCleanupImage: (seq) => {
        if (process.stdout.writable) process.stdout.write(seq);
      },
    });
    this.editor = new JournalEditor(this.tui, commands);
    this.editor.onReadOnlyAttempt = () => this.notifyReadOnly();
    this.footer = new FooterBar(this.journalDir, this.devMode);
    this.applyDayMode(isPast, this.session.date);

    if (restored) {
      if (restored.reviseState && this.session.tree.getNode(restored.reviseState.targetId)) {
        this.editor.setReviseState(restored.reviseState);
      }
      if (restored.draft) {
        this.editor.setText(restored.draft);
      }
    }

    this.editor.onSubmit = (rawText) => {
      this.handleEditorSubmit(rawText);
    };

    this.tui.addInputListener((data) => this.handleGlobalInput(data));

    this.attachSessionWatcher();
    this.armMidnightTimer();
    this.armClockTimer();
    if (restored) {
      this.showNotice("Reloaded latest build (dev)", "success");
    }
    this.mountWorkspaceComponents();
  }

  private attachSessionWatcher(): void {
    if (!this.session) return;
    this.session.watchExternalChanges(() => {
      if (this.stopped || !this.session) return;
      const revise = this.editor?.getReviseState();
      if (revise && !this.session.tree.getNode(revise.targetId)) {
        this.editor?.setReviseState(null);
      }
      // Clear entry cache so in-place external edits to existing lines re-render cleanly.
      this.feed?.invalidate();
      this.header?.update(this.session, this.todayDate);
      this.activeTreeOverlay?.refresh();
      this.tui.requestRender();
    });
  }

  private handleGlobalInput(data: string): { consume?: boolean } | undefined {
    // When an overlay is open, let it handle all keys directly.
    if (this.tui.hasOverlay()) {
      return undefined;
    }

    if (matchesKey(data, Key.ctrl("t"))) {
      this.openTreeOverlay();
      return { consume: true };
    }

    if (matchesKey(data, Key.ctrl("o"))) {
      this.openResumeOverlay();
      return { consume: true };
    }

    if (this.devMode && matchesKey(data, Key.ctrl("r"))) {
      this.triggerDevReload();
      return { consume: true };
    }

    if (matchesKey(data, Key.escape)) {
      if (this.editor?.getReviseState()) {
        this.editor.setReviseState(null);
        this.editor.setText("");
        this.showNotice("Edit cancelled", "info");
        this.tui.requestRender();
        return { consume: true };
      }
      return undefined;
    }

    if (matchesKey(data, Key.ctrl("c"))) {
      if (this.editor?.getReviseState()) {
        this.editor.setReviseState(null);
        this.editor.setText("");
        this.showNotice("Edit cancelled", "info");
        this.tui.requestRender();
        return { consume: true };
      }

      const currentText = this.editor?.getText() ?? "";
      if (currentText.length > 0) {
        this.editor?.setText("");
        if (this.pendingRolloverDate && this.session?.date === this.todayDate) {
          const nextDate = this.pendingRolloverDate;
          this.pendingRolloverDate = null;
          this.todayDate = nextDate;
          this.switchSession(nextDate, true);
          this.showNotice(`Draft cleared · rolled over to ${nextDate}`, "info");
        } else {
          this.showNotice("Draft cleared · use /quit to exit", "info");
        }
      } else {
        this.showNotice("Use /quit to exit eko", "info");
      }
      this.tui.requestRender();
      return { consume: true };
    }

    return undefined;
  }

  private handleEditorSubmit(rawText: string): void {
    if (!this.session || !this.editor || !this.feed || !this.header) return;

    const trimmed = rawText.trim();
    if (!trimmed) {
      return;
    }

    const now = new Date();
    const realToday = formatLocalDate(now);

    // 1. Handle active in-place edit (created from /tree -> e) BEFORE any midnight rollover
    // so editing an entry right across 00:00 saves the edit to its original day.
    const reviseState = this.editor.getReviseState();
    if (reviseState) {
      try {
        const { changed } = this.session.editEntry(reviseState.targetId, rawText.trimEnd(), now);
        this.editor.setReviseState(null);
        this.editor.setText("");
        if (!changed) {
          this.showNotice("No changes", "info");
        } else if (realToday !== this.todayDate || this.pendingRolloverDate) {
          this.todayDate = realToday;
          this.pendingRolloverDate = null;
          this.applyDayMode(this.session.date !== this.todayDate, this.session.date);
          this.refreshSessionViews();
          this.showNotice(
            `Saved edit to ${this.session.date} · /today for ${realToday}`,
            "success",
          );
        } else {
          this.refreshSessionViews();
          this.showNotice(`Edited [${reviseState.targetTime}]`, "success");
        }
      } catch (err) {
        this.showNotice(err instanceof Error ? err.message : String(err), "error");
      }
      this.tui.requestRender(true);
      return;
    }

    // 2. Handle slash commands
    if (trimmed.startsWith("/")) {
      this.editor.setText("");
      this.executeSlashCommand(trimmed);
      return;
    }

    // Past days are a reading surface. Today is the only day that accepts new entries.
    if (this.session.date !== this.todayDate) {
      this.notifyReadOnly();
      return;
    }

    // 3. Strict 00:00 rollover on Enter when a draft crossed midnight:
    // flips visually now and links the new day back to the previous journal.
    const wasOnOldToday = this.session.date === this.todayDate;
    const crossedMidnight = realToday !== this.todayDate || this.pendingRolloverDate !== null;
    if (wasOnOldToday && crossedMidnight && this.journalDir) {
      const continuedFrom: ContinuedFromRef = {
        date: this.session.date,
        entryId: this.session.tree.activeLeafId,
        file: `${this.session.date}.jsonl`,
      };
      this.todayDate = realToday;
      this.pendingRolloverDate = null;
      this.switchSession(realToday, true, now, continuedFrom);
      this.session.appendEntry(rawText.trimEnd(), now);
      this.editor.addToHistory(rawText.trimEnd());
      this.editor.setText("");
      this.refreshSessionViews();
      this.scrollView?.scrollToEnd();
      this.showNotice(`Rolled over to ${realToday} (continued from ${continuedFrom.date})`, "info");
      this.tui.requestRender(true);
      return;
    }

    // 4. Normal journal entry append
    this.session.appendEntry(rawText.trimEnd(), now);
    this.editor.addToHistory(rawText.trimEnd());
    this.editor.setText("");
    this.refreshSessionViews();
    this.scrollView?.scrollToEnd();
    this.tui.requestRender();
  }

  private executeSlashCommand(input: string): void {
    const parts = input.slice(1).trim().split(/\s+/);
    const cmd = (parts[0] ?? "").toLowerCase();
    const arg = parts.slice(1).join(" ").trim();

    switch (cmd) {
      case "tree":
        this.openTreeOverlay();
        break;
      case "archive":
      case "open":
        this.openResumeOverlay();
        break;
      case "prev":
      case "back":
        this.jumpToPreviousJournal();
        break;
      case "next":
        this.jumpToNextJournal();
        break;
      case "today":
        this.jumpToToday();
        break;
      case "dir":
        if (arg) {
          this.performDirectoryMigration(arg);
        } else {
          this.openDirOverlay();
        }
        break;
      case "help":
        this.openHelpOverlay();
        break;
      case "tutorial":
        if (this.devMode) {
          this.showTutorial(true);
        } else {
          this.showNotice("/tutorial is only available in dev mode (run: eko --dev)", "warn");
          this.tui.requestRender();
        }
        break;
      case "reload":
        if (this.devMode) {
          this.triggerDevReload();
        } else {
          this.showNotice("/reload is only available in dev mode (run: eko --dev)", "warn");
          this.tui.requestRender();
        }
        break;
      case "quit":
      case "exit":
      case "q":
        this.shutdown();
        break;
      default:
        this.showNotice(`Unknown command: /${cmd}`, "warn");
        this.tui.requestRender();
        break;
    }
  }

  private openTreeOverlay(): void {
    if (!this.session) return;
    this.closeOverlay();

    const maxVisible = Math.max(6, Math.floor(this.terminal.rows * 0.55) - 2);
    const overlay = new TreeOverlay(
      this.session,
      {
        onSelectNode: (nodeId) => {
          if (!this.session) return;
          if (this.session.date !== this.todayDate) {
            this.session.previewNode(nodeId);
            this.closeOverlay();
            this.tui.resetTextSelection();
            this.refreshSessionViews();
            this.scrollView?.scrollToEnd();
            this.showNotice("Viewing branch", "info");
            this.tui.requestRender(true);
            return;
          }
          this.session.selectNode(nodeId);
          this.closeOverlay();
          this.tui.resetTextSelection();
          this.refreshSessionViews();
          this.scrollView?.scrollToEnd();
          this.showNotice("Switched active branch", "info");
          this.tui.requestRender(true);
        },
        onEditNode: (nodeId) => {
          if (!this.session || !this.editor) return;
          if (this.session.date !== this.todayDate) {
            this.notifyReadOnly();
            return;
          }
          const node = this.session.tree.getNode(nodeId);
          this.closeOverlay();
          if (!node) return;
          this.editor.setReviseState({
            targetId: node.entry.id,
            targetTime: formatTimeHHMM(node.entry.ts),
          });
          this.editor.setText(node.entry.text);
          this.tui.requestRender(true);
        },
        onSetLabel: (nodeId, label) => {
          if (!this.session) return;
          if (this.session.date !== this.todayDate) {
            this.notifyReadOnly();
            return;
          }
          this.session.setLabel(nodeId, label);
          this.refreshSessionViews();
          this.tui.requestRender();
        },
        onDeleteNode: (nodeId) => {
          if (!this.session) return;
          if (this.session.date !== this.todayDate) {
            this.notifyReadOnly();
            return;
          }
          const node = this.session.tree.getNode(nodeId);
          const stamp = node ? formatTimeHHMM(node.entry.ts) : "";
          try {
            this.session.deleteEntry(nodeId);
            this.refreshSessionViews();
            this.activeTreeOverlay?.refresh();
            this.showNotice(stamp ? `Deleted [${stamp}]` : "Deleted entry", "info");
          } catch (err) {
            this.showNotice(err instanceof Error ? err.message : String(err), "error");
          }
          this.tui.requestRender();
        },
        onClose: () => {
          this.closeOverlay();
          this.tui.requestRender();
        },
        onWriteBlocked: () => this.notifyReadOnly(),
      },
      maxVisible,
      { readOnly: this.session.date !== this.todayDate },
    );

    this.activeTreeOverlay = overlay;
    this.activeOverlay = this.openModal(overlay, {
      width: this.popupWidth(),
      maxHeight: "80%",
      anchor: "center",
    });
    this.tui.requestRender();
  }

  private openResumeOverlay(): void {
    if (!this.journalDir || !this.session) return;
    this.closeOverlay();

    const summaries = listDaySummaries(this.journalDir);
    const maxVisible = Math.max(5, Math.floor(this.terminal.rows * 0.5) - 2);
    const overlay = new ResumeOverlay(
      summaries,
      this.session.date,
      this.todayDate,
      {
        onSelectDate: (date) => {
          this.closeOverlay();
          if (this.session && date === this.session.date) {
            this.tui.requestRender();
            return;
          }
          this.switchSession(date, date === this.todayDate);
          this.showNotice(
            date === this.todayDate ? `Returned to today (${date})` : `Opened journal ${date}`,
            "info",
          );
          this.tui.requestRender(true);
        },
        onClose: () => {
          this.closeOverlay();
          this.tui.requestRender();
        },
      },
      maxVisible,
    );

    this.activeOverlay = this.openModal(overlay, {
      width: this.popupWidth(),
      maxHeight: "80%",
      anchor: "center",
    });
    this.tui.requestRender();
  }

  private openDirOverlay(): void {
    if (!this.journalDir) return;
    this.closeOverlay();

    const overlay = new DirOverlay({
      mode: "migrate",
      initialPath: shortenHomePath(this.journalDir),
      currentDir: this.journalDir,
      onConfirm: (targetDir) => {
        const err = this.performDirectoryMigration(targetDir);
        if (!err) {
          this.closeOverlay();
          this.tui.requestRender(true);
        }
        return err;
      },
      onCancel: () => {
        this.closeOverlay();
        this.tui.requestRender();
      },
    });

    this.activeOverlay = this.openModal(overlay, {
      width: this.popupWidth(),
      anchor: "center",
    });
    this.tui.requestRender();
  }

  private performDirectoryMigration(targetDir: string): string | null {
    if (!this.journalDir || !this.session || !this.footer) {
      return "Journal directory is not initialized.";
    }
    try {
      const result = migrateJournalDirectory(this.journalDir, targetDir);
      this.journalDir = result.toDir;
      this.session.rebindDirectory(result.toDir);
      this.footer.setJournalDir(result.toDir);
      this.showNotice(
        `Moved ${result.movedCount} ${result.movedCount === 1 ? "journal" : "journals"} to ${shortenHomePath(result.toDir)}`,
        "success",
      );
      this.tui.requestRender();
      return null;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.showNotice(msg, "error");
      this.tui.requestRender();
      return msg;
    }
  }

  private jumpToPreviousJournal(): void {
    if (!this.journalDir || !this.session) return;
    const ref = this.session.header.continuedFrom;
    if (ref) {
      this.pendingRolloverDate = null;
      this.todayDate = formatLocalDate();
      this.switchSession(ref.date, false);
      this.showNotice(`Opened linked journal ${ref.date}`, "info");
      this.tui.requestRender(true);
      return;
    }

    const dates = listJournalFiles(this.journalDir)
      .map((f) => f.match(JOURNAL_FILENAME_RE)?.[1])
      .filter((d): d is string => Boolean(d));
    const prevDate = neighborJournalDate(dates, this.session.date, "older");
    if (!prevDate) {
      this.showNotice("This is the earliest journal", "info");
      this.tui.requestRender();
      return;
    }
    this.pendingRolloverDate = null;
    this.todayDate = formatLocalDate();
    this.switchSession(prevDate, false);
    this.showNotice(`Opened journal ${prevDate}`, "info");
    this.tui.requestRender(true);
  }

  private jumpToNextJournal(): void {
    if (!this.journalDir || !this.session) return;
    const dates = listJournalFiles(this.journalDir)
      .map((f) => f.match(JOURNAL_FILENAME_RE)?.[1])
      .filter((d): d is string => Boolean(d));
    const nextDate = neighborJournalDate(dates, this.session.date, "newer");
    if (!nextDate) {
      this.showNotice("This is the latest journal", "info");
      this.tui.requestRender();
      return;
    }
    this.pendingRolloverDate = null;
    this.todayDate = formatLocalDate();
    this.switchSession(nextDate, false);
    this.showNotice(`Opened journal ${nextDate}`, "info");
    this.tui.requestRender(true);
  }

  private jumpToToday(): void {
    this.todayDate = formatLocalDate();
    this.pendingRolloverDate = null;
    if (this.session && this.session.date === this.todayDate) {
      this.showNotice("Already on today's journal", "info");
      this.tui.requestRender();
      return;
    }
    this.switchSession(this.todayDate, true);
    this.showNotice(`Returned to today (${this.todayDate})`, "info");
    this.tui.requestRender(true);
  }

  /**
   * Single-session memory swap: disposes the current DaySession from memory
   * before loading the target day from disk.
   */
  private switchSession(
    date: string,
    createIfMissing: boolean,
    now: Date = new Date(),
    continuedFrom?: ContinuedFromRef,
  ): void {
    if (!this.journalDir || !this.feed || !this.header || !this.editor) return;

    if (this.session) {
      this.session.dispose();
      this.session = null;
    }

    const next = createIfMissing
      ? DaySession.openOrCreate(this.journalDir, date, now, continuedFrom)
      : (DaySession.openExisting(this.journalDir, date) ??
        DaySession.openOrCreate(this.journalDir, date, now, continuedFrom));

    this.session = next;
    const isPast = next.date !== this.todayDate;

    this.tui.resetTextSelection();
    this.editor.setReviseState(null);
    this.applyDayMode(isPast, next.date);
    this.header.update(next, this.todayDate);
    this.feed.setSession(next, isPast);
    this.scrollView?.scrollToEnd();
    this.attachSessionWatcher();
  }

  private clearWorkspaceBackground(): void {
    this.feed?.dispose();
    const rows = Math.max(1, this.terminal.rows || process.stdout.rows || 24);
    const blank: Component = {
      invalidate() {},
      render: () => Array.from({ length: rows }, () => ""),
    };
    this.tui.setLayoutRoot(blank);
  }

  private popupWidth(): number {
    const columns = this.terminal.columns || process.stdout.columns || 80;
    return readingPopupWidth(columns);
  }

  private applyDayMode(isPast: boolean, date: string): void {
    this.editor?.setDayContext(isPast, date);
  }

  private openHelpOverlay(): void {
    this.closeOverlay();
    const overlay = new HelpOverlay({
      version: this.version,
      devMode: this.devMode,
      onClose: () => {
        this.closeOverlay();
        this.tui.requestRender();
      },
    });
    this.activeOverlay = this.openModal(overlay, {
      width: this.popupWidth(),
      maxHeight: "80%",
      anchor: "center",
    });
    this.tui.requestRender();
  }

  private notifyReadOnly(): void {
    this.showNotice("Past day is read-only · /today to write", "warn");
    this.tui.requestRender();
  }

  private refreshSessionViews(): void {
    if (!this.session || !this.header || !this.feed) return;
    this.header.update(this.session, this.todayDate);
    this.feed.markDirty();
  }

  private openModal(component: Component, options: OverlayOptions): OverlayHandle {
    const handle = this.tui.showOverlay(component, options);
    setFieldScrim(true);
    return handle;
  }

  private closeOverlay(): void {
    this.activeTreeOverlay = null;
    if (this.activeOverlay) {
      this.activeOverlay.hide();
      this.activeOverlay = null;
    }
    setFieldScrim(this.tui.hasOverlay());
    if (this.editor) {
      this.tui.setFocus(this.editor);
    }
  }

  private showNotice(text: string, kind: StatusNotice["kind"]): void {
    if (!this.footer) return;
    if (this.noticeTimer) {
      clearTimeout(this.noticeTimer);
      this.noticeTimer = null;
    }
    this.footer.setNotice({ text, kind });
    this.noticeTimer = setTimeout(() => {
      this.footer?.setNotice(null);
      this.noticeTimer = null;
      if (!this.stopped) {
        this.tui.requestRender();
      }
    }, 4000);
  }

  /**
   * Strict 00:00 local midnight rollover timer.
   * - If the editor is empty while on today, rolls over cleanly immediately (no link).
   * - If the user is mid-draft (or revising), defers the visual flip until Enter so
   *   we never yank the screen away mid-sentence, and links the new day via `continuedFrom`.
   */
  private armMidnightTimer(): void {
    if (this.midnightTimer) {
      clearTimeout(this.midnightTimer);
    }
    const delay = msUntilNextMidnight();
    this.midnightTimer = setTimeout(() => {
      if (this.stopped) return;
      const now = new Date();
      const newToday = formatLocalDate(now);
      if (newToday !== this.todayDate) {
        const wasOnOldToday = this.session?.date === this.todayDate;
        const hasDraftOrRevise =
          (this.editor?.getText().length ?? 0) > 0 || Boolean(this.editor?.getReviseState());

        if (wasOnOldToday && hasDraftOrRevise) {
          // Defer the visual flip until Enter (or draft clear) so typing isn't interrupted.
          this.pendingRolloverDate = newToday;
        } else if (wasOnOldToday && this.journalDir) {
          this.todayDate = newToday;
          this.pendingRolloverDate = null;
          this.switchSession(newToday, true, now);
          this.showNotice(`Midnight rollover → ${newToday}`, "info");
          this.tui.requestRender(true);
        } else if (this.header && this.session) {
          this.todayDate = newToday;
          this.pendingRolloverDate = null;
          this.header.update(this.session, this.todayDate);
          this.tui.requestRender();
        }
      }
      this.armMidnightTimer();
    }, delay);
  }

  private armClockTimer(): void {
    if (this.clockTimer) {
      clearInterval(this.clockTimer);
    }
    let lastMinute = formatTimeHHMM();
    this.clockTimer = setInterval(() => {
      if (this.stopped) return;
      let needsRender = false;
      const currentMinute = formatTimeHHMM();
      if (currentMinute !== lastMinute) {
        lastMinute = currentMinute;
        this.editor?.invalidate();
        needsRender = true;
      }
      // Periodic stat fallback in case fs.watch missed an event (e.g., iCloud/network drives).
      if (this.session?.reloadIfChanged()) {
        this.feed?.invalidate();
        this.header?.update(this.session, this.todayDate);
        this.activeTreeOverlay?.refresh();
        needsRender = true;
      }
      if (needsRender) {
        this.tui.requestRender();
      }
    }, 10_000);
  }

  private triggerDevReload(): void {
    if (this.reloadStatePath && this.session) {
      const state: ReloadState = {
        date: this.session.date,
        draft: this.editor?.getText() ?? "",
        reviseState: this.editor?.getReviseState() ?? null,
      };
      try {
        fs.writeFileSync(this.reloadStatePath, JSON.stringify(state), "utf8");
      } catch {
        // Proceed with reload even if state snapshot could not be written.
      }
    }
    this.shutdown(EXIT_CODE_RELOAD);
  }

  shutdown(exitCode = 0): void {
    if (this.stopped) return;
    this.stopped = true;
    this.feed?.dispose();
    if (this.midnightTimer) clearTimeout(this.midnightTimer);
    if (this.clockTimer) clearInterval(this.clockTimer);
    if (this.noticeTimer) clearTimeout(this.noticeTimer);
    if (this.session) {
      this.session.dispose();
      this.session = null;
    }
    this.terminal.setProgramStatus({ state: "clear" });
    this.tui.stop();
    process.exit(exitCode);
  }
}
