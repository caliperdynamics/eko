import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { ScrollView, stripTerminalSequences, TuiAltScreen, visibleWidth, VStack } from "@earendil-works/pi-tui";
import {
  loadConfig,
  migrateJournalDirectory,
  neighborJournalDate,
  saveConfig,
} from "../config.js";
import { DaySession, listDaySummaries } from "../store/day-session.js";
import { JournalTree } from "../store/tree.js";
import { JournalEditor } from "../tui/editor.js";
import { JournalFeed, popupWidth, readingFrame } from "../tui/feed.js";
import { FooterBar } from "../tui/footer.js";
import { HeaderBar } from "../tui/header.js";
import { DirOverlay } from "../tui/overlays/dir-overlay.js";
import { HelpOverlay } from "../tui/overlays/help-overlay.js";
import { TutorialOverlay } from "../tui/overlays/tutorial-overlay.js";
import { ResumeOverlay } from "../tui/overlays/resume-overlay.js";
import { TreeOverlay } from "../tui/overlays/tree-overlay.js";
import { applyFieldScrim, caliper, muteFieldLine, setFieldScrim } from "../tui/theme.js";
import {
  extractTags,
  formatLocalDate,
  formatTimeHHMM,
  isValidDateStr,
  msUntilNextMidnight,
  shiftDateStr,
} from "../utils/time.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DIST_ENTRY = path.resolve(__dirname, "..", "index.js");

function makeTempDir(prefix: string): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), `eko-test-${prefix}-`));
}

/** Opens eko on a restored past day, presses Enter, then /quit. */
const PAST_DAY_PTY = String.raw`
import os, pty, select, sys, time

node, entry = sys.argv[1], sys.argv[2]
pid, fd = pty.fork()
if pid == 0:
    os.execv(node, [node, entry])

def pump(until, seconds):
    buf = b""
    end = time.time() + seconds
    while time.time() < end and not until(buf):
        ready, _, _ = select.select([fd], [], [], 0.2)
        if not ready:
            continue
        try:
            chunk = os.read(fd, 8192)
        except OSError:
            break
        if not chunk:
            break
        buf += chunk
    return buf

seen = pump(lambda buf: b"READ ONLY" in buf, 8)
if b"READ ONLY" not in seen:
    sys.stderr.buffer.write(seen[-4000:])
    try:
        os.kill(pid, 15)
    except OSError:
        pass
    sys.exit(2)

os.write(fd, b"\r")
time.sleep(0.4)
os.write(fd, b"\x03")
time.sleep(0.2)
os.write(fd, b"/quit\r")
deadline = time.time() + 5
status = None
while time.time() < deadline:
    try:
        ready, _, _ = select.select([fd], [], [], 0.2)
        if ready:
            os.read(fd, 8192)
    except OSError:
        pass
    wpid, st = os.waitpid(pid, os.WNOHANG)
    if wpid != 0:
        status = st
        break
else:
    try:
        os.kill(pid, 15)
    except OSError:
        pass
    sys.exit(3)

sys.exit(0 if os.WIFEXITED(status) and os.WEXITSTATUS(status) == 0 else 1)
`;

describe("time & tag utilities", () => {
  it("extracts 24-hour HH:MM directly from ISO timestamps", () => {
    assert.equal(formatTimeHHMM("2026-12-17T21:43:12+05:30"), "21:43");
    assert.equal(formatTimeHHMM("2026-12-17T00:05:00-08:00"), "00:05");
  });

  it("validates calendar dates strictly", () => {
    assert.equal(isValidDateStr("2026-12-17"), true);
    assert.equal(isValidDateStr("2024-02-29"), true);
    assert.equal(isValidDateStr("2026-02-29"), false);
    assert.equal(isValidDateStr("2026-13-01"), false);
    assert.equal(isValidDateStr("not-a-date"), false);
  });

  it("computes positive milliseconds until strict 00:00 midnight", () => {
    const late = new Date(2026, 11, 17, 23, 59, 50, 0);
    const ms = msUntilNextMidnight(late);
    assert.ok(ms >= 10_000 && ms <= 10_200, `expected ~10050ms, got ${ms}`);
  });

  it("extracts unique lowercase #tags while ignoring URL fragments", () => {
    const tags = extractTags(
      "Thinking about #Idea and #work/deep plus https://example.com/page#anchor (#idea)",
    );
    assert.deepEqual(tags, ["idea", "work/deep"]);
  });
});

describe("DaySession & Pi-style JSONL tree", () => {
  it("flattens the tree Pi-style: single-child chains stay flat, branches indent", () => {
    const mk = (id: string, parentId: string | null, text: string) => ({
      type: "entry" as const,
      id,
      parentId,
      ts: new Date(2026, 11, 17, 9, 0, 0).toISOString(),
      text,
      tags: [] as string[],
    });

    // Linear chain -> every row stays flat (no growing indentation)
    const chain = new JournalTree();
    for (const r of [mk("a", null, "a"), mk("b", "a", "b"), mk("c", "b", "c")]) {
      chain.applyRecord(r);
    }
    const chainRows = chain.flatten();
    assert.ok(chainRows.every((r) => r.prefix === ""), "linear chain should stay flat");
    assert.equal(chainRows[chainRows.length - 1].isActiveLeaf, true);

    // Branch -> children get connectors; a single continuation after a branch is
    // indented once more (pi's visual grouping) but never staircases past that.
    const br = new JournalTree();
    for (const r of [mk("a", null, "a"), mk("b", "a", "b"), mk("d", "a", "d"), mk("e", "d", "e")]) {
      br.applyRecord(r);
    }
    assert.deepEqual(
      br.flatten().map((r) => r.prefix),
      ["", "├─ ", "└─ ", "      "],
    );
  });
  it("auto-creates YYYY-MM-DD.jsonl, edits in place with ordered history, branches, labels, and reloads cleanly", () => {
    const dir = makeTempDir("store");
    try {
      const s1 = DaySession.openOrCreate(dir, "2026-12-17", new Date(2026, 11, 17, 9, 0, 0));
      assert.ok(fs.existsSync(path.join(dir, "2026-12-17.jsonl")));
      assert.equal(s1.getActiveBranch().length, 0);

      const e1 = s1.appendEntry("Morning coffee #morning", new Date(2026, 11, 17, 9, 14, 0));
      const e2 = s1.appendEntry("Stuck on design", new Date(2026, 11, 17, 11, 42, 0));
      const e3 = s1.appendEntry("Afternoon walk #fitness", new Date(2026, 11, 17, 14, 5, 0));

      assert.equal(e1.parentId, null);
      assert.equal(e2.parentId, e1.id);
      assert.equal(e3.parentId, e2.id);
      assert.equal(s1.getActiveBranch().length, 3);

      // No-op edit with identical text does not create history or rewrite
      const noop = s1.editEntry(e2.id, "Stuck on design", new Date(2026, 11, 17, 14, 10, 0));
      assert.equal(noop.changed, false);
      assert.equal(noop.entry.history, undefined);

      // In-place edit #1 of earlier entry e2 -> keeps e3 attached, stays 1 branch & 3 entries
      const edit1 = s1.editEntry(e2.id, "Switched to JSONL #dev", new Date(2026, 11, 17, 14, 20, 0));
      assert.equal(edit1.changed, true);
      assert.equal(edit1.entry.id, e2.id);
      assert.equal(edit1.entry.ts, e2.ts);
      assert.equal(s1.tree.getBranchCount(), 1);
      assert.equal(s1.tree.getEntryCount(), 3);
      assert.equal(s1.tree.activeLeafId, e3.id);
      assert.deepEqual(edit1.entry.tags, ["dev"]);
      assert.equal(edit1.entry.history?.length, 1);
      assert.equal(edit1.entry.history?.[0].text, "Stuck on design");
      assert.equal(edit1.entry.history?.[0].ts, e2.ts);

      // In-place edit #2 of e2 -> appends oldest -> newest
      const edit2 = s1.editEntry(e2.id, "Switched to JSONL + in-place edits #dev", new Date(2026, 11, 17, 15, 0, 0));
      assert.equal(edit2.changed, true);
      assert.equal(edit2.entry.history?.length, 2);
      assert.deepEqual(
        edit2.entry.history?.map((h) => h.text),
        ["Stuck on design", "Switched to JSONL #dev"],
      );
      assert.equal(edit2.entry.history?.[1].ts, edit1.entry.editedAt);
      assert.equal(s1.tree.getBranchCount(), 1);

      // Bookmark label
      s1.setLabel(e2.id, "pivot");
      assert.equal(s1.tree.getNode(e2.id)?.label, "pivot");

      // Deliberate branch off e1 -> now branchCount is 2
      s1.selectNode(e1.id);
      const b1 = s1.appendEntry("Alternate branch thought", new Date(2026, 11, 17, 16, 0, 0));
      assert.equal(s1.tree.getBranchCount(), 2);
      assert.deepEqual(
        s1.getActiveBranch().map((n) => n.entry.id),
        [e1.id, b1.id],
      );

      // Switch cursor back to e3 branch
      s1.selectNode(e3.id);
      assert.deepEqual(
        s1.getActiveBranch().map((n) => n.entry.id),
        [e1.id, e2.id, e3.id],
      );

      // Dispose drops memory cleanly
      s1.dispose();
      assert.equal(s1.tree.getEntryCount(), 0);

      // Reload from disk restores cursor, labels, branches, and ordered edit history
      const s2 = DaySession.openExisting(dir, "2026-12-17");
      assert.ok(s2);
      assert.equal(s2.tree.getEntryCount(), 4);
      assert.equal(s2.tree.getBranchCount(), 2);
      assert.equal(s2.tree.activeLeafId, e3.id);
      assert.equal(s2.tree.getNode(e2.id)?.label, "pivot");
      assert.equal(s2.tree.getNode(e2.id)?.entry.text, "Switched to JSONL + in-place edits #dev");
      assert.deepEqual(
        s2.tree.getNode(e2.id)?.entry.history?.map((h) => h.text),
        ["Stuck on design", "Switched to JSONL #dev"],
      );
      s2.dispose();

      // Legacy superseded `revises` leaf does not inflate branchCount
      const legacyPath = path.join(dir, "2026-12-16.jsonl");
      fs.writeFileSync(
        legacyPath,
        [
          JSON.stringify({ type: "day", schema: "eko/v1", date: "2026-12-16", tz: "+05:30", createdAt: "2026-12-16T09:00:00+05:30" }),
          JSON.stringify({ type: "entry", id: "l1", parentId: null, ts: "2026-12-16T09:00:00+05:30", text: "typo", tags: [] }),
          JSON.stringify({ type: "entry", id: "l2", parentId: null, ts: "2026-12-16T09:01:00+05:30", text: "fixed", tags: [], revises: "l1" }),
        ].join("\n") + "\n",
        "utf8",
      );
      const legacy = DaySession.openExisting(dir, "2026-12-16");
      assert.ok(legacy);
      assert.equal(legacy.tree.getBranchCount(), 1);
      legacy.dispose();

      // Cross-midnight continuation header persists and reloads cleanly
      const nextDay = DaySession.openOrCreate(
        dir,
        "2026-12-18",
        new Date(2026, 11, 18, 0, 0, 4),
        { date: "2026-12-17", entryId: e3.id, file: "2026-12-17.jsonl" },
      );
      nextDay.appendEntry("Finished thought after midnight", new Date(2026, 11, 18, 0, 0, 4));
      nextDay.dispose();

      const reloadedNext = DaySession.openExisting(dir, "2026-12-18");
      assert.ok(reloadedNext);
      assert.deepEqual(reloadedNext.header.continuedFrom, {
        date: "2026-12-17",
        entryId: e3.id,
        file: "2026-12-17.jsonl",
      });
      reloadedNext.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("summarizes multiple days newest-first for /resume", () => {
    const dir = makeTempDir("summaries");
    try {
      const d1 = DaySession.openOrCreate(dir, "2026-12-15");
      d1.appendEntry("First day thought");
      d1.dispose();

      const d2 = DaySession.openOrCreate(dir, "2026-12-17");
      d2.appendEntry("Latest day thought");
      d2.dispose();

      const summaries = listDaySummaries(dir);
      assert.equal(summaries.length, 2);
      assert.equal(summaries[0].date, "2026-12-17");
      assert.equal(summaries[0].preview, "Latest day thought");
      assert.equal(summaries[1].date, "2026-12-15");
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("syncs concurrent DaySessions without forking and guards missing trailing newlines", async () => {
    const dir = makeTempDir("sync");
    try {
      const termA = DaySession.openOrCreate(dir, "2026-12-18");
      const termB = DaySession.openOrCreate(dir, "2026-12-18");

      const e1 = termA.appendEntry("from terminal A");
      assert.equal(termB.reloadIfChanged(), true);
      assert.equal(termB.getActiveBranch().length, 1);
      assert.equal(termB.getActiveBranch()[0].entry.id, e1.id);

      // No change returns false
      assert.equal(termB.reloadIfChanged(), false);

      // termA writes e2, then termB writes e3 without manually reloading -> should chain, not fork
      const e2 = termA.appendEntry("second from A");
      const e3 = termB.appendEntry("from terminal B");
      assert.equal(e3.parentId, e2.id);
      assert.equal(termB.tree.getBranchCount(), 1);

      // Trailing-newline guard: simulate external editor stripping final \n
      const raw = fs.readFileSync(termA.filePath, "utf8").replace(/\n+$/, "");
      fs.writeFileSync(termA.filePath, raw, "utf8");
      const e4 = termA.appendEntry("after external save without newline");
      assert.equal(e4.parentId, e3.id);
      const afterLines = fs
        .readFileSync(termA.filePath, "utf8")
        .trim()
        .split("\n");
      assert.equal(afterLines.length, 5); // 1 header + 4 entries, all valid separate lines
      for (const line of afterLines) {
        assert.doesNotThrow(() => JSON.parse(line));
      }

      // Live watcher notifies termB when termA appends
      let notified = false;
      const watcherReady = new Promise<void>((resolve) => {
        termB.watchExternalChanges(() => {
          notified = true;
          resolve();
        });
      });
      await new Promise((r) => setTimeout(r, 30));
      termA.appendEntry("live watched entry");
      await Promise.race([
        watcherReady,
        new Promise((_, reject) =>
          setTimeout(() => reject(new Error("watcher did not fire within 1500ms")), 1500),
        ),
      ]);
      assert.equal(notified, true);
      assert.equal(termB.getActiveBranch().length, 5);

      termA.dispose();
      termB.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("previews a branch without writing a cursor", () => {
    const dir = makeTempDir("preview");
    try {
      const session = DaySession.openOrCreate(dir, "2026-12-17");
      const root = session.appendEntry("Root", new Date(2026, 11, 17, 10, 0, 0));
      session.appendEntry("Branch A", new Date(2026, 11, 17, 11, 0, 0));
      session.selectNode(root.id);
      const branchB = session.appendEntry("Branch B", new Date(2026, 11, 17, 12, 0, 0));
      const before = fs.readFileSync(session.filePath, "utf8");

      session.previewNode(root.id);
      assert.equal(session.tree.activeLeafId, root.id);
      assert.deepEqual(
        session.getActiveBranch().map((node) => node.entry.id),
        [root.id],
      );
      assert.equal(fs.readFileSync(session.filePath, "utf8"), before);
      session.dispose();

      const reopened = DaySession.openExisting(dir, "2026-12-17");
      assert.ok(reopened);
      assert.equal(reopened.tree.activeLeafId, branchB.id);
      reopened.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("deletes an entry, drops its label, and reattaches its children", () => {
    const dir = makeTempDir("delete");
    try {
      const session = DaySession.openOrCreate(dir, "2026-12-17");
      const root = session.appendEntry("Root thought", new Date(2026, 11, 17, 10, 0, 0));
      const middle = session.appendEntry("Middle thought", new Date(2026, 11, 17, 11, 0, 0));
      const child = session.appendEntry("Child thought", new Date(2026, 11, 17, 12, 0, 0));
      session.setLabel(middle.id, "drop-me");
      session.selectNode(middle.id);

      session.deleteEntry(middle.id);

      assert.equal(session.tree.getNode(middle.id), undefined);
      assert.equal(session.tree.getNode(child.id)?.entry.parentId, root.id);
      assert.equal(session.tree.getNode(child.id)?.label, undefined);
      assert.equal(session.tree.activeLeafId, root.id);
      const raw = fs.readFileSync(session.filePath, "utf8");
      assert.equal(raw.includes("Middle thought"), false);
      assert.equal(raw.includes("drop-me"), false);
      assert.equal(raw.includes("Child thought"), true);

      const reopened = DaySession.openExisting(dir, "2026-12-17");
      assert.equal(reopened?.tree.getNode(child.id)?.entry.parentId, root.id);
      assert.equal(reopened?.tree.activeLeafId, root.id);
      reopened?.dispose();
      session.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("config & safe directory migration", () => {
  it("moves only YYYY-MM-DD.jsonl files and aborts on collisions", () => {
    const root = makeTempDir("migrate");
    const cfgPath = path.join(root, "config.json");
    const dirA = path.join(root, "dirA");
    const dirB = path.join(root, "dirB");
    const dirC = path.join(root, "dirC");
    const prevCfgEnv = process.env.EKO_CONFIG_PATH;
    process.env.EKO_CONFIG_PATH = cfgPath;

    try {
      assert.equal(loadConfig(), null);
      saveConfig({ version: 1, journalDir: dirA });
      assert.equal(loadConfig()?.journalDir, dirA);

      const s = DaySession.openOrCreate(dirA, "2026-12-17");
      s.appendEntry("Hello migration");
      s.dispose();

      // Unrelated file in dirA should NOT be moved
      fs.writeFileSync(path.join(dirA, "notes.txt"), "keep me", "utf8");

      const res = migrateJournalDirectory(dirA, dirB);
      assert.equal(res.movedCount, 1);
      assert.ok(fs.existsSync(path.join(dirB, "2026-12-17.jsonl")));
      assert.ok(!fs.existsSync(path.join(dirA, "2026-12-17.jsonl")));
      assert.ok(fs.existsSync(path.join(dirA, "notes.txt")));
      assert.equal(loadConfig()?.journalDir, dirB);

      // Collision check: pre-populate conflicting file in dirC
      fs.mkdirSync(dirC, { recursive: true });
      fs.writeFileSync(path.join(dirC, "2026-12-17.jsonl"), "existing\n", "utf8");
      assert.throws(() => migrateJournalDirectory(dirB, dirC), /conflicting journal file/i);
      // Original file remains untouched in dirB
      assert.ok(fs.existsSync(path.join(dirB, "2026-12-17.jsonl")));
      assert.equal(loadConfig()?.journalDir, dirB);
    } finally {
      if (prevCfgEnv === undefined) delete process.env.EKO_CONFIG_PATH;
      else process.env.EKO_CONFIG_PATH = prevCfgEnv;
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("steps to the nearest older or newer journal and stops at the ends", () => {
    const dates = ["2026-12-19", "2026-12-17", "2026-12-15"];
    assert.equal(neighborJournalDate(dates, "2026-12-19", "older"), "2026-12-17");
    assert.equal(neighborJournalDate(dates, "2026-12-17", "older"), "2026-12-15");
    assert.equal(neighborJournalDate(dates, "2026-12-15", "older"), null);
    assert.equal(neighborJournalDate(dates, "2026-12-15", "newer"), "2026-12-17");
    assert.equal(neighborJournalDate(dates, "2026-12-17", "newer"), "2026-12-19");
    assert.equal(neighborJournalDate(dates, "2026-12-19", "newer"), null);
  });
});

describe("TUI components & overlays", () => {
  it("renders JournalFeed with Option B timestamp headers, blank-line separation, and reference-stable caching", () => {
    const dir = makeTempDir("feed");
    try {
      const s = DaySession.openOrCreate(dir, "2026-12-17");
      const emptyFeed = new JournalFeed(s, false, {
        version: "0.1.0",
        journalPathLabel: "~/Journal",
        getViewportRows: () => 24,
      });
      const emptyPlain = emptyFeed.render(80).map((l) => stripTerminalSequences(l));
      assert.ok(emptyPlain.some((l) => l.includes("v0.1.0") && l.includes("2026-12-17") && l.includes("~/Journal")));
      assert.ok(emptyPlain.some((l) => l.includes("Write below and press Enter to log.")));
      assert.ok(
        !emptyPlain.some((l) => l.includes("A calm captain's log for interstitial journaling.")),
      );
      emptyFeed.dispose();
      s.appendEntry(
        "A longer thought that should soft-wrap naturally across the full width #focus\nSecond paragraph",
        new Date(2026, 11, 17, 21, 23, 0),
      );
      const nextEntry = s.appendEntry("Next entry", new Date(2026, 11, 17, 21, 30, 0));
      const feed = new JournalFeed(s, false);

      const first = feed.render(44);
      const second = feed.render(44);
      assert.equal(first, second, "unchanged feed should return cached line array by identity");

      // In-place edit busts per-entry cache and renders updated text + ✎
      s.editEntry(nextEntry.id, "Next entry edited", new Date(2026, 11, 17, 21, 31, 0));
      feed.markDirty();
      const editedPlain = feed.render(44).map((l) => stripTerminalSequences(l));
      assert.ok(editedPlain.some((l) => l.includes("21:30  ✎")));
      assert.ok(editedPlain.includes("  Next entry edited"));

      const plain = first.map((l) => stripTerminalSequences(l));
      const ts1Idx = plain.indexOf("  21:23");
      const ts2Idx = plain.indexOf("  21:30");
      assert.ok(ts1Idx >= 0, "expected timestamp header line for first entry");
      assert.ok(ts2Idx > ts1Idx + 2, "expected prose lines and blank line before second entry");
      assert.equal(plain[ts2Idx - 1], "", "expected blank line separating entries");
      assert.ok(plain[ts1Idx + 1].startsWith("  A longer thought"));
      assert.ok(plain.includes("  Second paragraph"));
      assert.equal(plain[ts2Idx + 1], "  Next entry");

      // Wide terminal caps the reading measure to 84 cols (+ 2-space left margin)
      s.appendEntry(
        "word ".repeat(35).trim(),
        new Date(2026, 11, 17, 21, 35, 0),
      );
      feed.markDirty();
      const measureLines = feed.render(88).map((l) => stripTerminalSequences(l));
      const longestMeasureLine = Math.max(...measureLines.map((l) => l.length));
      assert.ok(longestMeasureLine <= 86, `expected measure <= 86 cols, got ${longestMeasureLine}`);

      // A wide terminal centers the 92-col column: the gap on the right matches the indent
      const leadingOf = (lines: string[]) => {
        const first = lines.find((l) => l.trim().length > 0) ?? "";
        return first.length - first.trimStart().length;
      };
      const inset160 = leadingOf(feed.render(160).map((l) => stripTerminalSequences(l)));
      const rightGap = 160 - inset160 - 92;
      assert.ok(Math.abs(inset160 - rightGap) <= 1, `expected a centered column, indent ${inset160} right ${rightGap}`);

      // Continued-from banner renders at top with OSC 8 file:// hyperlink
      const cont = DaySession.openOrCreate(
        dir,
        "2026-12-18",
        new Date(2026, 11, 18, 0, 0, 5),
        { date: "2026-12-17", entryId: null, file: "2026-12-17.jsonl" },
      );
      cont.appendEntry("Midnight thought", new Date(2026, 11, 18, 0, 0, 5));
      const contFeed = new JournalFeed(cont, false);
      const contRaw = contFeed.render(80);
      const contPlain = contRaw.map((l) => stripTerminalSequences(l));
      assert.ok(contPlain.some((l) => l.includes("↳ continued from 2026-12-17")));
      assert.ok(contRaw.some((l) => l.includes("\x1b]8;;file://") && l.includes("2026-12-17.jsonl")));
      cont.dispose();
      s.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("renders TreeOverlay, ResumeOverlay, and DirOverlay cleanly", () => {
    const dir = makeTempDir("overlays");
    try {
      const s = DaySession.openOrCreate(dir, "2026-12-17");
      const e1 = s.appendEntry("Root thought", new Date(2026, 11, 17, 10, 0, 0));
      s.appendEntry("Branch A", new Date(2026, 11, 17, 11, 0, 0));
      s.selectNode(e1.id);
      const branchB = s.appendEntry("Branch B", new Date(2026, 11, 17, 12, 0, 0));
      s.setLabel(branchB.id, "study_plan");

      let selectedFromTree: string | null | undefined;
      const treeOverlay = new TreeOverlay(s, {
        onSelectNode: (id) => {
          selectedFromTree = id;
        },
        onEditNode: () => {},
        onSetLabel: () => {},
        onClose: () => {},
      });
      const treeLines = treeOverlay.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(treeLines.some((l) => l.includes("Root thought")));
      assert.ok(treeLines.some((l) => l.includes("Branch A")));
      assert.ok(treeLines.some((l) => l.includes("Branch B")));
      const rootAt = treeLines.findIndex((l) => l.includes("Root thought"));
      const branchAAt = treeLines.findIndex((l) => l.includes("Branch A"));
      const branchBAt = treeLines.findIndex((l) => l.includes("Branch B"));
      assert.ok(
        treeLines.slice(rootAt + 1, branchAAt).some((l) => /─{6,}/.test(l)),
        "expected a rule between the trunk and the first branch",
      );
      assert.ok(
        treeLines.slice(branchAAt + 1, branchBAt).some((l) => l.includes("study_plan") && l.includes("─")),
        "expected the branch label on the rule above Branch B",
      );
      // Live refresh picks up new entries while preserving highlight on previously selected id
      s.appendEntry("Branch B follow-up", new Date(2026, 11, 17, 12, 5, 0));
      treeOverlay.refresh();
      const refreshedTreeLines = treeOverlay.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(refreshedTreeLines.some((l) => l.includes("Branch B follow-up")));
      treeOverlay.handleInput("\r");
      assert.ok(selectedFromTree);

      for (let i = 0; i < 16; i++) {
        s.appendEntry(`Paged entry ${i}`, new Date(2026, 11, 17, 13, i, 0));
      }
      treeOverlay.refresh();
      const pagedRaw = treeOverlay.render(70);
      for (const line of pagedRaw) {
        assert.ok(visibleWidth(line) <= 70, `tree line is ${visibleWidth(line)} cols`);
      }
      const paged = pagedRaw.map((l) => stripTerminalSequences(l));
      const bottom = paged.at(-1) ?? "";
      assert.match(bottom, /^└─+┘$/, "popup closes with a full bottom rule");
      assert.ok(!bottom.includes("Enter"));
      const dividerAt = paged.findIndex((l) => /^├─+┤$/.test(l));
      assert.ok(dividerAt > 1, "expected a rule between the list and the footer");
      const footerLines = paged.slice(dividerAt + 1, -1);
      assert.ok(footerLines.some((l) => l.includes("Enter switch") && l.includes("Esc close")));
      assert.ok(footerLines.some((l) => /Showing \d+-\d+ of \d+/.test(l)));
      assert.ok(paged.slice(0, dividerAt).some((l) => l.includes("Paged entry")));

      const summaries = listDaySummaries(dir);
      let resumedDate: string | undefined;
      const resumeOverlay = new ResumeOverlay(summaries, "2026-12-17", "2026-12-17", {
        onSelectDate: (d) => {
          resumedDate = d;
        },
        onClose: () => {},
      });
      const resumeLines = resumeOverlay.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(resumeLines.some((l) => l.includes("ARCHIVE (1 day)")));
      assert.ok(resumeLines.some((l) => l.includes("2026-12-17")));
      resumeOverlay.handleInput("\r");
      assert.equal(resumedDate, "2026-12-17");

      const dirOverlay = new DirOverlay({
        mode: "setup",
        initialPath: "~/Journal/eko",
        onConfirm: () => null,
      });
      const dirLines = dirOverlay.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(dirLines.some((l) => l.includes("FIRST-RUN SETUP")));

      // Dev-only indicators appear only in dev mode
      const prodHeader = stripTerminalSequences(new HeaderBar(s, "2026-12-17", false).render(80)[0]);
      const devHeader = stripTerminalSequences(new HeaderBar(s, "2026-12-17", true).render(80)[0]);
      assert.ok(!prodHeader.includes("DEV"));
      assert.ok(devHeader.includes("DEV"));

      const prodFooter = stripTerminalSequences(new FooterBar(dir, false).render(100)[0]);
      const devFooter = stripTerminalSequences(new FooterBar(dir, true).render(100)[0]);
      assert.ok(!prodFooter.includes("Enter: add"));
      assert.ok(prodFooter.includes("Shift+Enter: newline"));
      assert.ok(prodFooter.includes("/help: commands"));
      assert.ok(prodFooter.includes("/quit: quit"));
      assert.equal(prodFooter, devFooter);
      assert.ok(!prodFooter.includes("/reload"));

      const help = new HelpOverlay({ version: "0.1.0", onClose: () => {} });
      const helpLines = help.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(helpLines.some((l) => l.includes("HELP")));
      assert.match(helpLines.at(-1) ?? "", /^└─+┘$/);
      assert.ok(helpLines.at(-2)?.includes("Esc close"));
      assert.ok(helpLines.some((l) => /^├─+┤$/.test(l)));
      assert.ok(helpLines.some((l) => l.includes("v0.1.0")));
      assert.ok(helpLines.some((l) => l.includes("/tree")));
      assert.ok(helpLines.some((l) => l.includes("/help")));
      assert.ok(!helpLines.some((l) => l.includes("/reload")));
      const devHelp = new HelpOverlay({ version: "v0.1.0", devMode: true, onClose: () => {} });
      const devHelpLines = devHelp.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(devHelpLines.some((l) => l.includes("/reload")));
      assert.ok(devHelpLines.some((l) => l.includes("/tutorial")));
      assert.ok(!helpLines.some((l) => l.includes("/tutorial")));
      let helpClosed = false;
      const closable = new HelpOverlay({
        version: "0.1.0",
        onClose: () => {
          helpClosed = true;
        },
      });
      closable.handleInput("\x1b");
      assert.equal(helpClosed, true);

      // Retro CRT box editor (Option 2) renders sharp borders, EKO header, and airy > prompt
      const fakeTui = {
        terminal: { rows: 24, columns: 80 },
        requestRender() {},
      } as unknown as import("@earendil-works/pi-tui").TUI;
      const editor = new JournalEditor(fakeTui, [{ name: "tree", description: "Tree" }]);
      editor.setText("talking to the terminal");
      const editorLines = editor.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(editorLines.some((l) => /┌─ \d{2}:\d{2} ─+┐$/.test(l.trim())));
      assert.ok(editorLines.some((l) => l.includes("│  > talking to the terminal") && l.endsWith("│")));
      assert.ok(editorLines.some((l) => l.trim().startsWith("└") && l.trim().endsWith("┘")));

      // TuiAltScreen + VStack + ScrollView keeps header pinned at row 0 with 50 entries
      const fakeScreenTerm = {
        columns: 80,
        rows: 20,
        kittyProtocolActive: false,
        start() {},
        stop() {},
        async drainInput() {},
        write() {},
        moveBy() {},
        hideCursor() {},
        showCursor() {},
        clearLine() {},
        clearFromCursor() {},
        clearScreen() {},
        setTitle() {},
        setProgress() {},
        setProgramStatus() {},
      };
      const altTui = new TuiAltScreen(fakeScreenTerm, true);
      const longSession = DaySession.openOrCreate(dir, "2026-12-19");
      for (let i = 1; i <= 50; i++) {
        longSession.appendEntry(`Entry number ${i}`);
      }
      const altHeader = new HeaderBar(longSession, "2026-12-19", false);
      const altFeed = new JournalFeed(longSession, false);
      const altScroll = new ScrollView(altFeed, { follow: "end", primary: true });
      const altFooter = new FooterBar(dir, false);
      altTui.setLayoutRoot(
        new VStack([
          { component: altHeader, shrink: 0 },
          { component: altScroll, grow: 1, shrink: 1, minSize: 1 },
          { component: altFooter, shrink: 0 },
        ]),
      );
      altTui.start();
      altTui.renderNow(true);
      const screen = altTui.getScreenLines().map((l) => stripTerminalSequences(l));
      assert.equal(screen.length, 20);
      assert.ok(screen[0].includes("EKO"), `expected pinned header on row 0, got: ${JSON.stringify(screen[0])}`);
      assert.ok(screen.some((l) => l.includes("Entry number 50")), "expected latest entry visible at bottom");
      assert.ok(!screen.some((l) => l.includes("Entry number 1 ")), "expected earliest entry scrolled above viewport");
      assert.ok(screen[19].includes("Shift+Enter"), `expected pinned footer on last row, got: ${JSON.stringify(screen[19])}`);
      assert.ok(screen[19].includes("/help"), `expected /help on the footer, got: ${JSON.stringify(screen[19])}`);
      altTui.stop();
      longSession.dispose();

      s.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("dims the journal behind a popup and leaves the window at full ink", () => {
    const paper = caliper.paper("EKO");
    const mutedPaper = muteFieldLine(paper);
    assert.equal(visibleWidth(mutedPaper), visibleWidth(paper));
    assert.match(mutedPaper, /38;2;58;58;58/);
    assert.doesNotMatch(mutedPaper, /38;2;244;244;244/);
    assert.match(muteFieldLine(caliper.inkMute("x")), /38;2;33;33;33/);
    assert.match(muteFieldLine(caliper.stamp(" PAST ")), /48;2;58;58;58/);
    assert.match(muteFieldLine(caliper.stamp(" PAST ")), /38;2;4;4;4/);

    const linked = `\x1b]8;;file:///tmp/day.jsonl\x07${caliper.paper("day")}\x1b]8;;\x07`;
    const mutedLink = muteFieldLine(linked);
    assert.ok(mutedLink.includes("file:///tmp/day.jsonl"));
    assert.doesNotMatch(mutedLink, /38;2;244;244;244/);

    const plain = muteFieldLine("hello");
    assert.ok(plain.startsWith("\x1b[38;2;58;58;58m"));
    assert.ok(plain.includes("hello"));
    assert.equal(visibleWidth(plain), 5);

    const image = "\x1b_Ga=T;\x1b\\";
    assert.equal(muteFieldLine(image), image);
    assert.equal(muteFieldLine(""), "");

    const held = ["kept"];
    assert.equal(applyFieldScrim(held), held);

    const dir = makeTempDir("scrim");
    try {
      setFieldScrim(true);
      assert.notEqual(applyFieldScrim(held), held);
      const mutedHeld = applyFieldScrim(held);
      assert.match(mutedHeld[0], /38;2;58;58;58/);
      assert.ok(mutedHeld[0].includes("kept"));

      const session = DaySession.openOrCreate(dir, "2026-12-17");
      session.appendEntry("behind the window", new Date(2026, 11, 17, 21, 23, 0));
      const feed = new JournalFeed(session, false);
      const feedLines = feed.render(60);
      const prose = feedLines.find((line) => line.includes("behind the window"));
      assert.ok(prose, "expected the entry text to survive the scrim");
      assert.match(prose, /38;2;54;54;54/);
      assert.doesNotMatch(prose, /38;2;228;228;228/);
      setFieldScrim(false);
      const restored = feed.render(60);
      assert.ok(restored.some((line) => line.includes("38;2;228;228;228")));

      const fakeTui = {
        terminal: { rows: 24, columns: 80 },
        requestRender() {},
      } as unknown as import("@earendil-works/pi-tui").TUI;
      const editor = new JournalEditor(fakeTui, []);
      editor.setText("visible draft");
      setFieldScrim(true);
      const draftLine = editor.render(70).find((line) => line.includes("visible draft"));
      assert.ok(draftLine, "expected the draft to stay readable");
      assert.match(draftLine, /38;2;58;58;58/);
      assert.doesNotMatch(draftLine, /38;2;244;244;244/);
      setFieldScrim(false);

      const fakeScreenTerm = {
        columns: 80,
        rows: 24,
        kittyProtocolActive: false,
        start() {},
        stop() {},
        async drainInput() {},
        write() {},
        moveBy() {},
        hideCursor() {},
        showCursor() {},
        clearLine() {},
        clearFromCursor() {},
        clearScreen() {},
        setTitle() {},
        setProgress() {},
        setProgramStatus() {},
      };
      const altTui = new TuiAltScreen(fakeScreenTerm, true);
      const header = new HeaderBar(session, "2026-12-17", false);
      const scroll = new ScrollView(new JournalFeed(session, false), { follow: "end", primary: true });
      const footer = new FooterBar(dir, false);
      altTui.setLayoutRoot(
        new VStack([
          { component: header, shrink: 0 },
          { component: scroll, grow: 1, shrink: 1, minSize: 1 },
          { component: footer, shrink: 0 },
        ]),
      );
      altTui.start();
      altTui.renderNow(true);
      const open = altTui.getScreenLines();
      assert.ok(open[0].includes("38;2;244;244;244"), "header is full paper before a popup");

      setFieldScrim(true);
      altTui.showOverlay(new HelpOverlay({ version: "0.1.0", onClose() {} }), {
        width: 40,
        anchor: "center",
      });
      altTui.renderNow(true);
      const covered = altTui.getScreenLines();
      assert.ok(covered[0].includes("EKO"));
      assert.match(covered[0], /38;2;58;58;58/);
      assert.doesNotMatch(covered[0], /38;2;244;244;244/);
      assert.ok(
        covered.some((line) => line.includes("38;2;244;244;244") && line.includes("38;2;58;58;58")),
        "expected the bright window framed by the dimmed journal",
      );
      const helpPlain = covered.map((line) => stripTerminalSequences(line));
      assert.ok(helpPlain.some((line) => line.includes("HELP")));
      altTui.stop();
      session.dispose();
    } finally {
      setFieldScrim(false);
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("keeps past days read-only in the editor, footer, and tree", () => {
    const dir = makeTempDir("readonly");
    try {
      const fakeTui = {
        terminal: { rows: 24, columns: 80 },
        requestRender() {},
      } as unknown as import("@earendil-works/pi-tui").TUI;
      const editor = new JournalEditor(fakeTui, [{ name: "today", description: "Today" }]);
      editor.setDayContext(true, "2026-12-01");
      let blocked = 0;
      editor.onReadOnlyAttempt = () => {
        blocked += 1;
      };

      editor.handleInput("morning");
      assert.equal(editor.getText(), "");
      assert.equal(blocked, 1);

      editor.setText("carried draft");
      editor.handleInput("\r");
      assert.equal(editor.getText(), "carried draft");
      assert.equal(blocked, 2);

      editor.setText("");
      editor.handleInput("/");
      editor.handleInput("t");
      assert.equal(editor.getText(), "/t");

      const pastRaw = editor.render(80);
      const pastLines = pastRaw.map((l) => stripTerminalSequences(l));
      assert.ok(pastLines.some((l) => l.includes("READ ONLY · 2026-12-01")));
      const readOnlyLine = pastRaw.find((l) => stripTerminalSequences(l).includes("READ ONLY"));
      assert.ok(readOnlyLine?.includes("\x1b[38;2;138;138;138m"), "past prompt should use muted ink");
      assert.ok(!readOnlyLine?.includes("\x1b[48;2;244;244;244m"), "past prompt should not use the active stamp");

      editor.setDayContext(false, "2026-12-19");
      editor.setText("");
      const todayLines = editor.render(80).map((l) => stripTerminalSequences(l));
      assert.ok(!todayLines.some((l) => l.includes("READ ONLY")));

      const footer = new FooterBar(dir, false);
      const footerLine = stripTerminalSequences(footer.render(140)[0]);
      assert.ok(!footerLine.includes("Enter: add"));
      assert.ok(footerLine.includes("/quit: quit"));
      assert.ok(footerLine.includes("Shift+Enter: newline"));
      assert.ok(footerLine.includes("/help"));
      assert.ok(!footerLine.includes("/today"));

      const session = DaySession.openOrCreate(dir, "2026-12-01");
      session.appendEntry("Old thought", new Date(2026, 11, 1, 9, 0, 0));
      let wrote = false;
      let selected: string | null | undefined;
      let writeBlocked = 0;
      const tree = new TreeOverlay(
        session,
        {
          onSelectNode: (id) => {
            selected = id;
          },
          onEditNode: () => {
            wrote = true;
          },
          onSetLabel: () => {
            wrote = true;
          },
          onClose: () => {},
          onWriteBlocked: () => {
            writeBlocked += 1;
          },
        },
        14,
        { readOnly: true },
      );
      const treeLines = tree.render(70).map((l) => stripTerminalSequences(l));
      assert.ok(treeLines.some((l) => l.includes("read-only")));
      tree.handleInput("e");
      tree.handleInput("l");
      tree.handleInput("d");
      assert.equal(wrote, false);
      assert.equal(selected, undefined);
      assert.equal(writeBlocked, 3);
      tree.handleInput("\r");
      assert.equal(typeof selected, "string");
      session.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("puts the header, entries, and prompt on one page when the terminal is wide", () => {
    const dir = makeTempDir("wide-page");
    try {
      const width = 160;
      const frame = readingFrame(width);
      assert.equal(frame.active, true);

      const session = DaySession.openOrCreate(dir, "2026-12-17");
      session.appendEntry("Morning coffee on a wide screen", new Date(2026, 11, 17, 9, 14, 0));
      const feed = new JournalFeed(session, false);
      const header = new HeaderBar(session, "2026-12-17", false);
      const footer = new FooterBar(path.join(os.homedir(), "Journal"), false);
      const fakeTui = {
        terminal: { rows: 24, columns: width },
        requestRender() {},
      } as unknown as import("@earendil-works/pi-tui").TUI;
      const editor = new JournalEditor(fakeTui, [{ name: "tree", description: "Tree" }]);
      editor.setText("writing at the same measure");

      const startOf = (line: string) => {
        const plain = stripTerminalSequences(line);
        const idx = plain.search(/\S/);
        return idx === -1 ? plain.length : idx;
      };

      const rule = stripTerminalSequences(header.render(width)[1]);
      const border = editor.render(width).find((l) => stripTerminalSequences(l).includes("┌"));
      const entry = feed.render(width).find((l) => stripTerminalSequences(l).includes("Morning coffee"));
      assert.ok(border);
      assert.ok(entry);
      assert.equal(startOf(rule), 0);
      assert.equal(rule.trimEnd().length, width);
      assert.equal(startOf(border), 1);
      assert.ok(stripTerminalSequences(border).trimEnd().length >= width - 2);
      assert.equal(startOf(entry), frame.left + 5);

      const prompt = editor
        .render(width)
        .find((l) => stripTerminalSequences(l).includes("writing at the same measure"));
      assert.ok(prompt);
      const promptPlain = stripTerminalSequences(prompt);
      assert.ok(promptPlain.includes("writing at the same measure"));

      const footerPlain = stripTerminalSequences(footer.render(width)[0]);
      assert.equal(startOf(footer.render(width)[0]), 1);
      assert.equal(footerPlain.length, width);
      assert.ok(footerPlain.trimEnd().endsWith("~/Journal"));

      const narrow = readingFrame(80);
      assert.equal(narrow.active, false);
      assert.equal(popupWidth(160), 102);
      assert.equal(popupWidth(80), 80);
      const narrowRule = stripTerminalSequences(header.render(80)[1]);
      assert.equal(narrowRule.length, 80);

      session.dispose();
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it("walks the first-run tutorial and can skip before any journal exists", () => {
    let done = 0;
    const tutorial = new TutorialOverlay({
      onDone: () => {
        done += 1;
      },
    });
    const intro = tutorial.render(70).map((l) => stripTerminalSequences(l));
    assert.ok(intro.some((l) => l.includes("interstitial journal")));
    assert.ok(intro.some((l) => l.includes("EKO")));

    tutorial.handleInput("\r");
    const folder = tutorial.render(70).map((l) => stripTerminalSequences(l));
    assert.ok(folder.some((l) => l.includes("folder you choose")));

    tutorial.handleInput("\r");
    tutorial.handleInput("\r");
    const needsLine = tutorial.render(70).map((l) => stripTerminalSequences(l));
    assert.ok(needsLine.some((l) => l.includes("Type a line")));

    tutorial.handleInput("thinking about the day");
    tutorial.handleInput("\r");
    const stamped = tutorial.render(70).map((l) => stripTerminalSequences(l));
    assert.ok(stamped.some((l) => l.includes("PREVIEW")));
    assert.ok(stamped.some((l) => /\d{2}:\d{2}/.test(l)));
    assert.ok(stamped.some((l) => l.includes("thinking about the day")));
    assert.ok(stamped.some((l) => l.includes("not saved yet")));
    assert.equal(done, 0);

    tutorial.handleInput("\x1b");
    assert.equal(done, 1);
  });
});

describe("EkoApp past-day guard", () => {
  it("does not append when Enter is pressed on a past day", () => {
    const root = makeTempDir("app-past");
    const cfgPath = path.join(root, "config.json");
    const journalDir = path.join(root, "days");
    const statePath = path.join(root, "reload.json");
    const past = shiftDateStr(formatLocalDate(), -1);
    const prevCfgEnv = process.env.EKO_CONFIG_PATH;
    process.env.EKO_CONFIG_PATH = cfgPath;

    try {
      saveConfig({ version: 1, journalDir });
      const session = DaySession.openOrCreate(journalDir, past);
      session.appendEntry("already there");
      const filePath = session.filePath;
      session.dispose();
      const before = fs.readFileSync(filePath, "utf8");
      fs.writeFileSync(
        statePath,
        JSON.stringify({ date: past, draft: "sneaky thought", reviseState: null }),
      );

      const result = spawnSync(
        "python3",
        ["-c", PAST_DAY_PTY, process.execPath, DIST_ENTRY],
        {
          env: {
            ...process.env,
            EKO_CONFIG_PATH: cfgPath,
            EKO_DEV: "1",
            EKO_DEV_CHILD: "1",
            EKO_RELOAD_STATE_FILE: statePath,
            TERM: "xterm-256color",
          },
          encoding: "utf8",
          timeout: 15_000,
        },
      );
      assert.equal(
        result.status,
        0,
        `past-day app exited ${result.status}\n${result.stderr}\n${result.stdout}`,
      );
      assert.equal(fs.readFileSync(filePath, "utf8"), before);
      assert.equal(fs.existsSync(path.join(journalDir, `${formatLocalDate()}.jsonl`)), false);
    } finally {
      if (prevCfgEnv === undefined) delete process.env.EKO_CONFIG_PATH;
      else process.env.EKO_CONFIG_PATH = prevCfgEnv;
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("Agent CLI end-to-end", () => {
  it("runs eko dir, eko read (--json & text), and eko schema", () => {
    const root = makeTempDir("cli");
    const cfgPath = path.join(root, "config.json");
    const jDir = path.join(root, "days");
    const prevCfgEnv = process.env.EKO_CONFIG_PATH;
    process.env.EKO_CONFIG_PATH = cfgPath;

    try {
      saveConfig({ version: 1, journalDir: jDir });
      const s = DaySession.openOrCreate(jDir, "2026-12-17");
      const e1 = s.appendEntry("Initial thought #clarity", new Date(2026, 11, 17, 10, 15, 0));
      s.editEntry(e1.id, "Refined thought #clarity", new Date(2026, 11, 17, 10, 16, 0));
      s.dispose();

      const sNext = DaySession.openOrCreate(
        jDir,
        "2026-12-18",
        new Date(2026, 11, 18, 0, 0, 3),
        { date: "2026-12-17", entryId: e1.id, file: "2026-12-17.jsonl" },
      );
      sNext.appendEntry("Midnight carry-over", new Date(2026, 11, 18, 0, 0, 3));
      sNext.dispose();

      const env = { ...process.env, EKO_CONFIG_PATH: cfgPath };

      const dirOut = execFileSync(process.execPath, [DIST_ENTRY, "dir"], {
        env,
        encoding: "utf8",
      }).trim();
      assert.equal(dirOut, jDir);

      const readText = execFileSync(process.execPath, [DIST_ENTRY, "read", "2026-12-17"], {
        env,
        encoding: "utf8",
      });
      assert.ok(readText.includes("[10:15] Refined thought #clarity"));
      assert.ok(!readText.includes("Initial thought"), "default text read should show latest text");

      const readJsonRaw = execFileSync(
        process.execPath,
        [DIST_ENTRY, "read", "2026-12-17", "--json"],
        { env, encoding: "utf8" },
      );
      const parsed = JSON.parse(readJsonRaw) as Array<{
        branchCount: number;
        entries: Array<{ text: string; editedAt?: string; history?: Array<{ text: string }> }>;
      }>;
      assert.equal(parsed[0].branchCount, 1);
      assert.equal(parsed[0].entries.length, 1);
      assert.equal(parsed[0].entries[0].text, "Refined thought #clarity");
      assert.ok(parsed[0].entries[0].editedAt);
      assert.deepEqual(parsed[0].entries[0].history?.map((h) => h.text), ["Initial thought #clarity"]);

      const schemaOut = execFileSync(process.execPath, [DIST_ENTRY, "schema"], {
        env,
        encoding: "utf8",
      });
      assert.ok(schemaOut.includes("eko/v1"));
      assert.ok(schemaOut.includes("continuedFrom"));

      const contText = execFileSync(process.execPath, [DIST_ENTRY, "read", "2026-12-18"], {
        env,
        encoding: "utf8",
      });
      assert.ok(contText.includes("↳ continued from 2026-12-17"));

      const contJsonRaw = execFileSync(
        process.execPath,
        [DIST_ENTRY, "read", "2026-12-18", "--json"],
        { env, encoding: "utf8" },
      );
      const contJson = JSON.parse(contJsonRaw) as Array<{
        continuedFrom?: { date: string; file: string };
      }>;
      assert.equal(contJson[0].continuedFrom?.date, "2026-12-17");
      assert.equal(contJson[0].continuedFrom?.file, "2026-12-17.jsonl");
    } finally {
      if (prevCfgEnv === undefined) delete process.env.EKO_CONFIG_PATH;
      else process.env.EKO_CONFIG_PATH = prevCfgEnv;
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
