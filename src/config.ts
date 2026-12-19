import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export interface EkoConfig {
  version: 1;
  journalDir: string;
}

export const JOURNAL_FILENAME_RE = /^(\d{4}-\d{2}-\d{2})\.jsonl$/;

export function getConfigPath(): string {
  if (process.env.EKO_CONFIG_PATH) {
    return path.resolve(process.env.EKO_CONFIG_PATH);
  }
  const xdg = process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config");
  return path.join(xdg, "eko", "config.json");
}

export function getDefaultJournalDir(): string {
  return path.join(os.homedir(), "Journal", "eko");
}

export function expandPath(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "";
  if (trimmed === "~") return os.homedir();
  if (trimmed.startsWith("~/") || trimmed.startsWith("~\\")) {
    return path.resolve(os.homedir(), trimmed.slice(2));
  }
  return path.resolve(trimmed);
}

export function shortenHomePath(absPath: string): string {
  const home = os.homedir();
  if (absPath === home) return "~";
  if (absPath.startsWith(home + path.sep)) {
    return "~" + absPath.slice(home.length);
  }
  return absPath;
}

export function loadConfig(): EkoConfig | null {
  const configPath = getConfigPath();
  if (!fs.existsSync(configPath)) return null;
  try {
    const raw = fs.readFileSync(configPath, "utf8");
    const parsed = JSON.parse(raw) as Partial<EkoConfig>;
    if (typeof parsed.journalDir === "string" && parsed.journalDir.trim().length > 0) {
      return {
        version: 1,
        journalDir: expandPath(parsed.journalDir),
      };
    }
    return null;
  } catch {
    return null;
  }
}

export function saveConfig(config: EkoConfig): void {
  const configPath = getConfigPath();
  const dir = path.dirname(configPath);
  fs.mkdirSync(dir, { recursive: true });
  const normalized: EkoConfig = {
    version: 1,
    journalDir: expandPath(config.journalDir),
  };
  const tmpPath = `${configPath}.tmp.${process.pid}.${Date.now()}`;
  fs.writeFileSync(tmpPath, JSON.stringify(normalized, null, 2) + "\n", "utf8");
  fs.renameSync(tmpPath, configPath);
}

export function ensureJournalDir(dirPath: string): string {
  const resolved = expandPath(dirPath);
  if (!resolved) {
    throw new Error("Journal directory path cannot be empty.");
  }
  fs.mkdirSync(resolved, { recursive: true });
  const stat = fs.statSync(resolved);
  if (!stat.isDirectory()) {
    throw new Error(`Not a directory: ${resolved}`);
  }
  return resolved;
}

/**
 * Returns daily journal filenames (`YYYY-MM-DD.jsonl`) sorted newest-first.
 */
export function listJournalFiles(journalDir: string): string[] {
  if (!fs.existsSync(journalDir)) return [];
  const entries = fs.readdirSync(journalDir, { withFileTypes: true });
  return entries
    .filter((entry) => entry.isFile() && JOURNAL_FILENAME_RE.test(entry.name))
    .map((entry) => entry.name)
    .sort((a, b) => b.localeCompare(a));
}

/**
 * Nearest journal date in `dates` (newest-first) that is older or newer than `current`.
 * Returns null when the walk cannot go further.
 */
export function neighborJournalDate(
  dates: readonly string[],
  current: string,
  direction: "older" | "newer",
): string | null {
  if (direction === "older") {
    return dates.find((date) => date < current) ?? null;
  }
  let nearest: string | null = null;
  for (const date of dates) {
    if (date > current && (nearest === null || date < nearest)) {
      nearest = date;
    }
  }
  return nearest;
}

function moveFileSafe(src: string, dst: string): void {
  try {
    fs.renameSync(src, dst);
  } catch (err) {
    const code = (err as NodeJS.ErrnoException).code;
    if (code !== "EXDEV") {
      throw err;
    }
    fs.copyFileSync(src, dst, fs.constants.COPYFILE_EXCL);
    const srcSize = fs.statSync(src).size;
    const dstSize = fs.statSync(dst).size;
    if (srcSize !== dstSize) {
      fs.rmSync(dst, { force: true });
      throw new Error(`Copy verification failed while moving ${path.basename(src)}`);
    }
    fs.unlinkSync(src);
  }
}

export interface MigrationResult {
  fromDir: string;
  toDir: string;
  movedFiles: string[];
  movedCount: number;
}

/**
 * Safely moves all `YYYY-MM-DD.jsonl` daily journal files from `fromDir` to `toDir`
 * and updates `config.json`. Aborts with zero files moved if any filename collides.
 */
export function migrateJournalDirectory(fromDirInput: string, toDirInput: string): MigrationResult {
  const fromDir = expandPath(fromDirInput);
  const toDir = expandPath(toDirInput);

  if (!toDir) {
    throw new Error("Target directory cannot be empty.");
  }
  if (fromDir === toDir) {
    throw new Error("Target directory is already the current journal directory.");
  }

  ensureJournalDir(toDir);

  const files = listJournalFiles(fromDir);

  // Pre-flight collision check so we never overwrite an existing journal.
  const collisions = files.filter((file) => fs.existsSync(path.join(toDir, file)));
  if (collisions.length > 0) {
    const preview = collisions.slice(0, 5).join(", ");
    const suffix = collisions.length > 5 ? ` (+${collisions.length - 5} more)` : "";
    throw new Error(
      `Destination already contains conflicting journal file(s): ${preview}${suffix}. Move aborted.`,
    );
  }

  const movedFiles: string[] = [];
  for (const file of files) {
    const src = path.join(fromDir, file);
    const dst = path.join(toDir, file);
    moveFileSafe(src, dst);
    movedFiles.push(file);
  }

  saveConfig({ version: 1, journalDir: toDir });

  return {
    fromDir,
    toDir,
    movedFiles,
    movedCount: movedFiles.length,
  };
}
