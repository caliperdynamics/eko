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
import type { DaySession } from "../../store/day-session.js";
import type { FlatTreeRow } from "../../store/types.js";
import { formatDayLabel, formatTimeHHMM } from "../../utils/time.js";
import { theme } from "../theme.js";
import { type BoxFooter, renderBoxFrame } from "./box-frame.js";

export interface TreeOverlayCallbacks {
  onSelectNode: (nodeId: string) => void;
  onEditNode: (nodeId: string) => void;
  onSetLabel: (nodeId: string, label: string) => void;
  onDeleteNode?: (nodeId: string) => void;
  onClose: () => void;
  onWriteBlocked?: () => void;
}

export interface TreeOverlayOptions {
  readOnly?: boolean;
}

type OverlaySubMode = "browse" | "filter" | "label" | "delete";

export class TreeOverlay implements Component, Focusable {
  focused = false;
  readonly capturesViewportInput = true;

  private readonly session: DaySession;
  private readonly callbacks: TreeOverlayCallbacks;
  private readonly maxVisible: number;
  private readonly readOnly: boolean;

  private allRows: FlatTreeRow[] = [];
  private visibleRows: FlatTreeRow[] = [];
  private selectedIndex = 0;
  private scrollOffset = 0;

  private subMode: OverlaySubMode = "browse";
  private filterQuery = "";
  private readonly filterInput: Input;
  private readonly labelInput: Input;
  private labelTargetId: string | null = null;
  private deleteTargetId: string | null = null;

  constructor(
    session: DaySession,
    callbacks: TreeOverlayCallbacks,
    maxVisible = 14,
    options: TreeOverlayOptions = {},
  ) {
    this.session = session;
    this.callbacks = callbacks;
    this.maxVisible = Math.max(6, maxVisible);
    this.readOnly = options.readOnly ?? false;

    this.filterInput = new Input({
      prompt: "/ ",
      placeholder: "filter entries, timestamps, labels...",
      placeholderStyle: theme.muted,
    });
    this.filterInput.onSubmit = () => {
      this.subMode = "browse";
      this.syncChildFocus();
    };
    this.filterInput.onEscape = () => {
      this.filterQuery = "";
      this.filterInput.setValue("");
      this.subMode = "browse";
      this.applyFilter();
      this.syncChildFocus();
    };

    this.labelInput = new Input({
      prompt: "label> ",
      placeholder: "bookmark name (empty clears)",
      placeholderStyle: theme.muted,
    });
    this.labelInput.onSubmit = (value) => {
      if (this.labelTargetId) {
        this.callbacks.onSetLabel(this.labelTargetId, value.trim());
      }
      this.labelTargetId = null;
      this.subMode = "browse";
      this.reloadRows(this.getSelectedRow()?.node.entry.id ?? null);
      this.syncChildFocus();
    };
    this.labelInput.onEscape = () => {
      this.labelTargetId = null;
      this.subMode = "browse";
      this.syncChildFocus();
    };

    this.reloadRows(this.session.tree.activeLeafId);
  }

  private syncChildFocus(): void {
    this.filterInput.focused = this.focused && this.subMode === "filter";
    this.labelInput.focused = this.focused && this.subMode === "label";
  }

  refresh(): void {
    const selectedId = this.getSelectedRow()?.node.entry.id ?? this.session.tree.activeLeafId;
    if (
      this.subMode === "label" &&
      this.labelTargetId &&
      !this.session.tree.getNode(this.labelTargetId)
    ) {
      this.labelTargetId = null;
      this.subMode = "browse";
      this.syncChildFocus();
    }
    if (
      this.subMode === "delete" &&
      this.deleteTargetId &&
      !this.session.tree.getNode(this.deleteTargetId)
    ) {
      this.deleteTargetId = null;
      this.subMode = "browse";
    }
    this.reloadRows(selectedId);
  }

  private reloadRows(preserveNodeId: string | null): void {
    this.allRows = this.session.tree.flatten();
    this.applyFilter(preserveNodeId);
  }

  private applyFilter(preserveNodeId?: string | null): void {
    const q = this.filterQuery.trim();
    if (!q) {
      this.visibleRows = this.allRows;
    } else {
      this.visibleRows = fuzzyFilter(this.allRows, q, (row) => {
        const hhmm = formatTimeHHMM(row.node.entry.ts);
        const label = row.node.label ?? "";
        return `${hhmm} ${label} ${row.node.entry.text}`;
      });
    }

    if (preserveNodeId) {
      const idx = this.visibleRows.findIndex((r) => r.node.entry.id === preserveNodeId);
      if (idx >= 0) {
        this.selectedIndex = idx;
      } else {
        this.selectedIndex = Math.min(this.selectedIndex, Math.max(0, this.visibleRows.length - 1));
      }
    } else {
      this.selectedIndex = Math.min(this.selectedIndex, Math.max(0, this.visibleRows.length - 1));
    }
    this.ensureVisible();
  }

  private getSelectedRow(): FlatTreeRow | undefined {
    return this.visibleRows[this.selectedIndex];
  }

  private ensureVisible(): void {
    if (this.visibleRows.length === 0) {
      this.scrollOffset = 0;
      return;
    }
    this.selectedIndex = Math.max(0, Math.min(this.visibleRows.length - 1, this.selectedIndex));
    if (this.selectedIndex < this.scrollOffset) {
      this.scrollOffset = this.selectedIndex;
    }
    while (
      this.scrollOffset < this.selectedIndex &&
      this.visualCost(this.scrollOffset, this.selectedIndex) > this.maxVisible
    ) {
      this.scrollOffset += 1;
    }
  }

  /** A `├`/`└` row is a real fork. Flat single-child chains have no connector. */
  private startsBranch(row: FlatTreeRow): boolean {
    return row.prefix.includes("├") || row.prefix.includes("└");
  }

  private ruleBefore(index: number): boolean {
    if (this.filterQuery.length > 0 || index <= 0) return false;
    const row = this.visibleRows[index];
    return row ? this.startsBranch(row) : false;
  }

  private rowCost(index: number): number {
    return (this.ruleBefore(index) ? 1 : 0) + 1;
  }

  private visualCost(from: number, to: number): number {
    let rows = 0;
    for (let i = from; i <= to && i < this.visibleRows.length; i++) rows += this.rowCost(i);
    return rows;
  }

  /**
   * Name a forked subtree only when it has a single label, so the rule
   * points at one thread. The fork row's own label wins.
   */
  private branchCaption(index: number): string | undefined {
    const start = this.visibleRows[index];
    if (!start) return undefined;
    if (start.node.label) return start.node.label;
    let found: string | undefined;
    for (let i = index + 1; i < this.visibleRows.length; i++) {
      if (this.visibleRows[i].depth <= start.depth) break;
      const label = this.visibleRows[i].node.label;
      if (!label) continue;
      if (found) return undefined;
      found = label;
    }
    return found;
  }

  private branchRule(innerWidth: number, label?: string): string {
    if (!label) return theme.muted("─".repeat(innerWidth));
    const name = truncateToWidth(label, Math.max(1, innerWidth - 4), "…");
    const title = ` ${name} `;
    const spare = Math.max(0, innerWidth - visibleWidth(title));
    const left = Math.min(2, spare);
    return theme.muted("─".repeat(left)) + theme.label(title) + theme.muted("─".repeat(spare - left));
  }

  invalidate(): void {
    this.filterInput.invalidate();
    this.labelInput.invalidate();
  }

  handleInput(data: string): void {
    this.syncChildFocus();

    if (this.subMode === "delete") {
      if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) {
        this.deleteTargetId = null;
        this.subMode = "browse";
        return;
      }
      if (matchesKey(data, Key.enter) && this.deleteTargetId) {
        const targetId = this.deleteTargetId;
        this.deleteTargetId = null;
        this.subMode = "browse";
        this.callbacks.onDeleteNode?.(targetId);
        this.reloadRows(this.session.tree.activeLeafId);
      }
      return;
    }

    if (this.subMode === "label") {
      this.labelInput.handleInput(data);
      return;
    }

    if (this.subMode === "filter") {
      if (matchesKey(data, Key.up) || matchesKey(data, Key.ctrl("p"))) {
        this.moveSelection(-1);
        return;
      }
      if (matchesKey(data, Key.down) || matchesKey(data, Key.ctrl("n"))) {
        this.moveSelection(1);
        return;
      }
      this.filterInput.handleInput(data);
      const nextQuery = this.filterInput.getValue();
      if (nextQuery !== this.filterQuery) {
        this.filterQuery = nextQuery;
        this.applyFilter();
      }
      return;
    }

    // Browse mode
    if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) {
      this.callbacks.onClose();
      return;
    }
    if (matchesKey(data, Key.up) || matchesKey(data, Key.ctrl("p")) || data === "k") {
      this.moveSelection(-1);
      return;
    }
    if (matchesKey(data, Key.down) || matchesKey(data, Key.ctrl("n")) || data === "j") {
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
      const row = this.getSelectedRow();
      if (row) {
        this.callbacks.onSelectNode(row.node.entry.id);
      } else {
        this.callbacks.onClose();
      }
      return;
    }
    if (data === "e") {
      if (this.readOnly) {
        this.callbacks.onWriteBlocked?.();
        return;
      }
      const row = this.getSelectedRow();
      if (row) {
        this.callbacks.onEditNode(row.node.entry.id);
      }
      return;
    }
    if (data === "l") {
      if (this.readOnly) {
        this.callbacks.onWriteBlocked?.();
        return;
      }
      const row = this.getSelectedRow();
      if (row) {
        this.labelTargetId = row.node.entry.id;
        this.labelInput.setValue(row.node.label ?? "");
        this.subMode = "label";
        this.syncChildFocus();
      }
      return;
    }
    if (data === "d") {
      if (this.readOnly) {
        this.callbacks.onWriteBlocked?.();
        return;
      }
      const row = this.getSelectedRow();
      if (row) {
        this.deleteTargetId = row.node.entry.id;
        this.subMode = "delete";
      }
      return;
    }
    if (data === "/") {
      this.subMode = "filter";
      this.filterInput.setValue(this.filterQuery);
      this.syncChildFocus();
      return;
    }
  }

  private moveSelection(delta: number): void {
    if (this.visibleRows.length === 0) return;
    this.selectedIndex = Math.max(
      0,
      Math.min(this.visibleRows.length - 1, this.selectedIndex + delta),
    );
    this.ensureVisible();
  }

  render(width: number): readonly string[] {
    this.syncChildFocus();
    const innerWidth = Math.max(20, width - 4);
    const totalEntries = this.session.tree.getEntryCount();
    const branches = this.session.tree.getBranchCount();

    const title = `TREE | ${formatDayLabel(this.session.date)} (${totalEntries} entries, ${branches} ${branches === 1 ? "branch" : "branches"})`;

    const body: string[] = [];
    let rangeInfo: string | undefined;

    if (this.subMode === "filter" || this.filterQuery.length > 0) {
      if (this.subMode === "filter") {
        body.push(...this.filterInput.render(innerWidth));
      } else {
        body.push(theme.accent(`/ ${this.filterQuery}`) + theme.muted("  (press / to edit filter)"));
      }
      body.push(theme.border("─".repeat(innerWidth)));
    }

    if (this.visibleRows.length === 0) {
      body.push(
        theme.muted(
          totalEntries === 0
            ? "No entries in this journal yet."
            : "No entries match your filter.",
        ),
      );
    } else {
      const drawn: number[] = [];
      let used = 0;
      for (let actualIdx = this.scrollOffset; actualIdx < this.visibleRows.length; actualIdx++) {
        const cost = this.rowCost(actualIdx);
        if (drawn.length > 0 && used + cost > this.maxVisible) break;
        used += cost;
        drawn.push(actualIdx);
        if (used >= this.maxVisible) break;
      }

      for (const actualIdx of drawn) {
        const row = this.visibleRows[actualIdx];
        if (this.ruleBefore(actualIdx)) {
          body.push(this.branchRule(innerWidth, this.branchCaption(actualIdx)));
        }
        const isSelected = actualIdx === this.selectedIndex;

        const marker = row.isActiveLeaf ? "●" : row.isOnActiveBranch ? "•" : "◦";
        const hhmm = formatTimeHHMM(row.node.entry.ts);
        const firstLine = row.node.entry.text.split("\n")[0]?.trim() ?? "";
        const multiSuffix = row.node.entry.text.includes("\n") ? " ↵" : "";
        const labelPart = row.node.label ? ` [${row.node.label}]` : "";
        const isEdited = Boolean(
          row.node.entry.editedAt ||
            (row.node.entry.history && row.node.entry.history.length > 0) ||
            row.node.entry.revises,
        );
        const revisePart = isEdited ? " ✎" : "";

        const plainPrefix = `${row.prefix}${marker} [${hhmm}] `;
        const snippetBudget = Math.max(
          8,
          innerWidth - plainPrefix.length - labelPart.length - revisePart.length - 1,
        );
        const snippet = truncateToWidth(firstLine + multiSuffix, snippetBudget, "…");

        if (isSelected) {
          const line = `${plainPrefix}${snippet}${labelPart}${revisePart}`;
          const fitted = truncateToWidth(line, innerWidth, "…");
          const pad = Math.max(0, innerWidth - visibleWidth(fitted));
          body.push(theme.selectRow(fitted + " ".repeat(pad)));
        } else {
          const markerStyled = row.isActiveLeaf
            ? theme.accent(marker)
            : row.isOnActiveBranch
              ? theme.success(marker)
              : theme.muted(marker);
          const textStyled = row.isOnActiveBranch ? theme.body(snippet) : theme.muted(snippet);
          const labelStyled = labelPart
            ? row.isOnActiveBranch
              ? theme.label(labelPart)
              : theme.muted(labelPart)
            : "";
          const styledLine =
            theme.muted(row.prefix) +
            markerStyled +
            " " +
            theme.timestamp(`[${hhmm}]`) +
            " " +
            textStyled +
            labelStyled +
            (revisePart ? theme.revised(revisePart) : "");
          body.push(styledLine);
        }
      }

      const firstDrawn = drawn[0];
      const lastDrawn = drawn[drawn.length - 1];
      if (
        firstDrawn !== undefined &&
        lastDrawn !== undefined &&
        (firstDrawn > 0 || lastDrawn < this.visibleRows.length - 1)
      ) {
        rangeInfo = `Showing ${firstDrawn + 1}-${lastDrawn + 1} of ${this.visibleRows.length}`;
      }
    }

    if (this.subMode === "label") {
      body.push(theme.border("─".repeat(innerWidth)));
      body.push(...this.labelInput.render(innerWidth));
    }

    if (this.subMode === "delete" && this.deleteTargetId) {
      const node = this.session.tree.getNode(this.deleteTargetId);
      const snippet = node?.entry.text.split("\n")[0]?.trim() ?? "";
      body.push(theme.border("─".repeat(innerWidth)));
      body.push(theme.muted("Delete this entry?"));
      if (snippet) body.push(truncateToWidth(snippet, innerWidth, "…"));
    }

    const hint =
      this.subMode === "delete"
        ? "Enter delete | Esc cancel"
        : this.subMode === "label"
          ? "Enter save label | Esc cancel"
          : this.subMode === "filter"
            ? "Type to filter | Enter browse | Esc clear"
            : this.readOnly
              ? "Enter view | / filter | Esc close | read-only"
              : "Enter switch | e edit | l label | d delete | / filter | Esc close";
    const footer: BoxFooter = { hint, ...(rangeInfo ? { info: rangeInfo } : {}) };

    return renderBoxFrame(title, body, width, footer);
  }
}
