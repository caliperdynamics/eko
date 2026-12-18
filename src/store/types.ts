export const EKO_SCHEMA_VERSION = "eko/v1" as const;

export interface ContinuedFromRef {
  date: string; // YYYY-MM-DD of previous journal
  entryId: string | null; // activeLeafId of previous journal at rollover
  file: string; // e.g. 2026-12-17.jsonl
}

export interface DayHeaderRecord {
  type: "day";
  schema: typeof EKO_SCHEMA_VERSION;
  date: string; // YYYY-MM-DD
  tz: string; // e.g. +05:30
  createdAt: string; // ISO-8601 local timestamp
  continuedFrom?: ContinuedFromRef;
}

export interface EntryHistoryItem {
  ts: string; // ISO-8601 local timestamp when this prior version was written
  text: string;
}

export interface EntryRecord {
  type: "entry";
  id: string;
  parentId: string | null;
  ts: string; // ISO-8601 local timestamp (original creation time)
  text: string;
  tags: string[];
  editedAt?: string; // ISO-8601 local timestamp of most recent in-place edit
  history?: EntryHistoryItem[]; // oldest -> newest prior versions
  revises?: string; // legacy sibling revision pointer (kept for read compatibility)
}

export interface LabelRecord {
  type: "label";
  id: string;
  targetId: string;
  ts: string;
  label: string;
}

export interface CursorRecord {
  type: "cursor";
  leafId: string | null;
  ts: string;
}

export type JournalRecord = DayHeaderRecord | EntryRecord | LabelRecord | CursorRecord;

export interface EntryNode {
  entry: EntryRecord;
  children: EntryNode[];
  label?: string;
  revisedBy: string[];
}

export interface FlatTreeRow {
  node: EntryNode;
  depth: number;
  prefix: string;
  isOnActiveBranch: boolean;
  isActiveLeaf: boolean;
}

export interface DaySummary {
  date: string;
  fileName: string;
  filePath: string;
  entryCount: number;
  activeEntryCount: number;
  wordCount: number;
  branchCount: number;
  preview: string;
  lastTime?: string;
}
