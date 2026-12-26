/**
 * safe-fs -- the only view of a filesystem that the file-changing tools get.
 *
 * === Why not just call `fs`? ===
 *
 * A path such as "out/a/b" is looked up afresh, one segment at a time, on
 * every call. Between "is b a link?" and "write b" another process may swap
 * `a` for a link to /etc, and the write lands there. That gap is CWE-367
 * (time of check to time of use), and it is how CWE-59 (link following)
 * survives a check that looks correct.
 *
 * The cure is to hold on to things instead of naming them twice:
 *
 *     Dir     an open directory; names are looked up *inside it*
 *     Pinned  one object, held so that "inspect" and "change" mean the same one
 *     File    an open file
 *
 * A name passed to a `Dir` is a single component, so it cannot climb out
 * (CWE-22). The cores of cp, mv, chmod, chown and split receive a `SafeFs`
 * and nothing else; `node-safe-fs.ts` is the one module that implements it
 * with the host's filesystem, and tests can wrap or replace it.
 *
 * This is a hand-written bridge, to be generated from capability contracts.
 *
 * @module safe-fs
 */

export type Kind = "file" | "dir" | "symlink" | "other";

/** What `stat` knows. `dev` and `ino` together name one file on the machine. */
export interface Info {
  readonly kind: Kind;
  readonly dev: bigint;
  readonly ino: bigint;
  readonly mode: number;
  readonly uid: number;
  readonly gid: number;
  readonly mtimeNs: bigint;
  readonly atimeNs: bigint;
  readonly size: bigint;
}

/** An open regular file. */
export interface File {
  info(): Info;
  /** Read up to `buffer.length` bytes; 0 means end of file. */
  read(buffer: Uint8Array): number;
  write(data: Uint8Array): void;
  truncate(): void;
  chmod(mode: number): void;
  chown(uid: number, gid: number): void;
  setTimes(atimeNs: bigint, mtimeNs: bigint): void;
  close(): void;
}

/** One object in the filesystem, held: it cannot be swapped underneath. */
export interface Pinned {
  info(): Info;
  chmod(mode: number): void;
  chown(uid: number, gid: number): void;
  setTimes(atimeNs: bigint, mtimeNs: bigint): void;
  /** Open this object as a directory. */
  openDir(): Dir;
  close(): void;
}

/** An open directory. Every `name` is one component inside it. */
export interface Dir {
  info(): Info;
  /** The real parent of this directory, however it was reached. */
  parent(): Dir;
  list(): string[];
  /** The entry itself, never what it points to. "." is this directory. */
  lstat(name: string): Info | null;
  /** The entry, following it if it is a link. */
  stat(name: string): Info | null;
  pin(name: string, follow: boolean): Pinned;
  openDir(name: string): Dir;
  /** Open for reading. A link is followed only if `follow` says so. */
  openRead(name: string, follow: boolean): File;
  /**
   * Open for writing *without truncating*, never through a link. `created`
   * says whether this call made the file (with mode 0600). With `exclusive`,
   * a name that is already taken is an error.
   */
  openWrite(name: string, exclusive?: boolean): { file: File; created: boolean };
  mkdir(name: string, mode: number): void;
  /** The link's text as bytes: it need not be UTF-8. */
  readlink(name: string): Uint8Array;
  symlink(target: Uint8Array | string, name: string): void;
  chownLink(name: string, uid: number, gid: number): void;
  /** Hard link `name` to `to/toName`; fails if `toName` exists. */
  link(name: string, to: Dir, toName: string): void;
  rename(name: string, to: Dir, toName: string): void;
  unlink(name: string): void;
  rmdir(name: string): void;
  close(): void;
}

/** The capability itself: open a directory the user named. */
export interface SafeFs {
  /** The effective user, who owns whatever we create. */
  readonly euid: number;
  openDir(path: string): Dir;
}

/** Does this error carry this errno code? */
export function hasCode(err: unknown, ...codes: string[]): boolean {
  const code = (err as { code?: unknown } | null)?.code;
  return typeof code === "string" && codes.includes(code);
}

/** Do two results of `stat` describe one and the same file? */
export function sameFile(a: Info | null, b: Info | null): boolean {
  return a !== null && b !== null && a.dev === b.dev && a.ino === b.ino;
}

/**
 * What an entry leads to, following links; null if that cannot be said (a
 * dangling link, a loop). Used only to *refuse*: moving or copying the link
 * `l -> f` over `f` would replace the data with a link to itself.
 */
export function referent(dir: Dir, name: string): Info | null {
  try {
    return dir.stat(name);
  } catch {
    return null;
  }
}

/** A key for remembering a file in a Set. */
export function identity(info: Info): string {
  return `${info.dev}:${info.ino}`;
}

/** An operand, cut into the directory to open and the name to use inside it. */
export interface Operand {
  readonly parent: string;
  /** "." when the operand means the directory `parent` itself. */
  readonly name: string;
  /** A trailing "/" says the operand must be a directory. */
  readonly mustBeDir: boolean;
}

/**
 * Cut an operand at its last "/".
 *
 * No "normalising": "link/../x" is *not* "x" when `link` is a link, so the
 * parent is handed to the kernel exactly as written.
 *
 *     "a"      -> { parent: ".",    name: "a" }
 *     "d/a/"   -> { parent: "d",    name: "a", mustBeDir: true }
 *     "src/."  -> { parent: "src/.", name: "." }
 *     "/"      -> { parent: "/",    name: "." }
 */
export function splitOperand(path: string): Operand {
  if (path === "") throw new Error("empty file name");
  const trimmed = path.replace(/\/+$/, "");
  const mustBeDir = trimmed.length !== path.length;
  if (trimmed === "") return { parent: "/", name: ".", mustBeDir };
  const slash = trimmed.lastIndexOf("/");
  const name = trimmed.slice(slash + 1);
  if (name === "." || name === "..") return { parent: trimmed, name: ".", mustBeDir };
  const parent = slash < 0 ? "." : slash === 0 ? "/" : trimmed.slice(0, slash);
  return { parent, name, mustBeDir };
}

/** Run `body` with a resource and close it whatever happens. */
export function using<R extends { close(): void }, T>(resource: R, body: (r: R) => T): T {
  try {
    return body(resource);
  } finally {
    resource.close();
  }
}

/** Is `ancestor` the directory `dir`, or any directory above it? */
export function isWithin(dir: Dir, ancestor: Info): boolean {
  if (sameFile(dir.info(), ancestor)) return true;
  let below = dir.info();
  let current = dir.parent();
  try {
    // The root is its own parent; that is where the climb ends.
    while (!sameFile(current.info(), below)) {
      if (sameFile(current.info(), ancestor)) return true;
      below = current.info();
      const next = current.parent();
      current.close();
      current = next;
    }
    return false;
  } finally {
    current.close();
  }
}
