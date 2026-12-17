/**
 * node-fs-port.ts -- APPLICATION-BOUNDARY binding of FilesystemPort to node:fs
 * =========================================================================
 *
 * This is the only module in the package that touches `node:fs`. Library code
 * (`index.ts`) must never import it; an application's entry point imports it
 * from the `@coding-adventures/forme-deploy-runner-fs-adapter/node` subpath
 * and passes the result in as `filesystem`.
 *
 * The port is a thin, behaviour-preserving adapter: every method maps to the
 * exact `node:fs/promises` call the publisher used before the port existed.
 */
import {
  constants,
  lstat,
  mkdir,
  mkdtemp,
  open,
  opendir,
  realpath,
  rename,
  rm,
  rmdir,
  stat,
} from "node:fs/promises";
import type { FileHandle } from "node:fs/promises";
import { resolve } from "node:path";
import type {
  FilesystemEntryInfo,
  FilesystemPort,
  FilesystemReadHandle,
  FilesystemWriteHandle,
} from "./filesystem-port.js";

interface NodeStats {
  isSymbolicLink(): boolean;
  isDirectory(): boolean;
  isFile(): boolean;
  readonly dev: bigint;
  readonly ino: bigint;
  readonly nlink: bigint;
  readonly size: bigint;
  readonly mtimeNs: bigint;
  readonly ctimeNs: bigint;
}

function toInfo(stats: NodeStats): FilesystemEntryInfo {
  // Order matters: a symlink is never also a directory or file in lstat output.
  const kind = stats.isSymbolicLink() ? "symlink"
    : stats.isDirectory() ? "directory"
    : stats.isFile() ? "file"
    : "other";
  return Object.freeze({
    kind,
    dev: stats.dev,
    ino: stats.ino,
    nlink: stats.nlink,
    size: stats.size,
    mtimeNs: stats.mtimeNs,
    ctimeNs: stats.ctimeNs,
  });
}

/** O_NOFOLLOW where the platform defines it (POSIX); 0 on Windows. */
function noFollowFlag(): number {
  return typeof constants.O_NOFOLLOW === "number" ? constants.O_NOFOLLOW : 0;
}

/** Creates the real `node:fs`-backed port. Call it only from an application entry point. */
export function createNodeFilesystemPort(): FilesystemPort {
  return Object.freeze({
    resolvePath: (path: string) => resolve(path),
    lstat: async (path: string) => toInfo(await lstat(path, { bigint: true })),
    realpath: (path: string) => realpath(path),
    exists: (path: string) => stat(path).then(
      () => true,
      (error: unknown) => (error as { code?: unknown } | null)?.code === "ENOENT" ? false : Promise.reject(error),
    ),
    async *listDirectory(path: string): AsyncIterable<string> {
      const entries = await opendir(path);
      for await (const entry of entries) yield entry.name;
    },
    createPrivateDirectory: async (path: string) => { await mkdir(path, { mode: 0o700 }); },
    createPrivateTempDirectory: (prefix: string) => mkdtemp(prefix),
    removeEmptyDirectory: (path: string) => rmdir(path),
    removeTree: (path: string) => rm(path, { recursive: true, force: true, maxRetries: 2 }),
    rename: (from: string, to: string) => rename(from, to),
    openForRead: async (path: string): Promise<FilesystemReadHandle> => {
      const handle: FileHandle = await open(path, constants.O_RDONLY | noFollowFlag());
      return {
        stat: async () => toInfo(await handle.stat({ bigint: true })),
        readAll: async () => new Uint8Array(await handle.readFile()),
        close: () => handle.close(),
      };
    },
    createExclusiveFile: async (path: string): Promise<FilesystemWriteHandle> => {
      const handle: FileHandle = await open(
        path,
        constants.O_CREAT | constants.O_EXCL | constants.O_WRONLY | noFollowFlag(),
        0o600,
      );
      return {
        write: (content: Uint8Array) => handle.writeFile(content),
        sync: () => handle.sync(),
        close: () => handle.close(),
      };
    },
  });
}

