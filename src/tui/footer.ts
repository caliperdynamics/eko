import { type Component, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import { shortenHomePath } from "../config.js";
import { applyFieldScrim, caliper, theme } from "./theme.js";

export interface StatusNotice {
  text: string;
  kind: "info" | "success" | "warn" | "error";
}

export class FooterBar implements Component {
  private journalDir: string;
  private notice: StatusNotice | null = null;

  constructor(journalDir: string, _devMode = false) {
    this.journalDir = journalDir;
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
      left = " " + footerHints();
    }

    const right = theme.muted(shortenHomePath(this.journalDir)) + " ";
    const leftW = visibleWidth(left);
    const rightW = visibleWidth(right);

    if (leftW + rightW + 2 <= width) {
      return applyFieldScrim([left + " ".repeat(width - leftW - rightW) + right]);
    }
    return applyFieldScrim([truncateToWidth(left, width)]);
  }
}

function footerHints(): string {
  return caliper.inkMute("Shift+Enter: newline | /help: commands | /quit: quit");
}
