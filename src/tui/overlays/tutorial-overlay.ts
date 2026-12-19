import {
  type Component,
  type Focusable,
  Input,
  Key,
  matchesKey,
  visibleWidth,
  wrapTextWithAnsi,
} from "@earendil-works/pi-tui";
import { formatTimeHHMM } from "../../utils/time.js";
import { clearEkoLogoImage, renderEkoLogoStack } from "../logo.js";
import { styleProse, theme } from "../theme.js";
import { renderBoxFrame } from "./box-frame.js";

export interface TutorialOverlayOptions {
  onDone: () => void;
  onCleanupImage?: (seq: string) => void;
  /** Dev replay returns to the journal. First launch continues to the folder prompt. */
  replay?: boolean;
}

type TutorialStep = "intro" | "folder" | "practice" | "stamp";

const INTRO = [
  "Eko is an interstitial journal.",
  "Every entry is stamped with the time you wrote it, so a day stays a sequence of moments.",
];

const FOLDER = [
  "Those entries live in daily files, in a folder you choose.",
  "You will pick that folder when this is done. You can move it later.",
];

const PRACTICE = [
  "After that, you only type and press Enter.",
  "Doing something, thinking, or researching — write a line. Try it now.",
];

export class TutorialOverlay implements Component, Focusable {
  focused = false;
  readonly capturesViewportInput = true;

  private readonly onDone: () => void;
  private readonly onCleanupImage?: (seq: string) => void;
  private readonly replay: boolean;
  private readonly input: Input;

  private step: TutorialStep = "intro";
  private practiceText = "";
  private practiceTime = "";
  private practiceHint: string | null = null;
  private finished = false;
  private kittyImageId: number | undefined;

  constructor(options: TutorialOverlayOptions) {
    this.onDone = options.onDone;
    this.onCleanupImage = options.onCleanupImage;
    this.replay = Boolean(options.replay);
    this.input = new Input({
      prompt: "> ",
      placeholder: "what you're doing, or thinking",
      placeholderStyle: theme.muted,
    });
  }

  invalidate(): void {
    this.input.invalidate();
  }

  handleInput(data: string): void {
    if (this.finished) return;
    if (matchesKey(data, Key.escape) || matchesKey(data, Key.ctrl("c"))) {
      this.finish();
      return;
    }

    if (this.step === "practice") {
      this.input.focused = this.focused;
      if (matchesKey(data, Key.enter)) {
        this.submitPractice(this.input.getValue());
        return;
      }
      this.practiceHint = null;
      this.input.handleInput(data);
      return;
    }

    if (matchesKey(data, Key.enter)) {
      this.advance();
    }
  }

  private advance(): void {
    if (this.step === "intro") {
      this.step = "folder";
      return;
    }
    if (this.step === "folder") {
      this.step = "practice";
      return;
    }
    this.finish();
  }

  private submitPractice(raw: string): void {
    const text = raw.trim();
    if (!text) {
      this.practiceHint = "Type a line, then press Enter.";
      return;
    }
    this.practiceText = text;
    this.practiceTime = formatTimeHHMM();
    this.step = "stamp";
  }

  private finish(): void {
    if (this.finished) return;
    this.finished = true;
    this.clearLogo();
    this.onDone();
  }

  private clearLogo(): void {
    if (this.kittyImageId === undefined) return;
    clearEkoLogoImage(this.kittyImageId, this.onCleanupImage);
    this.kittyImageId = undefined;
  }

  render(width: number): readonly string[] {
    const logo = renderEkoLogoStack(width, 6, this.kittyImageId);
    this.kittyImageId = logo.kittyImageId;
    const logoLines = logo.lines.length > 8 ? logo.lines.slice(0, 8) : logo.lines;

    const innerWidth = Math.max(20, width - 4);
    const paragraphs = this.paragraphs();
    const body: string[] = [];
    for (const paragraph of paragraphs) {
      body.push(...wrapTextWithAnsi(paragraph, innerWidth));
      body.push("");
    }
    if (body.length > 0 && body[body.length - 1] === "") body.pop();

    if (this.step === "practice") {
      this.input.focused = this.focused;
      body.push("");
      body.push(...this.input.render(innerWidth));
      if (this.practiceHint) {
        body.push(...wrapTextWithAnsi(theme.muted(this.practiceHint), innerWidth));
      }
    }

    if (this.step === "stamp") {
      const explanation = body.splice(0, body.length);
      body.push(...this.entryPreview(innerWidth), "");
      body.push(...explanation);
    }

    const footer =
      this.step === "practice"
        ? theme.muted("Enter log the line | Esc skip")
        : this.step === "stamp"
          ? theme.muted(this.replay ? "Enter return | Esc skip" : "Enter choose a folder | Esc skip")
          : theme.muted("Enter continue | Esc skip");

    return [...logoLines, "", ...renderBoxFrame("EKO", body, width, footer)];
  }

  private paragraphs(): string[] {
    if (this.step === "intro") return INTRO;
    if (this.step === "folder") {
      return this.replay
        ? [
            "Those entries live in daily files, in a folder you chose.",
            "You can move that folder later with /dir.",
          ]
        : FOLDER;
    }
    if (this.step === "practice") return PRACTICE;
    return [
      this.replay
        ? "That practice line is not saved. On the journal, Enter does this for real."
        : "That line is not saved yet. After you choose a folder, Enter does this for real.",
      "Over time the stamps show how you spend your time.",
    ];
  }

  /** A small journal window: time above the prose, the same way an entry is shown. */
  private entryPreview(innerWidth: number): string[] {
    const contentWidth = Math.min(
      Math.max(24, visibleWidth(this.practiceText) + 2),
      Math.max(24, innerWidth - 6),
    );
    const boxWidth = Math.min(innerWidth, contentWidth + 4);
    const boxInner = Math.max(8, boxWidth - 4);
    const prose = wrapTextWithAnsi(styleProse(this.practiceText), boxInner);
    const frame = renderBoxFrame("PREVIEW", [theme.timestamp(this.practiceTime), ...prose], boxWidth);
    const shift = Math.max(0, Math.floor((innerWidth - boxWidth) / 2));
    return frame.map((line) => " ".repeat(shift) + line);
  }
}
