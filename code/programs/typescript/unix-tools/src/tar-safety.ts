/**
 * tar-safety -- deciding what an archive is allowed to do to your disk.
 *
 * === Why this exists ===
 *
 * A tar archive is a list of (name, contents) pairs, and whoever built the
 * archive chose every name. If the extractor simply glues the name onto the
 * output directory, the archive decides where on your disk it writes:
 *
 *     output directory   /home/me/downloads/pkg
 *     entry name         ../../.bashrc
 *     joined             /home/me/.bashrc          <- not what you asked for
 *
 * That is CWE-22, path traversal. There is a second, sneakier form: the name
 * is innocent, but a *symbolic link* on the way to it points elsewhere:
 *
 *     pkg/cache -> /etc            (already on disk)
 *     entry name    cache/passwd   -> writes /etc/passwd
 *
 * That is CWE-59, link following.
 *
 * === The rules ===
 *
 *     Entry name / situation             Verdict   Why
 *     ---------------------------------  --------  ----------------------------
 *     docs/a.txt, ./a, a//b              accept    plain relative path
 *     ..hidden, a..b                     accept    ".." only matters as a whole
 *                                                  segment
 *     ../x, a/../../x, a/../b            refuse    ".." segment
 *     ".. " or ".. ./x"                  refuse    Windows trims it to ".."
 *     /etc/passwd                        refuse    absolute
 *     ..\x, \\host\share                 refuse    backslash (Windows separator)
 *     C:\x, C:x                          refuse    drive letter
 *     a<NUL>b                            refuse    NUL ends a C string early
 *     hard link or symbolic link entry   refuse    see below
 *     device, FIFO, GNU L/K/S, PAX x/g,  refuse    only files and directories
 *       any other type                              are understood
 *     path crosses an existing symlink   refuse    would be followed
 *
 * Link entries are refused outright, even ones whose target looks harmless.
 * Judging a link target safely means reasoning about chains of links and about
 * entries that have not been extracted yet; refusing is small and certain, and
 * this tool never creates links itself.
 *
 * The type check is an allow list: "0" (or NUL) and "7" are files, "5" is a
 * directory, and everything else is refused. That includes the GNU and PAX
 * headers that rename or re-describe the *next* entry: reading them as files
 * would extract something other than what the archive says.
 *
 * Nothing here touches the disk. The one question that needs the disk -- "is
 * this path a symbolic link?" -- arrives through the {@link PathInspector}
 * interface, so the caller decides how it is answered and tests can fake it.
 */

import * as path from "node:path";
import { quoteaf } from "./quote.js";

/** The only thing these checks need to know about the filesystem. */
export interface PathInspector {
  /** What is at this path, *without* following a final symbolic link. */
  kindOf(filePath: string): "symlink" | "other" | "missing";
}

/** Regular file (two spellings), directory, and contiguous file. */
const ALLOWED_TYPES = new Set(["0", "\0", "5", "7"]);

/** Tar type flags for hard links and symbolic links. */
const LINK_TYPES = new Set(["1", "2"]);

/** Build the error for a refused entry. The name is quoted so that control
 * characters in a hostile name cannot disturb the terminal. */
function refuse(reason: string, name: string): Error {
  return new Error(`refusing ${reason}: ${quoteaf(name)}`);
}

/** A ustar header gives a name, and a link target, 100 bytes each. */
const NAME_FIELD_BYTES = 100;

/**
 * Check that a name can be written into a header exactly as it is.
 *
 * A header field is a fixed 100 bytes, and this tool reads and writes it as
 * ASCII. Cutting a long name short, or dropping the high bits of "é", would
 * archive the file under a *different* name -- possibly one another file
 * already has. So both are errors. (NUL ends the field early.)
 *
 * @param value  An entry name or a link target.
 * @param what   What it is, for the message.
 */
export function assertFitsHeader(value: string, what: string): void {
  if (/[^\x01-\x7f]/.test(value)) throw refuse(`a non-ASCII or NUL character in ${what}`, value);
  if (value.length > NAME_FIELD_BYTES) {
    throw refuse(`${what} longer than ${NAME_FIELD_BYTES} bytes`, value);
  }
}

/**
 * Check an entry name as text, before it is ever turned into a path.
 *
 * The same rules apply on every operating system, so an archive is either
 * acceptable everywhere or nowhere.
 */
export function assertSafeName(name: string): void {
  if (name === "") throw refuse("an empty entry name", name);
  if (name.includes("\0")) throw refuse("a NUL byte in an entry name", name);
  if (name.includes("\\")) throw refuse("a backslash in an entry name", name);
  if (name.startsWith("/")) throw refuse("an absolute entry name", name);

  for (const segment of name.split("/")) {
    if (/^[A-Za-z]:/.test(segment)) throw refuse("a drive letter in an entry name", name);
    if (/^\.\.[. ]*$/.test(segment)) throw refuse("a '..' segment in an entry name", name);
  }
}

/** Refuse everything that is not a regular file or a directory. */
export function assertAllowedType(typeflag: string, name: string): void {
  if (LINK_TYPES.has(typeflag)) {
    throw refuse("a link entry (hard and symbolic links are not extracted)", name);
  }
  if (!ALLOWED_TYPES.has(typeflag)) {
    throw refuse(`an entry of unsupported type ${quoteaf(typeflag)}`, name);
  }
}

/**
 * Turn a checked name into the path to write, and confirm the result really is
 * inside `root`. This repeats what {@link assertSafeName} already guarantees,
 * on purpose: two independent checks must both be wrong before anything leaks.
 *
 * @param root  Absolute output directory with its own links already resolved.
 * @param name  Entry name.
 * @param isDirectory  Only a directory entry may name `root` itself ("./").
 */
export function resolveInside(root: string, name: string, isDirectory: boolean): string {
  const target = path.resolve(root, name);
  if (target === root) {
    if (isDirectory) return target;
    throw refuse("an entry that names the output directory itself", name);
  }
  const prefix = root.endsWith(path.sep) ? root : root + path.sep;
  if (!target.startsWith(prefix)) throw refuse("an entry outside the output directory", name);
  return target;
}

/**
 * Walk from `root` down to `target` one component at a time and refuse if any
 * existing component -- including the last -- is a symbolic link.
 *
 *     root/a          directory   keep going
 *     root/a/b        missing     stop: nothing below it can be a link
 *
 * `root` itself is not inspected: the user chose it, and may well have chosen
 * a link.
 */
export function assertNoSymlink(
  root: string,
  target: string,
  inspector: PathInspector,
  name: string
): void {
  let current = root;
  for (const part of path.relative(root, target).split(path.sep)) {
    if (part === "") continue;
    current = path.join(current, part);
    const kind = inspector.kindOf(current);
    if (kind === "symlink") throw refuse("to follow a symbolic link", name);
    if (kind === "missing") return;
  }
}
