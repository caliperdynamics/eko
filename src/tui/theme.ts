import type { EditorTheme, SelectListTheme } from "@earendil-works/pi-tui";

const RESET = "\x1b[0m";

/**
 * Exact Caliper Dynamics monochrome tokens (from caliper_web/DESIGN.md).
 * Paper-on-black field; no gradients, no glow, no soft shadow, no accent color.
 */
export const caliper = {
  paper: (s: string) => `\x1b[38;2;244;244;244m${s}${RESET}`, // #f4f4f4 --paper / --ink
  inkSoft: (s: string) => `\x1b[38;2;228;228;228m${s}${RESET}`, // #e4e4e4 --ink-soft
  linkGray: (s: string) => `\x1b[38;2;189;189;189m${s}${RESET}`, // #bdbdbd --link-underline
  inkMute: (s: string) => `\x1b[38;2;138;138;138m${s}${RESET}`, // #8a8a8a --ink-mute
  plateBarFg: (s: string) => `\x1b[38;2;74;74;74m${s}${RESET}`, // #4a4a4a --plate-bar (as border)
  hairline: (s: string) => `\x1b[38;2;58;58;58m${s}${RESET}`, // #3a3a3a --hairline

  /** Window title bar: #4a4a4a background, #f4f4f4 paper ink. */
  plateBar: (s: string) => `\x1b[48;2;74;74;74m\x1b[38;2;244;244;244m${s}${RESET}`,
  /** Inverted stamp & active selection: #f4f4f4 paper fill, #111111 --plate-ink. */
  stamp: (s: string) => `\x1b[48;2;244;244;244m\x1b[38;2;17;17;17m${s}${RESET}`,
  selection: (s: string) => `\x1b[48;2;244;244;244m\x1b[38;2;17;17;17m${s}${RESET}`,
};

export const ansi = {
  bold: (s: string) => `\x1b[1m${s}${RESET}`,
  dim: (s: string) => `\x1b[2m${s}${RESET}`,
  underline: (s: string) => `\x1b[4m${s}${RESET}`,
  inverse: (s: string) => `\x1b[7m${s}${RESET}`,
};

export const theme = {
  brand: (s: string) => ansi.bold(caliper.paper(s)),
  date: (s: string) => caliper.inkSoft(s),
  body: (s: string) => caliper.inkSoft(s),
  pastBadge: (s: string) => caliper.stamp(` ${s} `),
  branchBadge: (s: string) => caliper.inkMute(s),
  timestamp: (s: string) => caliper.inkMute(s),
  tag: (s: string) => ansi.underline(caliper.linkGray(s)),
  link: (s: string) => ansi.underline(caliper.linkGray(s)),
  label: (s: string) => caliper.paper(s),
  revised: (s: string) => caliper.inkMute(s),
  border: (s: string) => caliper.hairline(s),
  boxBorder: (s: string) => caliper.plateBarFg(s),
  windowFrame: (s: string) => caliper.paper(s),
  titleBar: (s: string) => caliper.plateBar(s),
  muted: (s: string) => caliper.inkMute(s),
  accent: (s: string) => caliper.paper(s),
  success: (s: string) => caliper.paper(s),
  warn: (s: string) => caliper.paper(s),
  error: (s: string) => ansi.bold(caliper.paper(s)),
  selectRow: (s: string) => caliper.selection(s),
};

export const selectListTheme: SelectListTheme = {
  selectedPrefix: (s) => caliper.selection(s),
  selectedText: (s) => caliper.selection(s),
  description: (s) => caliper.inkMute(s),
  scrollInfo: (s) => caliper.inkMute(s),
  noMatch: (s) => caliper.inkMute(s),
};

export const editorTheme: EditorTheme = {
  borderColor: (s) => caliper.plateBarFg(s),
  selectList: selectListTheme,
};

/**
 * While a popup is open, field truecolor is scaled by 58/244.
 * Paper `#f4f4f4` lands on hairline `#3a3a3a` and the overlay frame
 * stays the brightest ink on screen.
 */
const FIELD_SCRIM_NUM = 58;
const FIELD_SCRIM_DEN = 244;
const TRUECOLOR_RE = /\x1b\[([34])8;2;(\d{1,3});(\d{1,3});(\d{1,3})m/g;

function scaleChannel(channel: string): string {
  return String(Math.round((Number(channel) * FIELD_SCRIM_NUM) / FIELD_SCRIM_DEN));
}

const MUTED_FG = `\x1b[38;2;${scaleChannel("244")};${scaleChannel("244")};${scaleChannel("244")}m`;
const KITTY_IMAGE = "\x1b_G";
const ITERM2_IMAGE = "\x1b]1337;File=";

function isImageLine(line: string): boolean {
  return line.includes(KITTY_IMAGE) || line.includes(ITERM2_IMAGE);
}

let fieldScrim = false;

export function setFieldScrim(active: boolean): void {
  fieldScrim = active;
}

/** Scale one rendered field line. Image lines pass through unchanged. */
export function muteFieldLine(line: string): string {
  if (line.length === 0 || isImageLine(line)) return line;
  const scaled = line.replace(
    TRUECOLOR_RE,
    (_match, plane: string, r: string, g: string, b: string) =>
      `\x1b[${plane}8;2;${scaleChannel(r)};${scaleChannel(g)};${scaleChannel(b)}m`,
  );
  // `\x1b[0m` / `\x1b[39m` restore the terminal default foreground, which is
  // usually as bright as paper. Put the muted ink back after each reset.
  const recessed = scaled.replaceAll("\x1b[0m", `\x1b[0m${MUTED_FG}`).replaceAll("\x1b[39m", MUTED_FG);
  return MUTED_FG + recessed;
}

export function paintField(text: string): string {
  return fieldScrim ? muteFieldLine(text) : text;
}

export function fieldChrome(paint: (text: string) => string): (text: string) => string {
  return (text) => paintField(paint(text));
}

/** Dim a component's lines while a popup is open. Returns the same array when the scrim is off. */
export function applyFieldScrim(lines: readonly string[]): string[] {
  if (!fieldScrim) return lines as string[];
  return lines.map(muteFieldLine);
}

/**
 * Highlights inline #tags inside journal prose with subtle Caliper-style underline (#bdbdbd),
 * restoring --ink-soft (#e4e4e4) on surrounding body text.
 */
export function styleProse(text: string): string {
  const parts = text.split(/((?:^|[\s(])#[a-zA-Z0-9][a-zA-Z0-9/_-]*)/g);
  return parts
    .map((part) => {
      if (!part) return "";
      const match = part.match(/^([\s(]?)(#[a-zA-Z0-9][a-zA-Z0-9/_-]*)$/);
      if (match) {
        const [, lead, tag] = match;
        return `${lead ? caliper.inkSoft(lead) : ""}${theme.tag(tag)}`;
      }
      return caliper.inkSoft(part);
    })
    .join("");
}
