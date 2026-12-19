import { stripTerminalSequences, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import { theme } from "../theme.js";

/**
 * Caliper Dynamics window frame (from caliper_web/DESIGN.md):
 * - Square corners (`border-radius: 0`)
 * - Paper-white (#f4f4f4) outer frame, closed on every side
 * - `#4a4a4a` title bar with paper-white uppercase label
 * - `#4a4a4a` footer bar for commands and status, above the bottom rule
 */
export interface BoxFooter {
  /** Key hints, for example "Enter switch | Esc close". */
  hint: string;
  /** Status such as "Showing 46-74 of 94". Shown on the right when it fits. */
  info?: string;
}

const FIELD_BG = "\x1b[48;2;0;0;0m";

export function renderBoxFrame(
  title: string,
  bodyLines: readonly string[],
  width: number,
  footer?: string | BoxFooter,
): string[] {
  const safeWidth = Math.max(24, width);
  const innerWidth = safeWidth - 4; // "│ " + content + " │"
  const barWidth = safeWidth - 2; // "│" + bar + "│"
  const frame = theme.windowFrame;

  const topBorder = frame(`┌${"─".repeat(barWidth)}┐`);

  // Plain title text inside the solid #4a4a4a plate bar so ANSI resets never leak background gaps.
  const plainTitle = stripTerminalSequences(title).trim();
  const titleText = plainTitle ? ` ${truncateToWidth(plainTitle, Math.max(1, barWidth - 1), "…")}` : "";
  const titlePad = Math.max(0, barWidth - visibleWidth(titleText));
  const titleRow = `${frame("│")}${theme.titleBar(titleText + " ".repeat(titlePad))}${frame("│")}`;

  const framedBody = bodyLines.map((line) => frameContentRow(line, innerWidth, frame));

  const footerRows = footerBand(footer, barWidth, frame);
  const bottomBorder = frame(`└${"─".repeat(barWidth)}┘`);

  return [topBorder, titleRow, ...framedBody, ...footerRows, bottomBorder];
}

/** Body cell: paper side rules and a solid black panel, so the journal cannot show through. */
function frameContentRow(
  line: string,
  innerWidth: number,
  frame: (text: string) => string,
): string {
  const fitted = truncateToWidth(line, innerWidth, "…");
  const pad = Math.max(0, innerWidth - visibleWidth(fitted));
  const filled = fitted.replaceAll("\x1b[0m", `\x1b[0m${FIELD_BG}`);
  return `${frame("│")}${FIELD_BG} ${filled}${" ".repeat(pad)} \x1b[0m${frame("│")}`;
}

function footerBand(
  footer: string | BoxFooter | undefined,
  barWidth: number,
  frame: (text: string) => string,
): string[] {
  if (!footer) return [];
  const hint = typeof footer === "string" ? footer : footer.hint;
  const info = typeof footer === "string" ? undefined : footer.info;
  const texts = layoutFooter(hint, info, Math.max(1, barWidth - 1));
  if (texts.length === 0) return [];

  const divider = frame(`├${"─".repeat(barWidth)}┤`);
  return [divider, ...texts.map((text) => plateRow(text, barWidth, frame))];
}

/** One plate row when hint and info share the bar; otherwise info, then the commands. */
function layoutFooter(hint: string, info: string | undefined, width: number): string[] {
  const hintPlain = stripTerminalSequences(hint).trim();
  const infoPlain = info ? stripTerminalSequences(info).trim() : "";
  if (!hintPlain && !infoPlain) return [];
  if (
    hintPlain &&
    infoPlain &&
    visibleWidth(hintPlain) + 2 + visibleWidth(infoPlain) <= width
  ) {
    const gap = width - visibleWidth(hintPlain) - visibleWidth(infoPlain);
    return [`${hintPlain}${" ".repeat(gap)}${infoPlain}`];
  }
  const rows: string[] = [];
  if (infoPlain) rows.push(truncateToWidth(infoPlain, width, "…"));
  if (hintPlain) rows.push(truncateToWidth(hintPlain, width, "…"));
  return rows;
}

function plateRow(text: string, barWidth: number, frame: (text: string) => string): string {
  const body = ` ${truncateToWidth(text, Math.max(1, barWidth - 1), "…")}`;
  const pad = Math.max(0, barWidth - visibleWidth(body));
  return `${frame("│")}${theme.titleBar(body + " ".repeat(pad))}${frame("│")}`;
}
