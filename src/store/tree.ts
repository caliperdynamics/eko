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

/** A still-open ancestor branch point in the flattened tree gutter. */
interface TreeGutter {
  position: number; // display indent level where the ancestor connector was drawn
  show: boolean;    // true = draw "│" (that ancestor has more siblings below)
}

/**
 * Pi-style tree prefix. Single-child chains stay flat; indentation and
 * connectors appear only where the tree actually branches (a parent with
 * more than one child, plus one extra level of visual grouping right after
 * a branch point). Mirrors pi's `flattenTree` indentation rules.
 */
function buildTreePrefix(
  displayIndent: number,
  showConnector: boolean,
  isLast: boolean,
  gutters: TreeGutter[],
): string {
  let connector = "";
  if (showConnector) {
    connector = isLast ? "└─ " : "├─ ";
  }
  const connectorPosition = connector ? displayIndent - 1 : -1;
  const totalChars = displayIndent * 3;
  const chars: string[] = [];
  for (let i = 0; i < totalChars; i++) {
    const level = Math.floor(i / 3);
    const pos = i % 3;
    const gutter = gutters.find((g) => g.position === level);
    if (gutter) {
      chars.push(pos === 0 && gutter.show ? "│" : " ");
    } else if (connector && level === connectorPosition) {
      if (pos === 0) {
        chars.push(isLast ? "└" : "├");
      } else if (pos === 1) {
        chars.push("─");
      } else {
        chars.push(" ");
      }
    } else {
      chars.push(" ");
    }
  }
  return chars.join("");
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
   * Flattens the tree in depth-first order with Pi-style tree connectors:
   * single-child chains stay flat, and indentation/connectors appear only
   * where the tree actually branches.
   */
  flatten(): FlatTreeRow[] {
    const rows: FlatTreeRow[] = [];
    const activeIds = this.getActiveBranchIds();
    const multipleRoots = this.roots.length > 1;

    type StackItem = [EntryNode, number, boolean, boolean, boolean, TreeGutter[], boolean];
    const stack: StackItem[] = [];

    // Push roots in reverse so they pop in order. With multiple roots they are
    // treated as children of a virtual branching root (pi's isVirtualRootChild).
    for (let i = this.roots.length - 1; i >= 0; i--) {
      const isLast = i === this.roots.length - 1;
      stack.push([this.roots[i], multipleRoots ? 1 : 0, multipleRoots, multipleRoots, isLast, [], multipleRoots]);
    }

    while (stack.length > 0) {
      const [node, indent, justBranched, showConnector, isLast, gutters, isVirtualRootChild] = stack.pop()!;

      const displayIndent = multipleRoots ? Math.max(0, indent - 1) : indent;
      rows.push({
        node,
        depth: indent,
        prefix: buildTreePrefix(
          displayIndent,
          showConnector && !isVirtualRootChild,
          isLast,
          gutters,
        ),
        isOnActiveBranch: activeIds.has(node.entry.id),
        isActiveLeaf: node.entry.id === this.activeLeafId,
      });

      const children = node.children;
      const multipleChildren = children.length > 1;

      // pi's rule: flat for single-child chains; +1 at a branch point, and one
      // extra level after a branch for visual grouping of the subtree.
      let childIndent: number;
      if (multipleChildren) {
        childIndent = indent + 1;
      } else if (justBranched && indent > 0) {
        childIndent = indent + 1;
      } else {
        childIndent = indent;
      }

      const connectorDisplayed = showConnector && !isVirtualRootChild;
      const currentDisplayIndent = multipleRoots ? Math.max(0, indent - 1) : indent;
      const connectorPosition = Math.max(0, currentDisplayIndent - 1);
      const childGutters: TreeGutter[] = connectorDisplayed
        ? [...gutters, { position: connectorPosition, show: !isLast }]
        : gutters;

      for (let i = children.length - 1; i >= 0; i--) {
        const childIsLast = i === children.length - 1;
        stack.push([children[i], childIndent, multipleChildren, multipleChildren, childIsLast, childGutters, false]);
      }
    }

    return rows;
  }

  clear(): void {
    this.nodes.clear();
    this.roots.length = 0;
    this.activeLeafId = null;
  }
}
