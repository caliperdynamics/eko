const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const;

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

export function getLocalTzOffset(date: Date = new Date()): string {
  const offsetMinutes = -date.getTimezoneOffset();
  const sign = offsetMinutes >= 0 ? "+" : "-";
  const abs = Math.abs(offsetMinutes);
  const hours = Math.floor(abs / 60);
  const mins = abs % 60;
  return `${sign}${pad2(hours)}:${pad2(mins)}`;
}

export function formatLocalDate(date: Date = new Date()): string {
  const y = date.getFullYear();
  const m = pad2(date.getMonth() + 1);
  const d = pad2(date.getDate());
  return `${y}-${m}-${d}`;
}

export function formatLocalIso(date: Date = new Date()): string {
  const datePart = formatLocalDate(date);
  const timePart = `${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`;
  return `${datePart}T${timePart}${getLocalTzOffset(date)}`;
}

/**
 * Extract 24-hour HH:MM.
 * When given an ISO-8601 string, preserves the wall-clock HH:MM recorded in that timestamp.
 */
export function formatTimeHHMM(isoOrDate: string | Date = new Date()): string {
  if (typeof isoOrDate === "string") {
    const match = isoOrDate.match(/T(\d{2}:\d{2})/);
    if (match) return match[1];
    const parsed = new Date(isoOrDate);
    if (!Number.isNaN(parsed.getTime())) {
      return `${pad2(parsed.getHours())}:${pad2(parsed.getMinutes())}`;
    }
    return "00:00";
  }
  return `${pad2(isoOrDate.getHours())}:${pad2(isoOrDate.getMinutes())}`;
}

export function isValidDateStr(value: string): boolean {
  const match = value.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!match) return false;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const dt = new Date(year, month - 1, day);
  return dt.getFullYear() === year && dt.getMonth() === month - 1 && dt.getDate() === day;
}

export function formatDayLabel(dateStr: string): string {
  const match = dateStr.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!match) return dateStr;
  const dt = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return `${dateStr} (${WEEKDAYS[dt.getDay()]})`;
}

export function shiftDateStr(dateStr: string, deltaDays: number): string {
  const match = dateStr.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!match) return dateStr;
  const dt = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  dt.setDate(dt.getDate() + deltaDays);
  return formatLocalDate(dt);
}

/**
 * Milliseconds until the next strict 00:00:00 local midnight (+50ms buffer).
 */
export function msUntilNextMidnight(now: Date = new Date()): number {
  const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 0, 50);
  return Math.max(50, next.getTime() - now.getTime());
}

/**
 * Extract unique lowercase #tags from entry text.
 * Ignores fragments inside URLs by requiring start-of-string or whitespace/paren before `#`.
 */
export function extractTags(text: string): string[] {
  const tags = new Set<string>();
  const re = /(?:^|[\s(])#([a-zA-Z0-9][a-zA-Z0-9/_-]*)/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(text)) !== null) {
    tags.add(match[1].toLowerCase());
  }
  return Array.from(tags);
}

export function countWords(text: string): number {
  const trimmed = text.trim();
  if (!trimmed) return 0;
  return trimmed.split(/\s+/).length;
}
