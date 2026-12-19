import { type Component, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import type { DaySession } from "../store/day-session.js";
import { formatDayLabel } from "../utils/time.js";
import { readingFrame } from "./feed.js";
import { theme } from "./theme.js";

export class HeaderBar implements Component {
  private session: DaySession;
  private todayDate: string;
  private readonly devMode: boolean;
  private cachedWidth = -1;
  private cachedLines: string[] | null = null;

  constructor(session: DaySession, todayDate: string, devMode = false) {
    this.session = session;
    this.todayDate = todayDate;
    this.devMode = devMode;
  }

  update(session: DaySession, todayDate: string): void {
    this.session = session;
    this.todayDate = todayDate;
    this.invalidate();
  }

  invalidate(): void {
    this.cachedWidth = -1;
    this.cachedLines = null;
  }

  render(width: number): readonly string[] {
    if (this.cachedLines && this.cachedWidth === width) {
      return this.cachedLines;
    }

    const isPast = this.session.date !== this.todayDate;
    const activeEntries = this.session.getActiveBranch().length;
    const totalEntries = this.session.tree.getEntryCount();
    const branchCount = this.session.tree.getBranchCount();
    const words = this.session.getActiveWordCount();

    const leftParts: string[] = [
      theme.brand("EKO"),
      ...(this.devMode ? [theme.branchBadge("[DEV]")] : []),
      theme.muted("·"),
      theme.date(formatDayLabel(this.session.date)),
    ];

    if (isPast) {
      leftParts.push(theme.pastBadge("PAST"));
    }

    if (branchCount > 1) {
      leftParts.push(theme.branchBadge(`⎇ ${branchCount} branches`));
    }

    const activeNode = this.session.tree.getNode(this.session.tree.activeLeafId);
    if (activeNode?.label) {
      leftParts.push(theme.label(`[${activeNode.label}]`));
    }

    const entryStr =
      activeEntries === totalEntries
        ? `${activeEntries} ${activeEntries === 1 ? "entry" : "entries"}`
        : `${activeEntries}/${totalEntries} entries`;
    const rightStr = theme.muted(`${entryStr} · ${words}w`);

    const frame = readingFrame(width);
    const inner = frame.active ? frame.width : width;
    const leftStr = " " + leftParts.join(" ");
    const rightPadded = rightStr + " ";

    const leftW = visibleWidth(leftStr);
    const rightW = visibleWidth(rightPadded);

    let topLine: string;
    if (leftW + rightW + 2 <= inner) {
      topLine = leftStr + " ".repeat(inner - leftW - rightW) + rightPadded;
    } else {
      topLine = truncateToWidth(leftStr, inner);
    }

    const rule = theme.border("─".repeat(Math.max(1, inner)));
    const prefix = frame.active ? " ".repeat(frame.left) : "";
    this.cachedWidth = width;
    this.cachedLines = [prefix + topLine, prefix + rule];
    return this.cachedLines;
  }
}
