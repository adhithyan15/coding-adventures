/**
 * node-safe-fs -- `SafeFs` on Linux. The one file here that imports `fs` for
 * the tools that change files.
 *
 * === Holding a directory without openat(2) ===
 *
 * Node has no `openat`, but Linux offers the same thing as a path:
 *
 *     fd = open("out", O_PATH | O_DIRECTORY)
 *     "/proc/self/fd/<fd>/a"      the entry `a` of *that* directory,
 *                                 wherever "out" points by now
 *
 * `O_PATH` opens a handle that only names an object: it needs no read
 * permission (so `chmod u+r` works on a mode-000 file), and with
 * `O_NOFOLLOW` it can name a symbolic link itself. Changing
 * "/proc/self/fd/<fd>" changes exactly the object held.
 *
 * Where there is no /proc there is no safe version of these operations, so
 * the adapter refuses to be built.
 *
 * @module node-safe-fs
 */

import * as fs from "node:fs";
import type { Dir, File, Info, Kind, Pinned, SafeFs } from "./safe-fs.js";
import { isLossy, lossyNameMessage } from "./unix-parser.js";

/** Linux `O_PATH`; the same value on x86, arm and arm64. Node omits it. */
const O_PATH = 0o10000000;

const { O_RDONLY, O_WRONLY, O_CREAT, O_EXCL, O_NOFOLLOW, O_DIRECTORY, O_NONBLOCK } = fs.constants;

function kindOf(stat: fs.BigIntStats): Kind {
  if (stat.isFile()) return "file";
  if (stat.isDirectory()) return "dir";
  if (stat.isSymbolicLink()) return "symlink";
  return "other";
}

function toInfo(stat: fs.BigIntStats): Info {
  return {
    kind: kindOf(stat),
    dev: stat.dev,
    ino: stat.ino,
    mode: Number(stat.mode) & 0o7777,
    uid: Number(stat.uid),
    gid: Number(stat.gid),
    mtimeNs: stat.mtimeNs,
    atimeNs: stat.atimeNs,
    size: stat.size,
  };
}

const fdPath = (fd: number): string => `/proc/self/fd/${fd}`;
const infoOfFd = (fd: number): Info => toInfo(fs.fstatSync(fd, { bigint: true }));

/**
 * Node decodes file names and arguments as UTF-8, putting U+FFFD where the
 * bytes are not. Encoding that again names a *different* file, so any name
 * carrying it is refused.
 */
function faithful(name: string): string {
  if (isLossy(name)) throw new Error(lossyNameMessage(name));
  return name;
}

/** A `Dir` name must stay inside its directory (CWE-22). */
function component(name: string): string {
  if (name === "" || name === ".." || name.includes("/") || name.includes("\0")) {
    throw new Error(`invalid file name: ${JSON.stringify(name)}`);
  }
  return faithful(name);
}

/**
 * Errors from a /proc path would name "/proc/self/fd/7/x", which tells the
 * user nothing. Keep the code, say the entry name.
 */
function named<T>(name: string, body: () => T): T {
  try {
    return body();
  } catch (err) {
    const { code, message } = err as NodeJS.ErrnoException;
    // Drop the code in front, and the system call and paths behind.
    const reason = message.replace(/^[A-Z0-9]+: /, "").replace(/, [a-z]+( '[\s\S]*)?$/, "");
    throw Object.assign(new Error(`'${name}': ${reason}`), { code });
  }
}

function fileFrom(fd: number): File {
  return {
    info: () => infoOfFd(fd),
    read: (buffer) => fs.readSync(fd, buffer),
    write(data) {
      for (let done = 0; done < data.length; ) done += fs.writeSync(fd, data, done);
    },
    truncate: () => fs.ftruncateSync(fd, 0),
    chmod: (mode) => fs.fchmodSync(fd, mode),
    chown: (uid, gid) => fs.fchownSync(fd, uid, gid),
    setTimes: (atimeNs, mtimeNs) => fs.futimesSync(fd, Number(atimeNs) / 1e9, Number(mtimeNs) / 1e9),
    close: () => fs.closeSync(fd),
  };
}

function pinnedFrom(fd: number, name: string, open: Open): Pinned {
  return {
    info: () => infoOfFd(fd),
    chmod: (mode) => named(name, () => fs.chmodSync(fdPath(fd), mode)),
    // For a held link, /proc resolves to the link itself and goes no further.
    chown: (uid, gid) => named(name, () => fs.chownSync(fdPath(fd), uid, gid)),
    setTimes: (atimeNs, mtimeNs) =>
      named(name, () => fs.utimesSync(fdPath(fd), Number(atimeNs) / 1e9, Number(mtimeNs) / 1e9)),
    openDir: () =>
      named(name, () => dirFrom(fs.openSync(`${fdPath(fd)}/.`, O_PATH | O_DIRECTORY), open)),
    close: () => fs.closeSync(fd),
  };
}

/** The descriptor behind each Dir we made, for two-directory operations. */
const descriptors = new WeakMap<Dir, number>();

function dirFrom(fd: number, open: Open): Dir {
  const at = (name: string): string => `${fdPath(fd)}/${component(name)}`;
  const entry = (name: string): string => (name === "." ? `${fdPath(fd)}/.` : at(name));
  const other = (dir: Dir): number => {
    const found = descriptors.get(dir);
    if (found === undefined) throw new Error("directory from another filesystem");
    return found;
  };
  const statOf = (name: string, follow: boolean): Info | null => {
    try {
      const stat = named(name, () =>
        (follow ? fs.statSync : fs.lstatSync)(entry(name), { bigint: true }),
      );
      return toInfo(stat);
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code === "ENOENT") return null;
      throw err;
    }
  };

  const dir: Dir = {
    info: () => infoOfFd(fd),
    parent: () =>
      named("..", () => dirFrom(fs.openSync(`${fdPath(fd)}/..`, O_PATH | O_DIRECTORY), open)),
    list: () => named(".", () => fs.readdirSync(`${fdPath(fd)}/.`)),
    lstat: (name) => statOf(name, false),
    stat: (name) => statOf(name, true),
    pin: (name, follow) =>
      named(name, () =>
        pinnedFrom(fs.openSync(entry(name), O_PATH | (follow ? 0 : O_NOFOLLOW)), name, open),
      ),
    openDir: (name) =>
      named(name, () => dirFrom(fs.openSync(at(name), O_PATH | O_DIRECTORY | O_NOFOLLOW), open)),
    openRead(name, follow) {
      // O_NONBLOCK: opening a FIFO must not hang before we can refuse it.
      const flags = O_RDONLY | O_NONBLOCK | (follow ? 0 : O_NOFOLLOW);
      return named(name, () => fileFrom(fs.openSync(at(name), flags)));
    },
    openWrite(name, exclusive = false) {
      return named(name, () => {
        const flags = O_WRONLY | O_NOFOLLOW | O_NONBLOCK;
        try {
          return { file: fileFrom(open(at(name), flags | O_CREAT | O_EXCL, 0o600)), created: true };
        } catch (err) {
          if (exclusive || (err as NodeJS.ErrnoException).code !== "EEXIST") throw err;
          // Still O_CREAT: without it the kernel skips `protected_regular`,
          // which stops us writing into another user's file in /tmp.
          return { file: fileFrom(open(at(name), flags | O_CREAT, 0o600)), created: false };
        }
      });
    },
    mkdir: (name, mode) => named(name, () => fs.mkdirSync(at(name), mode)),
    readlink: (name) => named(name, () => fs.readlinkSync(at(name), "buffer")),
    symlink: (target, name) =>
      named(name, () =>
        fs.symlinkSync(typeof target === "string" ? target : Buffer.from(target), at(name)),
      ),
    chownLink: (name, uid, gid) => named(name, () => fs.lchownSync(at(name), uid, gid)),
    link: (name, to, toName) =>
      named(toName, () => fs.linkSync(at(name), `${fdPath(other(to))}/${component(toName)}`)),
    rename: (name, to, toName) =>
      named(toName, () => fs.renameSync(at(name), `${fdPath(other(to))}/${component(toName)}`)),
    unlink: (name) => named(name, () => fs.unlinkSync(at(name))),
    rmdir: (name) => named(name, () => fs.rmdirSync(at(name))),
    close: () => fs.closeSync(fd),
  };
  descriptors.set(dir, fd);
  return Object.freeze(dir);
}

/** The host calls a test may stand in for. */
export interface Host {
  openSync?: Open;
  statSync?: (path: string, options: { bigint: true }) => { dev: bigint; ino: bigint };
  geteuid?: () => number;
}

type Open = (path: string, flags: number, mode?: number) => number;

/**
 * Everything here rests on "/proc/self/fd/N" being the object held as N. A
 * missing or unusual /proc must not be discovered half way through a tree.
 */
function verifyProc(open: Open, stat: NonNullable<Host["statSync"]>): void {
  const fd = open("/", O_PATH | O_DIRECTORY);
  try {
    const held = fs.fstatSync(fd, { bigint: true });
    const through = stat(`${fdPath(fd)}/.`, { bigint: true });
    if (held.dev !== through.dev || held.ino !== through.ino) throw new Error("mismatch");
  } catch {
    throw new Error("not supported here: /proc/self/fd is not usable (see #23066)");
  } finally {
    fs.closeSync(fd);
  }
}

/**
 * Build the capability.
 *
 * @param platform  Injected so that the refusal can be tested anywhere.
 */
export function createNodeFs(platform: string, host: Host = {}): SafeFs {
  if (platform !== "linux") {
    throw new Error(`not supported on ${platform}: safe file operations need Linux /proc (see #23066)`);
  }
  const open: Open = host.openSync ?? fs.openSync;
  verifyProc(open, host.statSync ?? fs.statSync);
  return Object.freeze({
    euid: (host.geteuid ?? process.geteuid!)(),
    // The user's own path: links in it are theirs to follow.
    openDir: (path: string) =>
      named(path, () => dirFrom(fs.openSync(faithful(path), O_PATH | O_DIRECTORY), open)),
  });
}
