import {
  type AutocompleteItem,
  type AutocompleteProvider,
  type AutocompleteSuggestions,
  Editor,
  fuzzyFilter,
  Key,
  matchesKey,
  type SlashCommand,
  type TUI,
  type TuiMouseEvent,
  visibleWidth,
} from "@earendil-works/pi-tui";
import { formatTimeHHMM } from "../utils/time.js";
import { readingFrame } from "./feed.js";
import { caliper, editorTheme, theme } from "./theme.js";

const TOP_BORDER_SENTINEL = "__EKO_TOP_BORDER__";
const BOTTOM_BORDER_SENTINEL = "__EKO_BOTTOM_BORDER__";

/**
 * Slash-command-only autocomplete provider.
 * Deliberately omits file/@/# triggers so typing `#tags` or `@names` in journal
 * prose never pops up filesystem suggestions.
 */
export class SlashCommandAutocompleteProvider implements AutocompleteProvider {
  readonly triggerCharacters: string[] = [];
  private readonly commands: SlashCommand[];

  constructor(commands: SlashCommand[]) {
    this.commands = commands;
  }

  async getSuggestions(
    lines: string[],
    cursorLine: number,
    cursorCol: number,
  ): Promise<AutocompleteSuggestions | null> {
    if (cursorLine !== 0) return null;
    const currentLine = lines[0] ?? "";
    const textBeforeCursor = currentLine.slice(0, cursorCol);
    const trimmedStart = textBeforeCursor.trimStart();
    if (!trimmedStart.startsWith("/")) return null;
    if (trimmedStart.includes(" ")) return null;

    const query = trimmedStart.slice(1);
    const matches = fuzzyFilter(this.commands, query, (cmd) => cmd.name);
    if (matches.length === 0) return null;

    const items: AutocompleteItem[] = matches.map((cmd) => ({
      value: cmd.name,
      label: `/${cmd.name}`,
      ...(cmd.description ? { description: cmd.description } : {}),
    }));

    return {
      items,
      prefix: trimmedStart,
    };
  }

  applyCompletion(
    lines: string[],
    cursorLine: number,
    cursorCol: number,
    item: AutocompleteItem,
    prefix: string,
  ): { lines: string[]; cursorLine: number; cursorCol: number } {
    const currentLine = lines[cursorLine] ?? "";
    const beforePrefix = currentLine.slice(0, cursorCol - prefix.length);
    const afterCursor = currentLine.slice(cursorCol);
    const replacement = `/${item.value}`;
    const nextLine = beforePrefix + replacement + afterCursor;
    const nextLines = [...lines];
    nextLines[cursorLine] = nextLine;
    return {
      lines: nextLines,
      cursorLine,
      cursorCol: beforePrefix.length + replacement.length,
    };
  }
}

export interface ReviseState {
  targetId: string;
  targetTime: string;
}

/**
 * Retro Matrix / CRT terminal console prompt extending Pi's Editor (Option 2).
 * Renders a sharp-cornered phosphor-green frame (`┌─ EKO // HH:MM ─┐`, `│  > ...  │`, `└─┘`)
 * with airy internal and external padding.
 */
export class JournalEditor extends Editor {
  private reviseState: ReviseState | null = null;
  private isPastDay = false;
  private currentDateLabel = "";
  private hiddenAbove = 0;
  private hiddenBelow = 0;

  /** Fired when a past day refuses prose (typing or Enter). Slash commands still submit. */
  onReadOnlyAttempt?: () => void;

  constructor(tui: TUI, commands: SlashCommand[]) {
    super(tui, editorTheme, { paddingX: 0, autocompleteMaxVisible: 6 });
    this.setAutocompleteProvider(new SlashCommandAutocompleteProvider(commands));
  }

  setReviseState(state: ReviseState | null): void {
    this.reviseState = state;
    this.invalidate();
  }

  getReviseState(): ReviseState | null {
    return this.reviseState;
  }

  setDayContext(isPastDay: boolean, dateLabel: string): void {
    this.isPastDay = isPastDay;
    this.currentDateLabel = dateLabel;
    this.invalidate();
  }

  /**
   * Past days accept slash commands only. An in-progress revision (started on
   * today, saved across midnight, or restored by dev reload) stays editable.
   * Prose already in the box is kept, so a draft carried in from today is not
   * wiped by Enter.
   */
  override handleInput(data: string): void {
    if (this.isPastDay && !this.reviseState && !this.isCommandDraft()) {
      if (matchesKey(data, Key.enter)) {
        if (this.getText().trim().length > 0) this.onReadOnlyAttempt?.();
        return;
      }
      if (
        this.getText().length === 0 &&
        (matchesKey(data, Key.up) || matchesKey(data, Key.down))
      ) {
        return;
      }
      if (this.isContentInsert(data)) {
        this.onReadOnlyAttempt?.();
        return;
      }
    }
    super.handleInput(data);
  }

  private isCommandDraft(): boolean {
    return this.getText().trimStart().startsWith("/");
  }

  private isContentInsert(data: string): boolean {
    if (data.includes("\x1b[200~") || data.includes("\x1b[201~")) return true;
    if (
      data === "\n" ||
      data === "\x1b\r" ||
      data === "\x1b[13;2~" ||
      (data.length > 1 && data.includes("\x1b") && data.includes("\r"))
    ) {
      return true;
    }
    if (data.length === 0 || data.includes("\x1b") || data.includes("\x7f")) return false;
    for (const ch of data) {
      if (ch.charCodeAt(0) < 32) return false;
    }
    return !(this.getText().length === 0 && data.startsWith("/") && !data.includes("\n"));
  }

  private getFrameColor(): (s: string) => string {
    if (this.reviseState) return theme.windowFrame;
    if (this.isPastDay) return caliper.inkMute;
    return theme.boxBorder;
  }

  private getAccentColor(): (s: string) => string {
    if (this.reviseState) return caliper.stamp;
    if (this.isPastDay) return caliper.inkMute;
    return theme.brand;
  }

  protected override renderTopBorder(_width: number, hiddenLineCount: number): string {
    this.hiddenAbove = hiddenLineCount;
    return TOP_BORDER_SENTINEL;
  }

  protected override renderBottomBorder(_width: number, hiddenLineCount: number): string {
    this.hiddenBelow = hiddenLineCount;
    return BOTTOM_BORDER_SENTINEL;
  }

  private buildBoxTopBorder(boxWidth: number): string {
    const frame = this.getFrameColor();
    const accent = this.getAccentColor();

    let tag: string;
    if (this.reviseState) {
      tag = accent(` ✎ EDITING ${this.reviseState.targetTime} · Esc cancel `);
    } else if (this.isPastDay) {
      tag = accent(` READ ONLY · ${this.currentDateLabel} `);
    } else {
      tag = accent(` ${formatTimeHHMM()} `);
    }

    const scrollNote = this.hiddenAbove > 0 ? theme.muted(` ↑${this.hiddenAbove} `) : "";
    const leftCorner = frame("┌─");
    const rightCorner = frame("┐");
    const used =
      visibleWidth(leftCorner) +
      visibleWidth(tag) +
      visibleWidth(scrollNote) +
      visibleWidth(rightCorner);
    const fill = Math.max(0, boxWidth - used);
    return leftCorner + tag + frame("─".repeat(fill)) + scrollNote + rightCorner;
  }

  private buildBoxBottomBorder(boxWidth: number): string {
    const frame = this.getFrameColor();
    const scrollNote = this.hiddenBelow > 0 ? theme.muted(` ↓${this.hiddenBelow} `) : "";
    const leftCorner = frame("└");
    const rightCorner = frame("┘");
    const used =
      visibleWidth(leftCorner) + visibleWidth(scrollNote) + visibleWidth(rightCorner);
    const fill = Math.max(0, boxWidth - used);
    return leftCorner + frame("─".repeat(fill)) + scrollNote + rightCorner;
  }

  /**
   * Narrow terminals keep a 1-column outer margin and a full-bleed box.
   * Wide terminals place the box on the same page as the header and the entries,
   * and wrap the typed text at the same measure as the feed.
   */
  private frameFor(width: number): { left: number; boxWidth: number; innerWidth: number } {
    const frame = readingFrame(width);
    if (!frame.active) {
      const boxWidth = Math.max(24, width - 2);
      return { left: 1, boxWidth, innerWidth: Math.max(10, boxWidth - 8) };
    }
    const boxWidth = Math.max(24, frame.width);
    return { left: frame.left, boxWidth, innerWidth: Math.max(10, boxWidth - 8) };
  }

  override render(width: number): string[] {
    const geo = this.frameFor(width);
    const pad = " ".repeat(geo.left);
    const boxWidth = geo.boxWidth;
    const innerWidth = geo.innerWidth;

    const raw = super.render(innerWidth);
    const topIdx = raw.indexOf(TOP_BORDER_SENTINEL);
    const bottomIdx = raw.indexOf(BOTTOM_BORDER_SENTINEL);

    if (topIdx === -1 || bottomIdx === -1 || bottomIdx <= topIdx) {
      return raw;
    }

    const frame = this.getFrameColor();
    const bodyLines = raw.slice(topIdx + 1, bottomIdx);
    const autocompleteLines = raw.slice(bottomIdx + 1);
    const emptyInnerRow = `${pad}${frame("│")}${" ".repeat(boxWidth - 2)}${frame("│")}`;

    const out: string[] = [
      "", // breathing room separating entries from the CRT input box
      pad + this.buildBoxTopBorder(boxWidth),
      emptyInnerRow,
    ];

    for (let i = 0; i < bodyLines.length; i++) {
      const line = bodyLines[i];
      const promptGlyph = this.reviseState
        ? caliper.paper(">")
        : this.isPastDay
          ? caliper.inkMute(">")
          : theme.brand(">");
      const leftPrefix =
        i === 0 ? `${frame("│")}  ${promptGlyph} ` : `${frame("│")}    `;
      const rightSuffix = `  ${frame("│")}`;
      const shown = this.isPastDay && !this.reviseState ? caliper.inkMute(line) : line;
      out.push(pad + leftPrefix + shown + rightSuffix);
    }

    out.push(emptyInnerRow);
    out.push(pad + this.buildBoxBottomBorder(boxWidth));

    if (autocompleteLines.length > 0) {
      for (const acLine of autocompleteLines) {
        out.push(`${pad}  ${acLine}`);
      }
    } else {
      out.push(""); // breathing room above footer
    }

    return out;
  }

  override handleMouse(event: TuiMouseEvent): ReturnType<Editor["handleMouse"]> {
    const geo = this.frameFor(event.width);
    // Offset by 2 rows (outer blank + top inner padding) and the "│  > " prompt.
    return super.handleMouse({
      ...event,
      x: Math.max(0, event.x - (geo.left + 5)),
      y: event.y - 2,
      width: geo.innerWidth,
    });
  }
}
