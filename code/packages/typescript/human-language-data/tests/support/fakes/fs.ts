/**
 * An in-memory filesystem behind the ports of HLD01 section 4.3, with scripted
 * faults. It never touches the real disk.
 *
 * The tree is ordinary nodes: a directory maps names to nodes, a file holds
 * bytes, a symlink holds the text of its target. Paths are absolute and use
 * `/`.
 *
 * ```text
 *   "/"  dir
 *    +-- "c"  dir
 *         +-- "a.txt"  file
 *         +-- "link"   symlink -> "/outside"
 * ```
 *
 * One tree, several **views**: `readFs()` has no writing method and `writeFs()`
 * has no reading method, so a test can hand a core exactly the authority its
 * signature asks for and nothing more.
 *
 * Faults come from two places, both injected by the test:
 * `fail(...)` makes a matching operation throw, and `before(...)` runs a
 * callback just before an operation, which is how a link gets planted between a
 * check and the write (CWE-367).
 */
import type {
  AsyncReadFs,
  Entry,
  FsErrorKind,
  FsFailure,
  ReadFs,
  RenameFs,
  Stat,
  TempDirFs,
  TreeRemoveFs,
  WriteFs,
} from "../../../src/ports.js";

type Node =
  | { kind: "file"; bytes: Uint8Array; mtimeMs: number }
  | { kind: "dir"; entries: Map<string, Node>; mtimeMs: number }
  | { kind: "symlink"; target: string; mtimeMs: number }
  | { kind: "other"; mtimeMs: number };

type Dir = Extract<Node, { kind: "dir" }>;

export type FsOp =
  | "readText" | "readBytes" | "lstat" | "stat" | "list" | "realPath"
  | "writeText" | "makeDir" | "removeFile" | "rename" | "removeTree" | "makeTempDir";

const CODES: Record<FsErrorKind, string> = {
  NotFound: "ENOENT",
  NotDirectory: "ENOTDIR",
  PermissionDenied: "EACCES",
  Busy: "EBUSY",
  AlreadyExists: "EEXIST",
  NotEmpty: "ENOTEMPTY",
  TooManyLinks: "ELOOP",
  Io: "EIO",
};

export function fsFailure(kind: FsErrorKind, path: string, code = CODES[kind]): FsFailure {
  return Object.assign(new Error(`${code}: fake filesystem, '${path}'`), { kind, code });
}

/** How many links one lookup may follow before giving up, as a kernel does. */
const LINK_LIMIT = 40;

export interface MemoryFs {
  // -- arranging the tree (test side, never given to a core) ----------------
  addDir(path: string): void;
  addFile(path: string, content: string | Uint8Array, mtimeMs?: number): void;
  addSymlink(path: string, target: string): void;
  addOther(path: string): void;
  /** Every node under `path` as `path -> description`, for "byte-identical". */
  snapshot(path?: string): Record<string, string>;
  // -- faults ---------------------------------------------------------------
  /** Throw `kind` when `op` is called, on `path` if given, `times` times. */
  fail(op: FsOp, kind: FsErrorKind, options?: { path?: string; times?: number }): void;
  /** Run `hook` once, just before the next `op` (on `path` if given). */
  before(op: FsOp, hook: () => void, path?: string): void;
  /** Every operation a view performed, in order. */
  readonly calls: readonly { op: FsOp; path: string }[];
  // -- the ports --------------------------------------------------------------
  readFs(): ReadFs;
  asyncReadFs(): AsyncReadFs;
  writeFs(): WriteFs;
  renameFs(): RenameFs;
  treeRemoveFs(): TreeRemoveFs;
  tempDirFs(): TempDirFs;
}

export function memoryFs(options: { nowMs?: () => number } = {}): MemoryFs {
  const nowMs = options.nowMs ?? (() => 0);
  const root: Dir = { kind: "dir", entries: new Map(), mtimeMs: 0 };
  const calls: { op: FsOp; path: string }[] = [];
  const faults: { op: FsOp; kind: FsErrorKind; path: string | undefined; times: number }[] = [];
  const hooks: { op: FsOp; hook: () => void; path: string | undefined }[] = [];

  function segments(path: string): string[] {
    // A fake has no working directory, so a relative path is a test mistake.
    if (!path.startsWith("/")) throw new Error(`fake filesystem: not absolute: '${path}'`);
    return path.split("/").filter((s) => s !== "" && s !== ".");
  }

  /**
   * Walk `path` the way POSIX does: links are expanded as they are met, so `..`
   * after a link means the parent of the link's *target*. Returns the real
   * path of the parent directory, the final name, and the node if present.
   */
  function locate(
    path: string,
    followFinal: boolean,
  ): { parent: Dir; name: string; node: Node | undefined; real: string } {
    const todo = segments(path);
    const stack: { name: string; dir: Dir }[] = [];
    let links = 0;
    const top = (): Dir => stack.at(-1)?.dir ?? root;
    const realOf = (name: string): string =>
      "/" + [...stack.map((s) => s.name), name].filter((s) => s !== "").join("/");
    while (todo.length > 0) {
      const name = todo.shift() as string;
      if (name === "..") {
        stack.pop();
        continue;
      }
      const node = top().entries.get(name);
      const last = todo.length === 0;
      if (node?.kind === "symlink" && (!last || followFinal)) {
        if (++links > LINK_LIMIT) throw fsFailure("TooManyLinks", path);
        if (node.target.startsWith("/")) stack.length = 0;
        todo.unshift(...node.target.split("/").filter((s) => s !== "" && s !== "."));
        continue;
      }
      if (last) return { parent: top(), name, node, real: realOf(name) };
      if (node === undefined) throw fsFailure("NotFound", path);
      if (node.kind !== "dir") throw fsFailure("NotDirectory", path);
      stack.push({ name, dir: node });
    }
    // The path named a directory we are standing in ("/", "a/..").
    const here = stack.pop();
    if (here === undefined) return { parent: root, name: "", node: root, real: "/" };
    return { parent: top(), name: here.name, node: here.dir, real: realOf(here.name) };
  }

  function existing(path: string, followFinal: boolean): Node {
    const { node } = locate(path, followFinal);
    if (node === undefined) throw fsFailure("NotFound", path);
    return node;
  }

  /** Record the call, then run the hook and any scripted fault. */
  function enter(op: FsOp, path: string): void {
    calls.push({ op, path });
    const matches = (f: { op: FsOp; path: string | undefined }): boolean =>
      f.op === op && (f.path === undefined || f.path === path);
    const hookIndex = hooks.findIndex(matches);
    if (hookIndex >= 0) hooks.splice(hookIndex, 1)[0]?.hook();
    const fault = faults.find((f) => matches(f) && f.times > 0);
    if (fault !== undefined) {
      fault.times -= 1;
      throw fsFailure(fault.kind, path);
    }
  }

  function makeDirs(path: string): void {
    let prefix = "";
    for (const name of segments(path)) {
      prefix += `/${name}`;
      const { parent, name: last, node } = locate(prefix, true);
      if (node === undefined) {
        parent.entries.set(last, { kind: "dir", entries: new Map(), mtimeMs: nowMs() });
      } else if (node.kind !== "dir") {
        throw fsFailure("NotDirectory", path);
      }
    }
  }

  function put(path: string, node: Node): void {
    makeDirs(path.slice(0, path.lastIndexOf("/")) || "/");
    const { parent, name } = locate(path, false);
    parent.entries.set(name, node);
  }

  function readBytesNow(path: string): Uint8Array {
    const node = existing(path, true);
    if (node.kind === "dir") throw fsFailure("Io", path, "EISDIR");
    if (node.kind !== "file") throw fsFailure("Io", path);
    return node.bytes.slice();
  }

  function statOf(node: Node): Stat {
    const size =
      node.kind === "file" ? node.bytes.length : node.kind === "symlink" ? node.target.length : 0;
    return { kind: node.kind, size, mtimeMs: node.mtimeMs };
  }

  const decode = (bytes: Uint8Array): string => new TextDecoder().decode(bytes);
  const encode = (text: string): Uint8Array => new TextEncoder().encode(text);

  function walk(node: Node, path: string, into: Record<string, string>): void {
    into[path] =
      node.kind === "file" ? `file ${[...node.bytes].join(",")}`
      : node.kind === "symlink" ? `symlink ${node.target}`
      : node.kind;
    if (node.kind !== "dir") return;
    for (const [name, child] of [...node.entries].sort(([a], [b]) => (a < b ? -1 : 1))) {
      walk(child, `${path === "/" ? "" : path}/${name}`, into);
    }
  }

  let tempCount = 0;

  return {
    calls,
    addDir: (path) => makeDirs(path),
    addFile: (path, content, mtimeMs = nowMs()) =>
      put(path, {
        kind: "file",
        bytes: typeof content === "string" ? encode(content) : content.slice(),
        mtimeMs,
      }),
    addSymlink: (path, target) => put(path, { kind: "symlink", target, mtimeMs: nowMs() }),
    addOther: (path) => put(path, { kind: "other", mtimeMs: nowMs() }),
    snapshot(path = "/") {
      const into: Record<string, string> = {};
      walk(existing(path, false), path, into);
      return into;
    },
    fail(op, kind, { path, times = 1 } = {}) {
      faults.push({ op, kind, path, times });
    },
    before(op, hook, path) {
      hooks.push({ op, hook, path });
    },

    readFs: () => ({
      readText(path) {
        enter("readText", path);
        return decode(readBytesNow(path));
      },
      readBytes(path) {
        enter("readBytes", path);
        return readBytesNow(path);
      },
      lstat(path) {
        enter("lstat", path);
        return statOf(existing(path, false));
      },
      stat(path) {
        enter("stat", path);
        return statOf(existing(path, true));
      },
      list(path): Entry[] {
        enter("list", path);
        const node = existing(path, true);
        if (node.kind !== "dir") throw fsFailure("NotDirectory", path);
        return [...node.entries]
          .map(([name, child]) => ({ name, kind: child.kind }))
          .sort((a, b) => (a.name < b.name ? -1 : 1));
      },
      realPath(path) {
        enter("realPath", path);
        const found = locate(path, true);
        if (found.node === undefined) throw fsFailure("NotFound", path);
        return found.real;
      },
    }),

    asyncReadFs: () => ({
      async readText(path) {
        enter("readText", path);
        return decode(readBytesNow(path));
      },
    }),

    writeFs: () => ({
      writeText(path, text, writeOptions) {
        enter("writeText", path);
        // Exclusive create does not follow a final link: anything there,
        // even a dangling link, makes it fail closed.
        const found = locate(path, !(writeOptions?.exclusive ?? false));
        if (writeOptions?.exclusive && found.node !== undefined) {
          throw fsFailure("AlreadyExists", path);
        }
        if (found.node?.kind === "dir") throw fsFailure("Io", path, "EISDIR");
        found.parent.entries.set(found.name, { kind: "file", bytes: encode(text), mtimeMs: nowMs() });
      },
      makeDir(path, dirOptions) {
        enter("makeDir", path);
        if (dirOptions?.recursive) return makeDirs(path);
        const found = locate(path, false);
        if (found.node !== undefined) throw fsFailure("AlreadyExists", path);
        found.parent.entries.set(found.name, { kind: "dir", entries: new Map(), mtimeMs: nowMs() });
      },
      removeFile(path) {
        enter("removeFile", path);
        // Removing a link removes the link, never what it points at.
        const found = locate(path, false);
        if (found.node === undefined) throw fsFailure("NotFound", path);
        if (found.node.kind === "dir") throw fsFailure("Io", path, "EISDIR");
        found.parent.entries.delete(found.name);
      },
    }),

    renameFs: () => ({
      rename(from, to) {
        enter("rename", from);
        const source = locate(from, false);
        if (source.node === undefined) throw fsFailure("NotFound", from);
        const target = locate(to, false);
        if (source.real === target.real) return;
        if (target.real.startsWith(`${source.real}/`)) throw fsFailure("Io", to, "EINVAL");
        if (target.node?.kind === "dir") {
          if (source.node.kind !== "dir") throw fsFailure("Io", to, "EISDIR");
          if (target.node.entries.size > 0) throw fsFailure("NotEmpty", to);
        } else if (target.node !== undefined && source.node.kind === "dir") {
          throw fsFailure("NotDirectory", to);
        }
        source.parent.entries.delete(source.name);
        target.parent.entries.set(target.name, source.node);
      },
    }),

    treeRemoveFs: () => ({
      removeTree(path) {
        enter("removeTree", path);
        const found = locate(path, false);
        if (found.node === undefined) throw fsFailure("NotFound", path);
        found.parent.entries.delete(found.name);
      },
    }),

    tempDirFs: () => ({
      makeTempDir(prefix) {
        enter("makeTempDir", prefix);
        for (;;) {
          const path = `${prefix}${tempCount++}`;
          const found = locate(path, false);
          if (found.node !== undefined) continue;
          found.parent.entries.set(found.name, { kind: "dir", entries: new Map(), mtimeMs: nowMs() });
          return path;
        }
      },
    }),
  };
}
