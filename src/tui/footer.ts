import { type Component, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import { shortenHomePath } from "../config.js";
import { readingFrame } from "./feed.js";
import { theme } from "./theme.js";

export interface StatusNotice {
  text: string;
  kind: "info" | "success" | "warn" | "error";
}

export class FooterBar implements Component {
  private journalDir: string;
  private readonly devMode: boolean;
  private readOnly = false;
  private notice: StatusNotice | null = null;

  constructor(journalDir: string, devMode = false) {
    this.journalDir = journalDir;
    this.devMode = devMode;
  }

  setReadOnly(readOnly: boolean): void {
    this.readOnly = readOnly;
  }

  setJournalDir(dir: string): void {
    this.journalDir = dir;
  }

  setNotice(notice: StatusNotice | null): void {
    this.notice = notice;
  }

  invalidate(): void {
    // Lightweight single-line component; always computed freshly.
  }

  render(width: number): readonly string[] {
    const frame = readingFrame(width);
    const inner = frame.active ? frame.width : width;
    let left: string;
    if (this.notice) {
      const styler =
        this.notice.kind === "error"
          ? theme.error
          : this.notice.kind === "warn"
            ? theme.warn
            : this.notice.kind === "success"
              ? theme.success
              : theme.accent;
      left = " " + styler(this.notice.text);
    } else {
      const hints = this.readOnly
        ? this.devMode
          ? "read-only · /today to write · /tree · /archive · /reload (Ctrl+R) · /quit"
          : "read-only · /today to write · /tree · /archive · /dir · /quit"
        : this.devMode
          ? "Enter send · Shift+Enter newline · /tree · /archive · /reload (Ctrl+R) · /quit"
          : "Enter send · Shift+Enter newline · /tree · /archive · /dir · /quit";
      left = " " + theme.muted(hints);
    }

    const right = theme.muted(shortenHomePath(this.journalDir)) + " ";
    const leftW = visibleWidth(left);
    const rightW = visibleWidth(right);

    const line =
      leftW + rightW + 2 <= inner
        ? left + " ".repeat(inner - leftW - rightW) + right
        : truncateToWidth(left, inner);
    return [frame.active ? " ".repeat(frame.left) + line : line];
  }
}
