import path from "node:path";
import { pathToFileURL } from "node:url";
import { type Component, hyperlink, wrapTextWithAnsi } from "@earendil-works/pi-tui";
import type { DaySession } from "../store/day-session.js";
import type { EntryNode } from "../store/types.js";
import { formatDayLabel, formatTimeHHMM } from "../utils/time.js";
import { clearEkoLogoImage, renderEkoLogoStack } from "./logo.js";
import { caliper, styleProse, theme } from "./theme.js";

const MAX_READING_MEASURE = 92;
/** Half the spare width, so the entry column sits in the center. */
const LEFT_PAD_RATIO = 0.5;
/** Cap on the left gutter so an extremely wide terminal still centers. */
const LEFT_PAD_MAX = 512;

/**
 * Centered reading measure. The gutter stays 0 when there is no spare width,
 * so narrow terminals fill as before.
 */
export function readingLayout(width: number): { measure: number; leftPad: number } {
  const measure = Math.max(12, Math.min(width - 4, MAX_READING_MEASURE));
  const spare = Math.max(0, width - 4 - measure);
  const leftPad = Math.min(LEFT_PAD_MAX, Math.floor(spare * LEFT_PAD_RATIO));
  return { measure, leftPad };
}

/** Popup window: 10 columns wider than the reading measure, never wider than the terminal. */
export function popupWidth(terminalWidth: number): number {
  const { measure } = readingLayout(terminalWidth);
  return Math.max(24, Math.min(terminalWidth, measure + 10));
}

/**
 * Where a column-aligned box would sit. The prompt itself stays full width.
 * Tests use this to find the entry column. On a narrow terminal `active` is false.
 */
export interface ReadingFrame {
  active: boolean;
  left: number;
  width: number;
  measure: number;
}

export function readingFrame(width: number): ReadingFrame {
  const { measure, leftPad } = readingLayout(width);
  // "│  > " is 5 cols. The feed text starts at leftPad + 2, so the border
  // sits 3 columns left of the gutter. Below that, keep the full-bleed box.
  if (leftPad < 3) {
    return { active: false, left: 0, width, measure };
  }
  const left = leftPad - 3;
  const frameWidth = Math.min(width - left, measure + 8);
  return { active: true, left, width: frameWidth, measure };
}

interface EntryCacheItem {
  width: number;
  label?: string;
  text: string;
  editedAt?: string;
  lines: readonly string[];
}

/**
 * Renders the active root -> leaf branch of the current DaySession.
 * Caches wrapped ANSI lines per entry AND caches the assembled lines array so
 * TuiMainScreen reuses unchanged offscreen lines by reference identity.
 */
export interface JournalFeedOptions {
  version?: string;
  journalPathLabel?: string;
  getViewportRows?: () => number;
  onCleanupImage?: (seq: string) => void;
}

export class JournalFeed implements Component {
  private session: DaySession;
  private isPastDay = false;
  private readonly options: JournalFeedOptions;
  private entryCache = new Map<string, EntryCacheItem>();
  private cachedWidth = -1;
  private cachedRows = -1;
  private cachedVersion = -1;
  private version = 0;
  private cachedLines: readonly string[] | null = null;
  private welcomeImageId: number | undefined;

  constructor(session: DaySession, isPastDay = false, options: JournalFeedOptions = {}) {
    this.session = session;
    this.isPastDay = isPastDay;
    this.options = options;
  }

  setSession(session: DaySession, isPastDay: boolean): void {
    this.clearWelcomeImage();
    this.session = session;
    this.isPastDay = isPastDay;
    this.entryCache.clear();
    this.invalidate();
  }

  dispose(): void {
    this.clearWelcomeImage();
  }

  private clearWelcomeImage(): void {
    if (this.welcomeImageId !== undefined) {
      clearEkoLogoImage(this.welcomeImageId, this.options.onCleanupImage);
      this.welcomeImageId = undefined;
    }
  }

  markDirty(): void {
    this.version++;
    this.cachedLines = null;
  }

  invalidate(): void {
    this.entryCache.clear();
    this.version++;
    this.cachedWidth = -1;
    this.cachedRows = -1;
    this.cachedLines = null;
  }

  private renderEntry(node: EntryNode, width: number): readonly string[] {
    const cached = this.entryCache.get(node.entry.id);
    if (
      cached &&
      cached.width === width &&
      cached.label === node.label &&
      cached.text === node.entry.text &&
      cached.editedAt === node.entry.editedAt
    ) {
      return cached.lines;
    }

    const hhmm = formatTimeHHMM(node.entry.ts);
    const margin = "  ";
    const { measure, leftPad } = this.layoutFor(width);
    const lead = " ".repeat(leftPad) + margin;

    const headerParts: string[] = [theme.timestamp(hhmm)];
    if (node.label) {
      headerParts.push(theme.label(`[${node.label}]`));
    }
    if (node.entry.editedAt || (node.entry.history && node.entry.history.length > 0) || node.entry.revises) {
      headerParts.push(theme.revised("✎"));
    }

    const out: string[] = [lead + headerParts.join("  ")];

    const styledText = styleProse(node.entry.text);
    const rawLines = styledText.split("\n");
    for (const paragraph of rawLines) {
      const wrapped =
        paragraph.length === 0 ? [""] : wrapTextWithAnsi(paragraph, measure);
      for (const line of wrapped) {
        out.push(lead + line);
      }
    }

    this.entryCache.set(node.entry.id, {
      width,
      label: node.label,
      text: node.entry.text,
      editedAt: node.entry.editedAt,
      lines: out,
    });
    return out;
  }

  /** Centered reading measure. Narrow terminals stay full-bleed. */
  private layoutFor(width: number): { measure: number; leftPad: number } {
    return readingLayout(width);
  }

  private renderContinuedBanner(): string | null {
    const ref = this.session.header.continuedFrom;
    if (!ref) return null;
    const prevPath = path.join(this.session.journalDir, ref.file);
    const fileUrl = pathToFileURL(prevPath).href;
    const linkedLabel = hyperlink(theme.link(formatDayLabel(ref.date)), fileUrl);
    return `  ${theme.muted("↳ continued from")} ${linkedLabel} ${theme.muted("(/prev)")}`;
  }

  private renderEmptyWelcome(width: number, viewportRows: number, continuedLine: string | null): string[] {
    const center = (plain: string, styled: string): string => {
      const pad = Math.max(0, Math.floor((width - plain.length) / 2));
      return " ".repeat(pad) + styled;
    };

    const tagline = "A calm captain's log for interstitial journaling.";
    const metaParts: string[] = [];
    if (this.options.version) metaParts.push(`v${this.options.version.replace(/^v/, "")}`);
    metaParts.push(formatDayLabel(this.session.date));
    if (this.options.journalPathLabel) metaParts.push(this.options.journalPathLabel);
    const meta = metaParts.join(" · ");
    const hint = "Write below and press Enter to log.";

    const showLogo = width >= 30 && viewportRows >= 12;
    let logoLines: string[] = [];
    if (showLogo) {
      const rendered = renderEkoLogoStack(width, Math.min(8, viewportRows - 8), this.welcomeImageId);
      this.welcomeImageId = rendered.kittyImageId;
      logoLines = rendered.lines;
    } else {
      this.clearWelcomeImage();
      logoLines = [center("EKO", theme.brand("EKO"))];
    }

    const block: string[] = [
      ...logoLines,
      "",
      center(tagline, caliper.inkSoft(tagline)),
      center(meta, caliper.inkMute(meta)),
      "",
      center(hint, caliper.plateBarFg(hint)),
    ];

    const { leftPad } = this.layoutFor(width);
    const pad = " ".repeat(leftPad);
    const topLines: string[] = continuedLine ? ["", pad + continuedLine] : [];
    const available = Math.max(block.length + 2, viewportRows - topLines.length);
    const topPad = Math.max(1, Math.floor((available - block.length) / 2));
    const out: string[] = [...topLines];
    for (let i = 0; i < topPad; i++) out.push("");
    out.push(...block, "");
    return out;
  }

  render(width: number): readonly string[] {
    const viewportRows = this.options.getViewportRows?.() ?? 0;
    if (
      this.cachedLines &&
      this.cachedWidth === width &&
      this.cachedRows === viewportRows &&
      this.cachedVersion === this.version
    ) {
      return this.cachedLines;
    }

    const { measure, leftPad } = this.layoutFor(width);
    const pad = " ".repeat(leftPad);
    const continuedLine = this.renderContinuedBanner();
    const branch = this.session.getActiveBranch();
    if (branch.length === 0) {
      if (this.isPastDay) {
        this.clearWelcomeImage();
        const msg =
          "  No entries on this branch. Press /tree to inspect branches or /today to return.";
        const wrapped = wrapTextWithAnsi(theme.muted(msg), measure).map((l) => pad + l);
        this.cachedWidth = width;
        this.cachedRows = viewportRows;
        this.cachedVersion = this.version;
        this.cachedLines = continuedLine
          ? ["", pad + continuedLine, "", ...wrapped, ""]
          : ["", ...wrapped, ""];
        return this.cachedLines;
      }

      this.cachedWidth = width;
      this.cachedRows = viewportRows;
      this.cachedVersion = this.version;
      this.cachedLines = this.renderEmptyWelcome(width, viewportRows, continuedLine);
      return this.cachedLines;
    }

    // Once entries exist, remove any active empty-day welcome image immediately.
    this.clearWelcomeImage();

    const lines: string[] = [""];
    if (continuedLine) {
      lines.push(pad + continuedLine, "");
    }
    for (let i = 0; i < branch.length; i++) {
      const rendered = this.renderEntry(branch[i], width);
      for (const line of rendered) {
        lines.push(line);
      }
      if (i < branch.length - 1) {
        lines.push("");
      }
    }
    lines.push("");

    this.cachedWidth = width;
    this.cachedRows = viewportRows;
    this.cachedVersion = this.version;
    this.cachedLines = lines;
    return this.cachedLines;
  }
}
