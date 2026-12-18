import {
  type Component,
  type Focusable,
  Input,
  Key,
  matchesKey,
  wrapTextWithAnsi,
} from "@earendil-works/pi-tui";
import { expandPath, listJournalFiles, shortenHomePath } from "../../config.js";
import { theme } from "../theme.js";
import { renderBoxFrame } from "./box-frame.js";

export type DirOverlayMode = "setup" | "migrate";

export interface DirOverlayOptions {
  mode: DirOverlayMode;
  initialPath: string;
  currentDir?: string;
  onConfirm: (targetDir: string) => string | null; // returns error string on failure, null on success
  onCancel?: () => void;
}

export class DirOverlay implements Component, Focusable {
  focused = false;
  readonly capturesViewportInput = true;

  private readonly mode: DirOverlayMode;
  private readonly currentDir?: string;
  private readonly fileCountToMove: number;
  private readonly onConfirm: (targetDir: string) => string | null;
  private readonly onCancel?: () => void;
  private readonly input: Input;
  private errorMessage: string | null = null;

  constructor(options: DirOverlayOptions) {
    this.mode = options.mode;
    this.currentDir = options.currentDir;
    this.fileCountToMove = options.currentDir ? listJournalFiles(options.currentDir).length : 0;
    this.onConfirm = options.onConfirm;
    this.onCancel = options.onCancel;

    this.input = new Input({
      prompt: "dir> ",
      placeholder: "~/Journal/eko",
      placeholderStyle: theme.muted,
    });
    this.input.setValue(options.initialPath);
    this.input.onSubmit = (value) => {
      this.submit(value);
    };
    this.input.onEscape = () => {
      if (this.mode === "migrate" && this.onCancel) {
        this.onCancel();
      }
    };
  }

  private submit(rawValue: string): void {
    const trimmed = rawValue.trim();
    if (!trimmed) {
      this.errorMessage = "Please enter a directory path.";
      return;
    }
    const err = this.onConfirm(trimmed);
    if (err) {
      this.errorMessage = err;
    } else {
      this.errorMessage = null;
    }
  }

  invalidate(): void {
    this.input.invalidate();
  }

  handleInput(data: string): void {
    this.input.focused = this.focused;

    if (matchesKey(data, Key.ctrl("c"))) {
      if (this.onCancel) {
        this.onCancel();
      }
      return;
    }

    if (matchesKey(data, Key.escape) && this.mode === "migrate" && this.onCancel) {
      this.onCancel();
      return;
    }

    this.errorMessage = null;
    this.input.handleInput(data);
  }

  render(width: number): readonly string[] {
    this.input.focused = this.focused;
    const innerWidth = Math.max(20, width - 4);
    const title =
      this.mode === "setup"
        ? "EKO · FIRST-RUN SETUP"
        : "CHANGE JOURNAL DIRECTORY";

    const body: string[] = [];

    if (this.mode === "setup") {
      body.push(
        ...wrapTextWithAnsi(
          "Choose where eko should store your daily YYYY-MM-DD.jsonl journal files:",
          innerWidth,
        ),
      );
      body.push(
        ...wrapTextWithAnsi(
          theme.muted("You can change this later anytime with /dir (all journals move automatically)."),
          innerWidth,
        ),
      );
    } else {
      const currentLabel = this.currentDir ? shortenHomePath(this.currentDir) : "(unset)";
      body.push(`${theme.muted("Current:")} ${theme.accent(currentLabel)}`);
      body.push(
        ...wrapTextWithAnsi(
          theme.muted(
            `Moving ${this.fileCountToMove} daily journal ${this.fileCountToMove === 1 ? "file" : "files"} to the new directory.`,
          ),
          innerWidth,
        ),
      );
    }

    body.push("");
    body.push(...this.input.render(innerWidth));

    const currentVal = this.input.getValue().trim();
    if (currentVal) {
      const resolved = expandPath(currentVal);
      body.push(...wrapTextWithAnsi(`${theme.muted("Resolved:")} ${theme.muted(resolved)}`, innerWidth));
    }

    if (this.errorMessage) {
      body.push("");
      body.push(...wrapTextWithAnsi(theme.error(`✗ ${this.errorMessage}`), innerWidth));
    }

    const footerHint =
      this.mode === "setup"
        ? theme.muted("Enter confirm · Ctrl+C quit")
        : theme.muted("Enter move journals · Esc cancel");

    return renderBoxFrame(title, body, width, footerHint);
  }
}
