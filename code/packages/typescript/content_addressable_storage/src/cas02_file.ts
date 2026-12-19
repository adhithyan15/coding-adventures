/**
 * CAS02 explicit filesystem adapter: FileBackend plus the backend factory.
 *
 * Objects live at `<root>/<algorithm>/<hex>`. Publication stages a private
 * exclusively created `.pending-N` temporary (flushed to disk), then
 * hard-links it to the final name without replacing an existing entry;
 * only the adapter's own temporary is ever removed. The root must already
 * exist as a real directory — no implicit ancestors, no environment-derived
 * root. Reads are bounded: bytes past max+1 trip the bound (buffering
 * adds one 64 KiB window on top of the counted bytes).
 *
 * Symlinks at the object and namespace positions are refused. Opens use
 * O_NOFOLLOW|O_NONBLOCK where the platform offers them (zero where it does
 * not — see below), and the opened descriptor is fstat-checked for
 * regular-file shape, so a symlink or FIFO swapped in after the lstat
 * pre-check refuses instead of being followed or blocking. A planted
 * intermediate symlink above the root redirects within hex-named files
 * only, and the facade re-hash rejects wrong bytes as corrupt.
 *
 * Deployment requirement: restrict store-root writes to the owner. Every
 * residual check-then-act window needs directory-write access to exploit.
 */

import * as fs from "node:fs";
import * as path from "node:path";
import {
  BackendError,
  CorruptObject,
  Digest,
  HashAlgorithm,
  InvalidDigest,
  MemoryBackend,
  MissingObject,
  ObjectBackend,
  ObjectTooLarge,
  VerifiedCAS,
} from "./cas02.js";

export { CorruptObject, Digest, HashAlgorithm, InvalidDigest, MemoryBackend, MissingObject, ObjectBackend, ObjectTooLarge, VerifiedCAS };

const STAGE_ATTEMPTS = 64;

// O_NOFOLLOW|O_NONBLOCK where offered, zero where not (Windows): there the
// symlink refusal rests on the pre-open lstat check, the fstat of the
// descriptor, the facade re-hash, and the owner-only-roots deployment rule.
const NOFOLLOW_NONBLOCK: number =
  ((fs.constants.O_NOFOLLOW as number | undefined) ?? 0) |
  ((fs.constants.O_NONBLOCK as number | undefined) ?? 0);

/** A file backend bound to an explicit root and byte bound. */
export class FileBackend implements ObjectBackend {
  private readonly root: string;
  private readonly maxBytes: number;
  private counter = 0;
  private closed = false;

  private constructor(root: string, maxBytes: number) {
    this.root = root;
    this.maxBytes = maxBytes;
  }

  /**
   * Bind an explicitly existing root directory and a positive byte bound.
   * Binding failures are BackendError: they describe the binding, never
   * an address.
   */
  static create(root: string, maxBytes: number): FileBackend {
    if (!Number.isInteger(maxBytes) || maxBytes <= 0) {
      throw new BackendError("bind", "max_object_bytes must be a positive integer");
    }
    const backend = new FileBackend(root, maxBytes);
    backend.liveRoot();
    return backend;
  }

  /** Release the binding; repeat safely. Operations after close refuse. */
  close(): void {
    this.closed = true;
  }

  isClosed(): boolean {
    return this.closed;
  }

  private liveRoot(): string {
    if (this.closed) {
      throw new BackendError("bind", "file backend is closed");
    }
    let info: fs.Stats;
    try {
      info = fs.lstatSync(this.root);
    } catch (error) {
      throw new BackendError("bind", `backend root is unavailable: ${messageOf(error)}`);
    }
    if (!info.isDirectory() || info.isSymbolicLink()) {
      throw new BackendError("bind", "backend root must be an existing directory");
    }
    return this.root;
  }

  private namespaceDir(address: Digest): string {
    const dir = path.join(this.liveRoot(), address.algorithm);
    // The creation-failed arm below is untestable on Windows (CI runs as
    // admin, so no deterministic test can fail this syscall there, and ESM
    // forbids patching fs). It is pinned on POSIX by the chmod failure-
    // injection test. The trailing hint excludes the arm from line
    // coverage; it lives on the covered `if` line so it adds no lines.
    try {
      fs.mkdirSync(dir);
    } catch (error) {
      if (!isErrno(error, "EEXIST")) { /* node:coverage ignore next 2 */
        throw new BackendError("namespace", `namespace creation failed: ${messageOf(error)}`);
      }
    }
    if (this.checkedNamespace(dir) === null) {
      throw new BackendError("namespace", "namespace is unavailable");
    }
    return dir;
  }

  /**
   * Refuse symlinked namespaces without creating anything. Missing
   * namespaces report null so reads map them to MissingObject.
   */
  private checkedNamespace(dir: string): string | null {
    let info: fs.Stats;
    try {
      info = fs.lstatSync(dir);
    } catch (error) {
      if (isErrno(error, "ENOENT")) {
        return null;
      }
      throw new BackendError("namespace", `namespace is unavailable: ${messageOf(error)}`);
    }
    if (!info.isDirectory() || info.isSymbolicLink()) {
      throw new BackendError("namespace", "namespace is not a directory");
    }
    return dir;
  }

  private readFile(target: string): { found: false } | { found: true; data: Uint8Array } {
    let info: fs.Stats;
    try {
      info = fs.lstatSync(target);
    } catch (error) {
      if (isErrno(error, "ENOENT")) {
        return { found: false };
      }
      throw new BackendError("read", `object stat failed: ${messageOf(error)}`);
    }
    if (!info.isFile() || info.isSymbolicLink()) {
      throw new BackendError("read", "object is not a regular file");
    }
    let fd: number;
    try {
      fd = fs.openSync(target, fs.constants.O_RDONLY | NOFOLLOW_NONBLOCK);
    } catch (error) {
      if (isErrno(error, "ENOENT")) {
        return { found: false };
      }
      throw new BackendError("read", `object open failed: ${messageOf(error)}`);
    }
    let opened: fs.Stats;
    try {
      opened = fs.fstatSync(fd);
    } catch (error) {
      throw new BackendError("read", `object stat failed: ${messageOf(error)}`);
    }
    try {
      if (!opened.isFile()) {
        throw new BackendError("read", "object is not a regular file");
      }
      // Copy each chunk out of the reused window: subarray() is a view,
      // and the next readSync would overwrite earlier chunks.
      const chunks: Buffer[] = [];
      let total = 0;
      const buf = Buffer.alloc(Math.min(65536, this.maxBytes + 1));
      try {
        for (;;) {
          const n = fs.readSync(fd, buf, 0, buf.length, null);
          if (n === 0) break;
          chunks.push(Buffer.from(buf.subarray(0, n)));
          total += n;
          if (total > this.maxBytes) {
            throw new ObjectTooLarge(total, this.maxBytes);
          }
        }
      } catch (error) {
        if (error instanceof ObjectTooLarge) throw error;
        throw new BackendError("read", `object read failed: ${messageOf(error)}`);
      }
      return { found: true, data: Buffer.concat(chunks) };
    } finally {
      try {
        fs.closeSync(fd);
      } catch {
        // Best effort; the read result stands on its own.
      }
    }
  }

  read(address: Digest): Uint8Array {
    const root = this.liveRoot();
    const namespace = path.join(root, address.algorithm);
    // Symlinked namespaces refuse on reads exactly as on puts; a missing
    // namespace simply holds no objects. Reads never create directories.
    if (this.checkedNamespace(namespace) === null) {
      throw new MissingObject(address);
    }
    const result = this.readFile(path.join(namespace, address.hex));
    if (!result.found) {
      throw new MissingObject(address);
    }
    return result.data;
  }

  putIfAbsent(address: Digest, data: Uint8Array): Uint8Array {
    if (data.length > this.maxBytes) {
      throw new ObjectTooLarge(data.length, this.maxBytes);
    }
    const namespace = this.namespaceDir(address);
    const finalPath = path.join(namespace, address.hex);
    const existing = this.readFile(finalPath);
    if (existing.found) {
      return existing.data;
    }
    for (let attempt = 0; attempt < STAGE_ATTEMPTS; attempt++) {
      this.counter += 1;
      const staged = path.join(namespace, `.pending-${this.counter}`);
      let fd: number;
      // The staging-failed arm below is untestable on Windows (CI runs as
      // admin, so no deterministic test can fail this syscall there, and ESM
      // forbids patching fs). It is pinned on POSIX by the chmod failure-
      // injection test. The trailing hint excludes the arm from line
      // coverage; it lives on the covered `if` line so it adds no lines.
      try {
        fd = fs.openSync(staged, "wx");
      } catch (error) {
        if (isErrno(error, "EEXIST")) continue; /* node:coverage ignore next 2 */
        throw new BackendError("put_if_absent", `object staging failed: ${messageOf(error)}`);
      }
      try {
        writeAll(fd, data);
        fs.fsyncSync(fd);
      } catch (error) {
        closeQuiet(fd);
        unlinkQuiet(staged);
        throw new BackendError("put_if_absent", `object staging failed: ${messageOf(error)}`);
      }
      closeQuiet(fd);
      // Shrink the publication race: re-check before linking.
      const raced = this.readFile(finalPath);
      if (raced.found) {
        unlinkQuiet(staged);
        return raced.data;
      }
      try {
        fs.linkSync(staged, finalPath);
      } catch (error) {
        if (isErrno(error, "EEXIST")) {
          unlinkQuiet(staged);
          const published = this.readFile(finalPath);
          if (!published.found) {
            throw new BackendError("put_if_absent", "published object vanished");
          }
          return published.data;
        }
        unlinkQuiet(staged);
        throw new BackendError("put_if_absent", `object publication failed: ${messageOf(error)}`);
      }
      unlinkQuiet(staged);
      return data.slice();
    }
    throw new BackendError("put_if_absent", "could not stage object after 64 attempts");
  }
}

/** Write every byte: a short write must never link a truncated object. */
function writeAll(fd: number, data: Uint8Array): void {
  let offset = 0;
  while (offset < data.length) {
    const written = fs.writeSync(fd, data, offset);
    if (written === 0) {
      throw new Error("short write with no progress");
    }
    offset += written;
  }
}

function closeQuiet(fd: number): void {
  try {
    fs.closeSync(fd);
  } catch {
    // Best effort during failure handling.
  }
}

function unlinkQuiet(target: string): void {
  try {
    fs.unlinkSync(target);
  } catch {
    // Best effort: only our own temporary is ever named here.
  }
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function isErrno(error: unknown, code: string): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    (error as { code?: unknown }).code === code
  );
}

/** Profile-selection failure codes. */
export const OpenUnknownProfile = "unknown-profile";
export const OpenMissingArg = "missing-arg";
export const OpenBindFailed = "bind";

/** A backend-profile selection failure, retaining a bind cause if any. */
export class OpenError extends Error {
  readonly code: string;
  constructor(code: string, message: string, cause?: unknown) {
    super(`cas02: open backend: ${message}`);
    this.name = "OpenError";
    this.code = code;
    if (cause !== undefined) this.cause = cause;
  }
}

/**
 * Return an ObjectBackend for a profile: `memory`, `file` and `auto`
 * (this host's file backend). The `linux`/`macos` names are rejected with
 * direction: this lane exposes one portable file backend.
 */
export function openBackend(
  profile: string,
  root?: string,
  maxBytes?: number,
): ObjectBackend {
  switch (profile) {
    case "memory":
      return new MemoryBackend();
    case "file":
    case "auto": {
      if (root === undefined || root === "") {
        throw new OpenError(OpenMissingArg, "file backend requires an explicit root");
      }
      if (maxBytes === undefined || maxBytes === 0) {
        throw new OpenError(OpenMissingArg, "file backend requires explicit max_bytes");
      }
      try {
        return FileBackend.create(root, maxBytes);
      } catch (error) {
        throw new OpenError(OpenBindFailed, "file backend refused to bind", error);
      }
    }
    case "linux":
    case "macos":
      throw new OpenError(
        OpenUnknownProfile,
        `TypeScript exposes one portable file backend; use "file", not "${profile}".`,
      );
    default:
      throw new OpenError(OpenUnknownProfile, `unknown backend profile: "${profile}".`);
  }
}
