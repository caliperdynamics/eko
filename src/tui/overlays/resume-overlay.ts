import {
  type Component,
  type Focusable,
  fuzzyFilter,
  Input,
  Key,
  matchesKey,
  truncateToWidth,
  visibleWidth,
} from "@earendil-works/pi-tui";
import type { DaySummary } from "../../store/types.js";
import { formatDayLabel } from "../../utils/time.js";
import { theme } from "../theme.js";
import { type BoxFooter, renderBoxFrame } from "./box-frame.js";

export interface ResumeOverlayCallbacks {
  onSelectDate: (date: string) => void;
  onClose: () => void;
}

export class ResumeOverlay implements Component, Focusable {
  focused = false;
  readonly capturesViewportInput = true;

  private readonly allDays: DaySummary[];
  private readonly currentDate: string;
  private readonly todayDate: string;
  private readonly callbacks: ResumeOverlayCallbacks;
  private readonly maxVisible: number;

  private readonly filterInput: Input;
  private filterQuery = "";
  private filteredDays: DaySummary[] = [];
  private selectedIndex = 0;
  private scrollOffset = 0;

  constructor(
    days: DaySummary[],
    currentDate: string,
    todayDate: string,
    callbacks: ResumeOverlayCallbacks,
    maxVisible = 12,
  ) {
    this.allDays = days;
    this.currentDate = currentDate;
    this.todayDate = todayDate;
    this.callbacks = callbacks;
    this.maxVisible = Math.max(5, maxVisible);

    this.filterInput = new Input({
      prompt: "find> ",
      placeholder: "date (2026-12) or snippet...",
      placeholderStyle: theme.muted,
    });
    this.filterInput.onSubmit = () => {
      const selected = this.filteredDays[this.selectedIndex];
      if (selected) {
        this.callbacks.onSelectDate(selected.date);
      } else {
        this.callbacks.onClose();
      }
    };
    this.filterInput.onEscape = () => {
      this.callbacks.onClose();
    };

    this.applyFilter(currentDate);
  }

  private applyFilter(preferDate?: string): void {
    const q = this.filterQuery.trim();
    if (!q) {
      this.filteredDays = this.allDays;
    } else {
      this.filteredDays = fuzzyFilter(this.allDays, q, (d) => `${d.date} ${d.preview}`);
    }

    if (preferDate) {
      const idx = this.filteredDays.findIndex((d) => d.date === preferDate);
      this.selectedIndex = idx >= 0 ? idx : 0;
    } else {
      this.selectedIndex = Math.min(this.selectedIndex, Math.max(0, this.filteredDays.length - 1));
    }
    this.ensureVisible();
  }

  private ensureVisible(): void {
    if (this.selectedIndex < this.scrollOffset) {
      this.scrollOffset = this.selectedIndex;
    } else if (this.selectedIndex >= this.scrollOffset + this.maxVisible) {
      this.scrollOffset = this.selectedIndex - this.maxVisible + 1;
    }
    const maxOffset = Math.max(0, this.filteredDays.length - this.maxVisible);
    this.scrollOffset = Math.max(0, Math.min(this.scrollOffset, maxOffset));
  }

  private moveSelection(delta: number): void {
    if (this.filteredDays.length === 0) return;
    this.selectedIndex = Math.max(
      0,
      Math.min(this.filteredDays.length - 1, this.selectedIndex + delta),
    );
    this.ensureVisible();
  }

  invalidate(): void {
    this.filterInput.invalidate();
  }

  handleInput(data: string): void {
    this.filterInput.focused = this.focused;

    if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) {
      this.callbacks.onClose();
      return;
    }
    if (matchesKey(data, Key.up) || matchesKey(data, Key.ctrl("p"))) {
      this.moveSelection(-1);
      return;
    }
    if (matchesKey(data, Key.down) || matchesKey(data, Key.ctrl("n"))) {
      this.moveSelection(1);
      return;
    }
    if (matchesKey(data, Key.pageUp)) {
      this.moveSelection(-this.maxVisible);
      return;
    }
    if (matchesKey(data, Key.pageDown)) {
      this.moveSelection(this.maxVisible);
      return;
    }
    if (matchesKey(data, Key.enter)) {
      const selected = this.filteredDays[this.selectedIndex];
      if (selected) {
        this.callbacks.onSelectDate(selected.date);
      } else {
        this.callbacks.onClose();
      }
      return;
    }

    this.filterInput.handleInput(data);
    const nextQuery = this.filterInput.getValue();
    if (nextQuery !== this.filterQuery) {
      this.filterQuery = nextQuery;
      this.applyFilter();
    }
  }

  render(width: number): readonly string[] {
    this.filterInput.focused = this.focused;
    const innerWidth = Math.max(20, width - 4);
    const title = `ARCHIVE (${this.allDays.length} ${this.allDays.length === 1 ? "day" : "days"})`;

    const body: string[] = [];
    let rangeInfo: string | undefined;
    body.push(...this.filterInput.render(innerWidth));
    body.push(theme.border("─".repeat(innerWidth)));

    if (this.filteredDays.length === 0) {
      body.push(theme.muted("No matching journals found."));
    } else {
      const slice = this.filteredDays.slice(this.scrollOffset, this.scrollOffset + this.maxVisible);
      for (let i = 0; i < slice.length; i++) {
        const day = slice[i];
        const actualIdx = this.scrollOffset + i;
        const isSelected = actualIdx === this.selectedIndex;

        const label = formatDayLabel(day.date);
        const badges: string[] = [];
        if (day.date === this.todayDate) badges.push("today");
        if (day.date === this.currentDate) badges.push("open");
        const badgeStr = badges.length > 0 ? ` (${badges.join(", ")})` : "";

        const branchStr = day.branchCount > 1 ? ` ⎇${day.branchCount}` : "";
        const meta = `${String(day.activeEntryCount).padStart(2, " ")}e | ${String(day.wordCount).padStart(4, " ")}w${branchStr}`;
        const leftPlain = `${label}${badgeStr}  ${meta}  `;
        const previewBudget = Math.max(8, innerWidth - leftPlain.length - 1);
        const preview = truncateToWidth(day.preview, previewBudget, "…");

        if (isSelected) {
          const full = `${leftPlain}${preview}`;
          const fitted = truncateToWidth(full, innerWidth, "…");
          const pad = Math.max(0, innerWidth - visibleWidth(fitted));
          body.push(theme.selectRow(fitted + " ".repeat(pad)));
        } else {
          const dateStyled =
            day.date === this.currentDate ? theme.accent(label) : theme.date(label);
          const badgeStyled = badgeStr ? theme.muted(badgeStr) : "";
          body.push(
            `${dateStyled}${badgeStyled}  ${theme.muted(meta)}  ${theme.muted(preview)}`,
          );
        }
      }

      if (this.filteredDays.length > this.maxVisible) {
        const end = Math.min(this.scrollOffset + this.maxVisible, this.filteredDays.length);
        rangeInfo = `Showing ${this.scrollOffset + 1}-${end} of ${this.filteredDays.length}`;
      }
    }

    const footer: BoxFooter = {
      hint: "↑/↓ select | Enter open day | Esc cancel",
      ...(rangeInfo ? { info: rangeInfo } : {}),
    };
    return renderBoxFrame(title, body, width, footer);
  }
}
