import { type Component, type Focusable, Key, matchesKey, truncateToWidth } from "@earendil-works/pi-tui";
import { theme } from "../theme.js";
import { renderBoxFrame } from "./box-frame.js";

export interface HelpOverlayOptions {
  version: string;
  devMode?: boolean;
  onClose: () => void;
}

interface HelpRow {
  key: string;
  detail: string;
  devOnly?: boolean;
}

const HELP_ROWS: readonly HelpRow[] = [
  { key: "Enter", detail: "Add an entry on today" },
  { key: "Shift+Enter", detail: "Newline inside an entry" },
  { key: "Ctrl+C", detail: "Clear the draft, or cancel an edit" },
  { key: "/help", detail: "Show this menu" },
  { key: "/tree", detail: "Branches, edit, label, delete (Ctrl+T)" },
  { key: "/archive", detail: "Past journals (Ctrl+O, /open)" },
  { key: "/prev", detail: "Linked previous journal, or the prior day" },
  { key: "/next", detail: "Next newer journal" },
  { key: "/today", detail: "Return to today" },
  { key: "/dir", detail: "Change the journal directory" },
  { key: "/tutorial", detail: "Replay the first-run dialog", devOnly: true },
  { key: "/reload", detail: "Reload the latest build (Ctrl+R)", devOnly: true },
  { key: "/quit", detail: "Exit eko" },
];

const KEY_COLUMN = 14;

export class HelpOverlay implements Component, Focusable {
  focused = false;
  readonly capturesViewportInput = true;

  private readonly version: string;
  private readonly devMode: boolean;
  private readonly onClose: () => void;

  constructor(options: HelpOverlayOptions) {
    this.version = options.version.replace(/^v/, "");
    this.devMode = Boolean(options.devMode);
    this.onClose = options.onClose;
  }

  invalidate(): void {
    // Stateless overlay.
  }

  handleInput(data: string): void {
    if (
      matchesKey(data, Key.escape) ||
      matchesKey(data, Key.enter) ||
      matchesKey(data, Key.ctrl("c")) ||
      data === "q"
    ) {
      this.onClose();
    }
  }

  render(width: number): readonly string[] {
    const innerWidth = Math.max(20, width - 4);
    const body: string[] = [theme.brand(`v${this.version}`), theme.border("─".repeat(innerWidth)), ""];

    for (const row of HELP_ROWS) {
      if (row.devOnly && !this.devMode) continue;
      const key = row.key.padEnd(KEY_COLUMN);
      const detailWidth = Math.max(8, innerWidth - KEY_COLUMN - 1);
      body.push(`${theme.accent(key)} ${theme.muted(truncateToWidth(row.detail, detailWidth, "…"))}`);
    }

    body.push("");
    body.push(theme.muted("Past days are read-only. /today writes again."));

    return renderBoxFrame("HELP", body, width, theme.muted("Esc close"));
  }
}
