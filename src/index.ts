#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  runDirCommand,
  runHelpCommand,
  runReadCommand,
  runSchemaCommand,
} from "./cli/commands.js";
import { EkoApp, EXIT_CODE_RELOAD } from "./tui/app.js";

const VERSION = "0.1.0";

function runDevSupervisor(): never {
  const statePath = path.join(os.tmpdir(), `eko-dev-reload-${process.pid}.json`);
  const ignoreSigint = () => {
    // Let the child TUI process own Ctrl+C cleanly.
  };
  process.on("SIGINT", ignoreSigint);

  try {
    while (true) {
      const result = spawnSync(
        process.execPath,
        [...process.execArgv, ...process.argv.slice(1)],
        {
          stdio: "inherit",
          env: {
            ...process.env,
            EKO_DEV: "1",
            EKO_DEV_CHILD: "1",
            EKO_RELOAD_STATE_FILE: statePath,
          },
        },
      );

      if (result.status === EXIT_CODE_RELOAD) {
        continue;
      }

      fs.rmSync(statePath, { force: true });
      process.exit(result.status ?? 0);
    }
  } finally {
    process.off("SIGINT", ignoreSigint);
    fs.rmSync(statePath, { force: true });
  }
}

function main(): void {
  const rawArgs = process.argv.slice(2);
  const devFlag = rawArgs.includes("--dev");
  const devMode = devFlag || process.env.EKO_DEV === "1";
  const args = rawArgs.filter((a) => a !== "--dev");
  const cmd = args[0];

  if (!cmd) {
    if (!process.stdin.isTTY || !process.stdout.isTTY) {
      console.error(
        "eko interactive TUI requires a TTY. Use `eko read`, `eko dir`, or `eko schema` for non-interactive usage.",
      );
      process.exit(1);
    }

    if (devMode && process.env.EKO_DEV_CHILD !== "1") {
      runDevSupervisor();
    }

    process.title = "eko";
    const app = new EkoApp({
      version: VERSION,
      devMode,
      reloadStatePath: process.env.EKO_RELOAD_STATE_FILE,
    });
    app.start();
    return;
  }

  try {
    switch (cmd) {
      case "dir":
        runDirCommand(args.slice(1));
        break;
      case "read":
        runReadCommand(args.slice(1));
        break;
      case "schema":
        runSchemaCommand();
        break;
      case "help":
      case "--help":
      case "-h":
        runHelpCommand();
        break;
      case "--version":
      case "-v":
        console.log(`eko ${VERSION}`);
        break;
      default:
        console.error(`Unknown subcommand: ${cmd}\n`);
        runHelpCommand();
        process.exit(1);
    }
  } catch (err) {
    console.error(`Error: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}

main();
