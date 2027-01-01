/**
 * In-memory `Map`-backed implementation of `filesystem.warrant` (`VER37` §6, §9 / `VER39`).
 *
 * Architectural & security invariants:
 *   1. Exports ONLY `createMemoryFileSystemFactory()` (`VER37` D17) — no concrete
 *      class is exported, preventing `instanceof` coupling or internal node mutation.
 *   2. Directory children live in `Map<string, MemNode>` (never plain JS objects)
 *      behind `parsePortablePath` refinement guards, eliminating prototype
 *      pollution (CWE-1321) and path traversal (CWE-22 / CWE-176).
 *   3. `writeFile` snapshots input bytes immediately (`copied_at_call`), checks
 *      `max_file_bytes`, `max_entries`, and `usedBytes - oldBytes + newBytes <= max_total_bytes`
 *      before mutating the parent `Map` (`all_or_nothing`), and `readFile` returns
 *      a fresh `Uint8Array` copy (`result: fresh`).
 *   4. Every error comes from `makeFileSystemError(code)` with zero caller input
 *      in the message text (CWE-209).
 */

import {
  type EntryName,
  type EntryStat,
  type FileSystem,
  type FileSystemError,
  FileSystemErrorCode,
  type FileSystemFactory,
  type Limits,
  type QuotaBytes,
  type RawLimits,
  type Result,
  err,
  makeFileSystemError,
  ok,
  parsePortablePath,
  validateLimits,
} from "@coding-adventures/filesystem-contracts";

interface MemDirNode {
  readonly kind: "directory";
  readonly children: Map<string, MemNode>;
}

interface MemFileNode {
  readonly kind: "file";
  readonly bytes: Uint8Array;
}

type MemNode = MemDirNode | MemFileNode;

function buildMemoryInstance(limits: Limits): FileSystem {
  const root: MemDirNode = { kind: "directory", children: new Map() };
  let usedBytes = 0;
  let entryCount = 0;

  const locateParent = (
    canonicalPath: string,
  ): Result<{ readonly dir: MemDirNode; readonly name: string }, FileSystemError> => {
    const segments = canonicalPath.slice(1).split("/");
    let current: MemDirNode = root;
    for (let i = 0; i < segments.length - 1; i += 1) {
      const child = current.children.get(segments[i]);
      if (child === undefined) {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
      }
      if (child.kind !== "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_A_DIRECTORY));
      }
      current = child;
    }
    return ok({ dir: current, name: segments[segments.length - 1] });
  };

  const locateNode = (canonicalPath: string): Result<MemNode, FileSystemError> => {
    if (canonicalPath === "/") return ok(root);
    const parentRes = locateParent(canonicalPath);
    if (!parentRes.ok) return parentRes;
    const target = parentRes.value.dir.children.get(parentRes.value.name);
    if (target === undefined) {
      return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
    }
    return ok(target);
  };

  return Object.freeze({
    async readFile(path: string): Promise<Result<Uint8Array, FileSystemError>> {
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      const nodeRes = locateNode(checked.value);
      if (!nodeRes.ok) return nodeRes;
      if (nodeRes.value.kind === "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
      }
      return ok(new Uint8Array(nodeRes.value.bytes));
    },

    async writeFile(path: string, data: Uint8Array): Promise<Result<undefined, FileSystemError>> {
      if (!(data instanceof Uint8Array)) {
        return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
      }
      const snapshot = new Uint8Array(data);
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      if (checked.value === "/") {
        return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
      }
      const parentRes = locateParent(checked.value);
      if (!parentRes.ok) return parentRes;
      const existing = parentRes.value.dir.children.get(parentRes.value.name);
      if (existing !== undefined && existing.kind === "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
      }
      if (snapshot.byteLength > limits.max_file_bytes) {
        return err(makeFileSystemError(FileSystemErrorCode.FILE_TOO_LARGE));
      }
      const nextEntries = existing === undefined ? entryCount + 1 : entryCount;
      if (nextEntries > limits.max_entries) {
        return err(makeFileSystemError(FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED));
      }
      const priorBytes = existing !== undefined ? existing.bytes.byteLength : 0;
      const nextUsed = usedBytes - priorBytes + snapshot.byteLength;
      if (nextUsed > limits.max_total_bytes) {
        return err(makeFileSystemError(FileSystemErrorCode.QUOTA_EXCEEDED));
      }
      parentRes.value.dir.children.set(parentRes.value.name, {
        kind: "file",
        bytes: snapshot,
      });
      usedBytes = nextUsed;
      entryCount = nextEntries;
      return ok(undefined);
    },

    async readDir(path: string): Promise<Result<readonly EntryName[], FileSystemError>> {
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      const nodeRes = locateNode(checked.value);
      if (!nodeRes.ok) return nodeRes;
      if (nodeRes.value.kind !== "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_A_DIRECTORY));
      }
      return ok(Object.freeze([...nodeRes.value.children.keys()] as EntryName[]));
    },

    async makeDir(path: string): Promise<Result<undefined, FileSystemError>> {
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      if (checked.value === "/") {
        return err(makeFileSystemError(FileSystemErrorCode.ALREADY_EXISTS));
      }
      const parentRes = locateParent(checked.value);
      if (!parentRes.ok) return parentRes;
      if (parentRes.value.dir.children.has(parentRes.value.name)) {
        return err(makeFileSystemError(FileSystemErrorCode.ALREADY_EXISTS));
      }
      if (entryCount + 1 > limits.max_entries) {
        return err(makeFileSystemError(FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED));
      }
      parentRes.value.dir.children.set(parentRes.value.name, {
        kind: "directory",
        children: new Map(),
      });
      entryCount += 1;
      return ok(undefined);
    },

    async removeFile(path: string): Promise<Result<undefined, FileSystemError>> {
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      if (checked.value === "/") {
        return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
      }
      const parentRes = locateParent(checked.value);
      if (!parentRes.ok) return parentRes;
      const existing = parentRes.value.dir.children.get(parentRes.value.name);
      if (existing === undefined) {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
      }
      if (existing.kind === "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
      }
      parentRes.value.dir.children.delete(parentRes.value.name);
      usedBytes -= existing.bytes.byteLength;
      entryCount -= 1;
      return ok(undefined);
    },

    async stat(path: string): Promise<Result<EntryStat, FileSystemError>> {
      const checked = parsePortablePath(path);
      if (!checked.ok) return checked;
      const nodeRes = locateNode(checked.value);
      if (!nodeRes.ok) return nodeRes;
      const size = (nodeRes.value.kind === "file" ? nodeRes.value.bytes.byteLength : 0) as QuotaBytes;
      return ok(Object.freeze({ kind: nodeRes.value.kind, size }));
    },
  });
}

/**
 * Construct a stateless, frozen `FileSystemFactory` (`init_effects: none`).
 *
 * May only be imported by `*-composition` packages carrying a reviewed
 * justification in `warrant.capabilities` (`VER37` R5, R6 / `VER39` W3901, W3902).
 */
export function createMemoryFileSystemFactory(): FileSystemFactory {
  return Object.freeze({
    create(rawLimits: RawLimits | Limits): Result<FileSystem, FileSystemError> {
      const checked = validateLimits(rawLimits);
      if (!checked.ok) return checked;
      return ok(buildMemoryInstance(checked.value));
    },
  });
}
