/**
 * The Node versions of the ports declared in `generator.ts`, and the only file
 * here that reaches the filesystem and streams.  It is separate from
 * `index.ts` so that tests can exercise the real adapters directly, and so that
 * importing the library does not hand anyone this authority by accident.
 *
 * The authority it gives is what `required_capabilities.json` declares: read
 * the CLI spec and the `--language-spec` file, create `--output-dir` through a
 * staging directory beside it (removing only that on failure), and write to
 * stdout and stderr.
 *
 * These adapters are a hand-written bridge, to be generated from the
 * capability contracts once the TypeScript capability lane exists.
 *
 * @module vscode-lang-extension-generator/node-host
 */

import { randomUUID } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import type { CliHost, PathKind } from "./generator.js";

/**
 * The CLI spec is `code/programs/vscode-lang-extension-generator.json`.  This
 * file is three directories below `code/programs` both as `src/index.ts`
 * (tsx) and as `dist/node-host.js` (tsc).
 */
const CLI_SPEC = path.join(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "vscode-lang-extension-generator.json",
);

/** `lstat`, so that a link is reported as a link (junctions included). */
function kind(file: string): PathKind {
  try {
    const stat = fs.lstatSync(file);
    if (stat.isSymbolicLink()) return "symlink";
    return stat.isDirectory() ? "directory" : "other";
  } catch (error) {
    const code = (error as NodeJS.ErrnoException).code;
    // ENOTDIR: a parent is a file, which the walk upwards will then find.
    if (code === "ENOENT" || code === "ENOTDIR") return "absent";
    throw error;
  }
}

/**
 * Read at most `maxBytes` bytes.  The loop, not a size from `stat`, bounds the
 * read, so a device or pipe that reports no size cannot exhaust memory.
 */
function readBounded(file: string, maxBytes: number): string {
  const buffer = Buffer.alloc(maxBytes + 1);
  const fd = fs.openSync(file, "r");
  let length = 0;
  try {
    let read = 1;
    while (read > 0 && length < buffer.length) {
      read = fs.readSync(fd, buffer, length, buffer.length - length, null);
      length += read;
    }
  } finally {
    fs.closeSync(fd);
  }
  if (length > maxBytes) throw new Error(`larger than ${maxBytes} bytes`);
  return buffer.toString("utf-8", 0, length);
}

export const nodeHost: CliHost = {
  files: {
    kind,
    // Not recursive: it fails on anything already there, links included.
    createDirectory: (dir) => void fs.mkdirSync(dir),
    // `wx`: fail if the path exists, even as a dangling symlink.
    writeNewFile: (file, content) =>
      fs.writeFileSync(file, content, { encoding: "utf-8", flag: "wx" }),
    rename: (from, to) => fs.renameSync(from, to),
    // `rmSync` unlinks a symbolic link; it does not descend into it.
    removeTree: (dir) => fs.rmSync(dir, { recursive: true, force: true }),
    stagingSuffix: () => randomUUID(),
  },
  source: { readText: readBounded },
  report: {
    out: (text) => void process.stdout.write(text),
    err: (text) => void process.stderr.write(text),
  },
  readCliSpec: () => fs.readFileSync(CLI_SPEC, "utf-8"),
};
