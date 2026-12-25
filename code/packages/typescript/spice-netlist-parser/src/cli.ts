#!/usr/bin/env node

import { readFile } from "node:fs/promises";
import { stdin, stderr, stdout } from "node:process";
import { pathToFileURL } from "node:url";

import { CLI_ERROR_CODE, inspectNetlistJson, runNetlistJson } from "./index.js";

export const CLI_USAGE =
  "usage: spice-netlist-parser <inspect|run> --json <deck|- >\n" +
  "       spice-netlist-parser run --json --max-points <count> <deck|- >\n";

/**
 * The four things the command needs from its host. `main` receives them, so a
 * test hands in strings and arrays where the command line hands in the process.
 */
export interface CliIo {
  /** Read the deck file named on the command line. */
  readText(path: string): Promise<string>;
  /** Read the whole of standard input (the deck named `-`). */
  readStandardInput(): Promise<string>;
  /** Append to standard output. */
  out(text: string): void;
  /** Append to standard error. */
  err(text: string): void;
}

export async function main(argv: readonly string[], io: CliIo): Promise<number> {
  const raised = argv.length === 5 && argv[0] === "run" && argv[2] === "--max-points";
  if ((argv.length !== 3 && !raised) || !["inspect", "run"].includes(argv[0]!) || argv[1] !== "--json") {
    io.err(CLI_USAGE);
    return 2;
  }

  const deck = argv[argv.length - 1]!;
  // The library checks the number; text that is not one arrives as NaN.
  const limits = raised ? { totalAnalysisPoints: Number(argv[3]) } : {};

  try {
    const text = deck === "-" ? await io.readStandardInput() : await io.readText(deck);
    io.out(argv[0] === "inspect" ? inspectNetlistJson(text) : runNetlistJson(text, limits));
    return 0;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    io.err(`${CLI_ERROR_CODE}: ${message}\n`);
    return 1;
  }
}

// The one place this program touches the host.
const processIo: CliIo = {
  readText: (path) => readFile(path, "utf8"),
  async readStandardInput() {
    let text = "";
    for await (const chunk of stdin) {
      text += chunk;
    }
    return text;
  },
  out: (text) => void stdout.write(text),
  err: (text) => void stderr.write(text),
};

// Run only when executed directly, not when imported. Compare URLs, not a
// hand-built `file://${path}` string: on Windows argv[1] is `D:\a\...\cli.js`
// while import.meta.url is `file:///D:/a/.../cli.js`, so the string form never
// matched there and the CLI silently printed nothing with exit status 0.
if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2), processIo).then((status) => {
    process.exitCode = status;
  });
}
