import crypto from "node:crypto";
import type {
  CursorRecord,
  EntryNode,
  EntryRecord,
  FlatTreeRow,
  JournalRecord,
  LabelRecord,
} from "./types.js";

export function generateId(): string {
  return crypto.randomBytes(4).toString("hex");
}

export class JournalTree {
  readonly nodes = new Map<string, EntryNode>();
  readonly roots: EntryNode[] = [];
  activeLeafId: string | null = null;

  static fromRecords(records: JournalRecord[]): JournalTree {
    const tree = new JournalTree();
    for (const record of records) {
      tree.applyRecord(record);
    }
    return tree;
  }

  applyRecord(record: JournalRecord): void {
    switch (record.type) {
      case "day":
        break;
      case "entry":
        this.addEntryNode(record);
        break;
      case "label":
        this.applyLabel(record);
        break;
      case "cursor":
        this.applyCursor(record);
        break;
    }
  }

  private addEntryNode(entry: EntryRecord): void {
    const node: EntryNode = {
      entry,
      children: [],
      revisedBy: [],
    };
    this.nodes.set(entry.id, node);

    if (entry.parentId && this.nodes.has(entry.parentId)) {
      this.nodes.get(entry.parentId)!.children.push(node);
    } else {
      this.roots.push(node);
    }

    if (entry.revises && this.nodes.has(entry.revises)) {
      this.nodes.get(entry.revises)!.revisedBy.push(entry.id);
    }

    this.activeLeafId = entry.id;
  }

  private applyLabel(record: LabelRecord): void {
    const target = this.nodes.get(record.targetId);
    if (!target) return;
    const trimmed = record.label.trim();
    target.label = trimmed.length > 0 ? trimmed : undefined;
  }

  private applyCursor(record: CursorRecord): void {
    if (record.leafId === null) {
      this.activeLeafId = null;
      return;
    }
    if (this.nodes.has(record.leafId)) {
      this.activeLeafId = record.leafId;
    }
  }

  getNode(id: string | null): EntryNode | undefined {
    if (!id) return undefined;
    return this.nodes.get(id);
  }

  /**
   * Returns the active root -> activeLeaf path (Pure Pi branch semantics).
   */
  getActiveBranch(): EntryNode[] {
    if (!this.activeLeafId) return [];
    const path: EntryNode[] = [];
    const visited = new Set<string>();
    let current = this.nodes.get(this.activeLeafId);
    while (current && !visited.has(current.entry.id)) {
      visited.add(current.entry.id);
      path.push(current);
      current = current.entry.parentId ? this.nodes.get(current.entry.parentId) : undefined;
    }
    path.reverse();
    return path;
  }

  getActiveBranchIds(): Set<string> {
    return new Set(this.getActiveBranch().map((n) => n.entry.id));
  }

  getEntryCount(): number {
    return this.nodes.size;
  }

  /**
   * Number of distinct leaf paths in the tree (1 when linear or empty).
   * Excludes legacy superseded `revises` leaves that never diverged.
   */
  getBranchCount(): number {
    if (this.nodes.size === 0) return 0;
    let leaves = 0;
    for (const node of this.nodes.values()) {
      if (node.children.length === 0 && node.revisedBy.length === 0) {
        leaves++;
      }
    }
    return Math.max(1, leaves);
  }

  /**
   * Flattens the tree in depth-first order with Pi-style tree connectors.
   */
  flatten(): FlatTreeRow[] {
    const rows: FlatTreeRow[] = [];
    const activeIds = this.getActiveBranchIds();

    const visit = (
      node: EntryNode,
      depth: number,
      ancestorHasMore: boolean[],
      isLast: boolean,
      isRoot: boolean,
    ): void => {
      let prefix = "";
      if (!isRoot) {
        for (let i = 0; i < ancestorHasMore.length; i++) {
          prefix += ancestorHasMore[i] ? "│  " : "   ";
        }
        prefix += isLast ? "└─ " : "├─ ";
      } else if (this.roots.length > 1) {
        prefix = isLast ? "└─ " : "├─ ";
      }

      rows.push({
        node,
        depth,
        prefix,
        isOnActiveBranch: activeIds.has(node.entry.id),
        isActiveLeaf: node.entry.id === this.activeLeafId,
      });

      const nextAncestors = isRoot
        ? this.roots.length > 1
          ? [!isLast]
          : []
        : [...ancestorHasMore, !isLast];

      for (let i = 0; i < node.children.length; i++) {
        const child = node.children[i];
        visit(child, depth + 1, nextAncestors, i === node.children.length - 1, false);
      }
    };

    for (let i = 0; i < this.roots.length; i++) {
      visit(this.roots[i], 0, [], i === this.roots.length - 1, true);
    }

    return rows;
  }

  clear(): void {
    this.nodes.clear();
    this.roots.length = 0;
    this.activeLeafId = null;
  }
}
