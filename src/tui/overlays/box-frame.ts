import { stripTerminalSequences, truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import { theme } from "../theme.js";

/**
 * Caliper Dynamics window frame (from caliper_web/DESIGN.md):
 * - Square corners (`border-radius: 0`)
 * - Paper-white (#f4f4f4) outer frame
 * - `#4a4a4a` title bar with paper-white uppercase label
 */
export function renderBoxFrame(
  title: string,
  bodyLines: readonly string[],
  width: number,
  footerHint?: string,
): string[] {
  const safeWidth = Math.max(24, width);
  const innerWidth = safeWidth - 4; // "│ " + content + " │"
  const barWidth = safeWidth - 2; // "│" + bar + "│"
  const frame = theme.windowFrame;

  const topBorder = frame(`┌${"─".repeat(barWidth)}┐`);

  // Plain title text inside the solid #4a4a4a plate bar so ANSI resets never leak background gaps.
  const plainTitle = stripTerminalSequences(title).trim();
  const titleText = plainTitle ? ` ${truncateToWidth(plainTitle, Math.max(1, barWidth - 2), "…")}` : "";
  const titlePad = Math.max(0, barWidth - visibleWidth(titleText));
  const titleRow = `${frame("│")}${theme.titleBar(titleText + " ".repeat(titlePad))}${frame("│")}`;

  const framedBody = bodyLines.map((line) => {
    const fitted = truncateToWidth(line, innerWidth, "…");
    const pad = Math.max(0, innerWidth - visibleWidth(fitted));
    return `${frame("│")} ${fitted}${" ".repeat(pad)} ${frame("│")}`;
  });

  let bottomBorder: string;
  if (footerHint) {
    const hintChunk = ` ${footerHint} `;
    const maxHintW = Math.max(0, safeWidth - 4);
    const fittedHint =
      visibleWidth(hintChunk) > maxHintW ? truncateToWidth(hintChunk, maxHintW) : hintChunk;
    const bottomFill = Math.max(0, safeWidth - 3 - visibleWidth(fittedHint));
    bottomBorder =
      frame("└─") + fittedHint + frame("─".repeat(bottomFill)) + frame("┘");
  } else {
    bottomBorder = frame(`└${"─".repeat(barWidth)}┘`);
  }

  return [topBorder, titleRow, ...framedBody, bottomBorder];
}
