/**
 * check-dist-cli.mjs — the host wiring for check-dist.mjs.
 *
 * Usage, from an app directory, after `vite build`:
 *
 *     node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
 *
 * It reads only the directory it is given, never follows a symlink, and refuses
 * what it cannot read in full.  (Hand-written bridge; see the README.)
 */

import { closeSync, constants, fstatSync, openSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { checkDist } from "./check-dist.mjs";

/** Far above any bundle here; a larger file is a failure, not a skip. */
const MAX_BYTES = 32 * 1024 * 1024;

function readRegularFile(path) {
  const fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  try {
    if (fstatSync(fd).size > MAX_BYTES) throw new Error(`${path} is larger than ${MAX_BYTES} bytes`);
    return readFileSync(fd, "utf8");
  } finally {
    closeSync(fd);
  }
}

function listFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return listFiles(path);
    if (!entry.isFile()) throw new Error(`${path} is not a regular file`);
    return [{ name: path, text: readRegularFile(path) }];
  });
}

const reporter = {
  info: (line) => console.log(line),
  problem: (line) => console.error(line),
};

try {
  const dir = process.argv[2];
  if (!dir) throw new Error("usage: check-dist-cli.mjs <dist directory>");
  if (!checkDist(listFiles(dir), reporter)) process.exitCode = 1;
} catch (error) {
  reporter.problem(`check-dist: ${error.message}`);
  process.exitCode = 1;
}
