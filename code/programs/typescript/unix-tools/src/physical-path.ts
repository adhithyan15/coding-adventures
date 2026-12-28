/**
 * physical-path -- building and resolving paths without rewriting them.
 *
 * === Two readings of `..` ===
 *
 * With `l -> deep/sub`, what is `l/..`?
 *
 *     textual:   "l/.." has a name and then "..", so they cancel:  "."
 *     physical:  follow `l` to deep/sub, THEN go up:               "deep"
 *
 * The kernel reads paths physically, and so must a tool that is about to act
 * on one. Node's `path.resolve`, `path.join` and `path.normalize` all read
 * them textually, so none of them may touch a path the user typed before it
 * reaches the filesystem (#24031).
 *
 * @module physical-path
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { isLossy, lossyNameMessage } from "./unix-parser.js";

/**
 * `name` seen from the directory `dir`, joined as text and otherwise left
 * exactly as it is. An absolute `name` stands alone.
 *
 *     joinPath("/a", "l/..")   ->  "/a/l/.."      path.join would say "/a"
 *     joinPath("/", "x")       ->  "/x"
 *     joinPath("/a", "/b")     ->  "/b"
 */
export function joinPath(dir: string, name: string): string {
  if (path.isAbsolute(name)) return name;
  return dir.endsWith("/") ? dir + name : `${dir}/${name}`;
}

/** `name`, unless decoding it lost bytes and it now names something else. */
export function faithfulName(name: string): string {
  if (isLossy(name)) {
    throw new Error(lossyNameMessage(name));
  }
  return name;
}

const REASONS: Record<string, string> = {
  EACCES: "Permission denied",
  ELOOP: "Too many levels of symbolic links",
  ENAMETOOLONG: "File name too long",
  ENOENT: "No such file or directory",
  ENOTDIR: "Not a directory",
};

/** What went wrong, in GNU's words where there are some. */
export function reason(err: unknown): string {
  const { code, message } = err as NodeJS.ErrnoException;
  return REASONS[code ?? ""] ?? message;
}

/** As many links as the Linux kernel follows before it calls it a loop. */
const MAX_LINKS = 40;

/** Refuse what exists and is not a directory. What is missing is let be. */
function assertNotAFile(file: string): void {
  let isDirectory: boolean;
  try {
    isDirectory = fs.statSync(file).isDirectory();
  } catch (err: unknown) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") return;
    throw err;
  }
  if (!isDirectory) {
    throw Object.assign(new Error(`not a directory: '${file}'`), { code: "ENOTDIR" });
  }
}

/**
 * Resolve an absolute path of which only the LAST name may be missing, as GNU
 * `realpath` does when given neither `-e` nor `-m`.
 *
 *     d/missing, d/missing/     d resolved, then "missing"
 *     missing/x, missing/.      an error: a name in the middle is missing
 *     d/file/x, d/file/         an error: a file is not a directory
 *     dangling -> d/new         the link is followed, and "new" may be missing
 *
 * libc resolves everything but the last name, so each link before a `..` is
 * followed first, as the kernel does (#24031).
 *
 * @param absolute  An absolute path, NOT normalised.
 * @throws          As libc would, or if the answer is not UTF-8.
 */
export function resolveAllButLast(absolute: string): string {
  let file = absolute;
  for (let links = 0; links <= MAX_LINKS; links++) {
    try {
      return faithfulName(fs.realpathSync.native(file));
    } catch (err: unknown) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err;
    }
    // Cut at the last slash that has a name after it. The slash stays with the
    // parent, so that libc insists the parent is a directory.
    const named = file.replace(/\/+$/, "");
    const cut = named.lastIndexOf("/") + 1;
    const parent = faithfulName(fs.realpathSync.native(named.slice(0, cut)));
    const next = joinPath(parent, named.slice(cut));
    let target: string;
    try {
      target = fs.readlinkSync(next);
    } catch (err: unknown) {
      if ((err as NodeJS.ErrnoException).code === "ENOENT") return next;
      throw err;
    }
    // A link to something missing: the same question about its target.
    file = joinPath(parent, faithfulName(target));
  }
  // libc reports a loop itself; this is for links changed under our feet.
  throw Object.assign(new Error(`too many levels of symbolic links: '${absolute}'`), { code: "ELOOP" });
}

/**
 * Resolve an absolute path of which some part may not exist yet.
 *
 * libc's `realpath` (`fs.realpathSync.native`) answers only for paths that
 * exist. For the rest this does what GNU `realpath -m` does: it walks the
 * path one name at a time, keeping `done` fully resolved.
 *
 *     name              what happens to `done`
 *     ----------------  -----------------------------------------------------
 *     "" or "."         nothing
 *     ".."              drop the last name
 *     exists            append, and let libc follow any links
 *     dangling link     walk the link's target in its place
 *     missing           append as it is
 *
 * So the longest existing prefix is resolved physically, and ".." is textual
 * only across the missing part, where there is no link for it to disagree
 * with. Once ".." has climbed back to something that exists, the walk is
 * physical again (`nope/../l/..` still follows `l`).
 *
 * `lenient` is `realpath -m`: nothing is an error, so a file used as a
 * directory or a looping link is just appended. `strict` is for a tool about
 * to write there, as `tar -C` is: only "does not exist" is forgiven, at every
 * step; `.`, `..` or a trailing slash after something that is not a directory
 * is refused; and a link leading nowhere is refused, not followed.
 *
 * @param absolute  An absolute path, NOT normalised.
 * @throws          If the answer, or a link on the way, is not UTF-8.
 */
export function resolveAllowingMissing(absolute: string, mode: "lenient" | "strict"): string {
  try {
    return faithfulName(fs.realpathSync.native(absolute));
  } catch (err: unknown) {
    const code = (err as NodeJS.ErrnoException).code;
    // `code` is unset for our own refusal of a lossy name: always rethrow it.
    if (code === undefined || (mode === "strict" && code !== "ENOENT")) throw err;
  }

  const { root } = path.parse(absolute);
  const names = absolute.slice(root.length).split("/");
  let done = root;
  let links = 0;

  while (names.length > 0) {
    const name = names.shift() as string;
    // The kernel allows "", "." and ".." only after a directory.
    if (mode === "strict" && (name === "" || name === "." || name === "..")) {
      assertNotAFile(done);
    }
    if (name === "" || name === ".") continue;
    if (name === "..") {
      done = path.dirname(done); // `done` holds no links: textual is physical.
      continue;
    }
    const next = joinPath(done, name);
    try {
      done = faithfulName(fs.realpathSync.native(next));
      continue;
    } catch (err: unknown) {
      const { code } = err as NodeJS.ErrnoException;
      if (code === undefined || (mode === "strict" && code !== "ENOENT")) throw err;
    }
    let target: string;
    try {
      target = fs.readlinkSync(next);
    } catch {
      done = next; // Not a link (or nothing there at all).
      continue;
    }
    if (mode === "strict") {
      throw new Error(`cannot follow the symbolic link '${next}'`);
    }
    if (++links > MAX_LINKS) {
      done = next;
      continue;
    }
    faithfulName(target);
    if (path.isAbsolute(target)) done = path.parse(target).root;
    names.unshift(...target.split("/"));
  }
  return done;
}
