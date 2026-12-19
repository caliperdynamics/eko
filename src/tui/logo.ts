import { deflateSync } from "node:zlib";
import {
  allocateImageId,
  deleteKittyImage,
  getCapabilities,
  renderImage,
} from "@earendil-works/pi-tui";

const RESET = "\x1b[0m";

type Rgba = readonly [number, number, number, number];
type Rgb = readonly [number, number, number];

// 7B (Dithered Halos) logo spec, rendered in subdued grays so it reads quietly
// against the dark terminal field instead of a bright white beacon.
const PAPER: Rgb = [189, 189, 189]; // #bdbdbd --link-underline (solid center orb & wordmark, dimmed)
const MID: Rgb = [138, 138, 138];   // #8a8a8a --ink-mute (50% checkerboard halo, dimmed)
const OUTER: Rgb = [90, 90, 90];    // #5a5a5a (25% sparse-dot halo, dimmed)
const CLEAR: Rgba = [0, 0, 0, 0];

// Tight odd-centered 25x25 active bounds of the 7B logo (r <= 12.6, center 12).
const GRID = 25;
const CENTER = 12;

// Exact Silkscreen (8px native grid) pixel bitmap for "EKO" (15x5).
const SILKSCREEN_EKO: readonly string[] = [
  "###..#..#...##.",
  "#....#.#...#..#",
  "###..##....#..#",
  "#....#.#...#..#",
  "###..#..#...##.",
];
const WORD_W = SILKSCREEN_EKO[0].length; // 15
const WORD_H = SILKSCREEN_EKO.length;    // 5

// Shared pixel pitch (8px/cell) so 7B and Silkscreen EKO match visually without clashing weights.
const CELL_PX = 8;
const WORD_GAP = 4;
const TOTAL_W = GRID;                    // 25 -> 200 px
const TOTAL_H = GRID + WORD_GAP + WORD_H; // 34 -> 272 px
const WORD_X = Math.floor((TOTAL_W - WORD_W) / 2); // 5
const WORD_Y = GRID + WORD_GAP;                    // 29
const PNG_W = TOTAL_W * CELL_PX; // 200
const PNG_H = TOTAL_H * CELL_PX; // 272

function solid(rgb: Rgb): Rgba {
  return [rgb[0], rgb[1], rgb[2], 255];
}

function sampleCell(x: number, y: number): Rgba {
  if (y < GRID) {
    const dx = Math.abs(x - CENTER);
    const dy = Math.abs(y - CENTER);
    const r = Math.hypot(dx, dy);
    if (r <= 4.1) return solid(PAPER);
    if (r <= 8.5 && (dx + dy) % 2 === 0) return solid(MID);
    if (r <= 12.6 && dx % 2 === 0 && dy % 2 === 0) return solid(OUTER);
    return CLEAR;
  }

  const wx = x - WORD_X;
  const wy = y - WORD_Y;
  if (wx >= 0 && wx < WORD_W && wy >= 0 && wy < WORD_H && SILKSCREEN_EKO[wy][wx] === "#") {
    return solid(PAPER);
  }
  return CLEAR;
}

// --- Minimal zero-dependency RGBA PNG encoder (uses node:zlib) ---

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeAndData = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(typeAndData), 0);
  return Buffer.concat([len, typeAndData, crc]);
}

let cachedPngBase64: string | null = null;

function getLogoPngBase64(): string {
  if (cachedPngBase64) return cachedPngBase64;
  const stride = PNG_W * 4 + 1;
  const raw = Buffer.alloc(stride * PNG_H);

  for (let cy = 0; cy < TOTAL_H; cy++) {
    const rowColors: Rgba[] = new Array(TOTAL_W);
    for (let cx = 0; cx < TOTAL_W; cx++) {
      rowColors[cx] = sampleCell(cx, cy);
    }
    const baseY = cy * CELL_PX;
    for (let dy = 0; dy < CELL_PX; dy++) {
      const rowOff = (baseY + dy) * stride;
      raw[rowOff] = 0;
      for (let cx = 0; cx < TOTAL_W; cx++) {
        const [r, g, b, a] = rowColors[cx];
        if (a === 0) continue;
        const baseX = rowOff + 1 + cx * CELL_PX * 4;
        for (let dx = 0; dx < CELL_PX; dx++) {
          const off = baseX + dx * 4;
          raw[off] = r;
          raw[off + 1] = g;
          raw[off + 2] = b;
          raw[off + 3] = a;
        }
      }
    }
  }

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(PNG_W, 0);
  ihdr.writeUInt32BE(PNG_H, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // color type: RGBA (true transparency)
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const idat = deflateSync(raw, { level: 6 });
  cachedPngBase64 = Buffer.concat([
    signature,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]).toString("base64");
  return cachedPngBase64;
}

function fg(c: Rgba, ch: string): string {
  return `\x1b[38;2;${c[0]};${c[1]};${c[2]}m${ch}${RESET}`;
}

function fgBg(top: Rgba, bot: Rgba, ch: string): string {
  return (
    `\x1b[38;2;${top[0]};${top[1]};${top[2]}m` +
    `\x1b[48;2;${bot[0]};${bot[1]};${bot[2]}m` +
    `${ch}${RESET}`
  );
}

function renderHalfBlockStack(width: number): string[] {
  const lines: string[] = [];
  const leftPad = " ".repeat(Math.max(0, Math.floor((width - TOTAL_W) / 2)));
  for (let y = 0; y < TOTAL_H; y += 2) {
    let row = "";
    for (let x = 0; x < TOTAL_W; x++) {
      const top = sampleCell(x, y);
      const bot = y + 1 < TOTAL_H ? sampleCell(x, y + 1) : CLEAR;
      if (top[3] === 0 && bot[3] === 0) row += " ";
      else if (top[3] > 0 && bot[3] === 0) row += fg(top, "▀");
      else if (top[3] === 0 && bot[3] > 0) row += fg(bot, "▄");
      else row += fgBg(top, bot, "▀");
    }
    lines.push(leftPad + row);
  }
  return lines;
}

export interface RenderedLogo {
  lines: string[];
  kittyImageId?: number;
}

/**
 * Render the frameless, transparent 7B logo + Silkscreen EKO stack centered in `width`.
 * Uses Kitty / iTerm2 inline graphics when available, with a transparent half-block fallback.
 */
export function renderEkoLogoStack(
  width: number,
  maxHeightCells: number,
  existingKittyId?: number,
): RenderedLogo {
  const caps = getCapabilities();
  if (caps.images) {
    const kittyImageId = caps.images === "kitty" ? (existingKittyId ?? allocateImageId()) : undefined;
    const rendered = renderImage(
      getLogoPngBase64(),
      { widthPx: PNG_W, heightPx: PNG_H },
      {
        maxWidthCells: Math.min(20, Math.max(10, width - 4)),
        maxHeightCells: Math.min(9, Math.max(5, maxHeightCells)),
        imageId: kittyImageId,
        moveCursor: false,
      },
    );
    if (rendered) {
      const leftPad = " ".repeat(Math.max(0, Math.floor((width - rendered.columns) / 2)));
      if (caps.images === "kitty") {
        const lines = [leftPad + rendered.sequence];
        for (let i = 0; i < rendered.rows - 1; i++) lines.push("");
        return { lines, kittyImageId };
      }
      const lines: string[] = [];
      for (let i = 0; i < rendered.rows - 1; i++) lines.push("");
      const moveUp = rendered.rows > 1 ? `\x1b[${rendered.rows - 1}A` : "";
      lines.push(moveUp + leftPad + rendered.sequence);
      return { lines };
    }
  }
  return { lines: renderHalfBlockStack(width) };
}

export function clearEkoLogoImage(kittyImageId: number | undefined, write?: (seq: string) => void): void {
  if (kittyImageId !== undefined) {
    write?.(deleteKittyImage(kittyImageId));
  }
}
