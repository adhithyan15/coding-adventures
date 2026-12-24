/**
 * node.host.ts — the only file of this package that touches the operating
 * system.
 *
 * Everything else in `src/` is pure: it takes the spec as text and asks an
 * injected `pathKind` about paths. These two functions are the Node adapters a
 * composer links in (CLAUDE.md rules 16 to 18):
 *
 *     readSpecFile(path)   read one spec file
 *     nodePathKind(path)   say what is at one path
 *
 * They are hand-written bridges, to be generated from Warrant capability
 * contracts once those exist. `required_capabilities.json` declares the file
 * system reads they make.
 *
 * @module node.host
 */

import { closeSync, openSync, readSync, statSync } from "fs";
import { DEFAULT_LIMITS } from "./limits.js";
import type { PathKind } from "./types.js";

/**
 * Read a spec file as UTF-8 text, but no more of it than `maxBytes` + 1
 * bytes: the loader then sees that it is too long without the whole of an
 * enormous (or endless, `/dev/zero`) file being held in memory. Errors are
 * Node's own; `api.host.ts` turns them into `SpecError`.
 */
export function readSpecFile(
  path: string,
  maxBytes: number = DEFAULT_LIMITS.maxSpecBytes,
): string {
  const chunk = Buffer.alloc(65536);
  const chunks: Buffer[] = [];
  let total = 0;
  const file = openSync(path, "r");
  try {
    while (total <= maxBytes) {
      const wanted = Math.min(chunk.length, maxBytes + 1 - total);
      const got = readSync(file, chunk, 0, wanted, null);
      if (got === 0) break;
      chunks.push(Buffer.from(chunk.subarray(0, got)));
      total += got;
    }
  } finally {
    closeSync(file);
  }
  return Buffer.concat(chunks).toString("utf-8");
}

/**
 * Name the kind of thing a `stat` result describes. Separate from the call
 * that obtains it, so that the "other" answer can be tested with a stand-in
 * instead of needing a device or a socket on every platform.
 */
export function kindOfStat(stat: {
  isFile(): boolean;
  isDirectory(): boolean;
}): PathKind {
  if (stat.isFile()) return "file";
  return stat.isDirectory() ? "directory" : "other";
}

/**
 * What is at `path`, following symbolic links. A path that cannot be examined
 * (absent, no permission, not a path at all) is "missing".
 *
 * The answer is one observation: the file can change afterwards (CWE-367), so
 * a consumer that opens it must still handle that.
 */
export function nodePathKind(path: string): PathKind {
  try {
    return kindOfStat(statSync(path));
  } catch {
    return "missing";
  }
}
