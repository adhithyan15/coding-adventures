/**
 * files.ts — the narrow file contract the sharder consumes
 * =======================================================
 *
 * Sharding a document needs a small, specific set of file powers:
 *
 *   - say what a path is WITHOUT following a final symbolic link,
 *   - read a file's text,
 *   - list one directory, again without following links,
 *   - canonicalise a path (to see whether a parent directory is a link),
 *   - create a directory, create a NEW file exclusively, replace an existing
 *     real file, and remove one file.
 *
 * It does not need globbing, recursive copy, renames, permissions, watching or
 * arbitrary paths. This file names exactly those powers and nothing more.
 *
 * Why an interface at all?
 * ------------------------
 * CLAUDE.md rules 16-19: reusable code receives host services through narrow,
 * consumer-shaped interfaces. For this package that buys three things.
 *
 *   1. Authority is explicit. The library cannot touch a file unless the
 *      caller handed it a port that can. `scopeDocShardFiles` (below) narrows
 *      a port to the paths one document is allowed to reach, so a bug in the
 *      library that computes a wrong path fails loudly instead of writing it.
 *   2. Tests can record every call, or inject a fault such as `EBUSY` on one
 *      `lstat`, by wrapping a port. Nothing patches `node:fs`, which ESM does
 *      not allow anyway and the repository forbids (CI-S16).
 *   3. Another backend — an in-memory tree, a virtual disk — drops in without
 *      the library changing.
 *
 * The real `node:fs` binding lives in `node-files.ts`, a separate boundary
 * module exported as the `./node` subpath. Library modules never import it.
 *
 * INTERIM BRIDGE — generation gap (CLAUDE.md rule 17)
 * ---------------------------------------------------
 * The end state is a port GENERATED from `required_capabilities.json` (D21a,
 * the TypeScript capability lane). Today that generator emits only a read
 * snapshot type, with no write, list, create or delete, so this interface is
 * written by hand. Each method below names the D21 `fs` action it maps to.
 * Methods marked `GAP` have no D21 action yet: no-follow `kind`, `realpath`,
 * and the exclusive (no-follow, fail-if-present) form of create. Replace this
 * file with the generated capability when it exists.
 *
 * Contract every implementation must honour
 * -----------------------------------------
 * - Paths are host-flavoured strings, composed by the library with the pure
 *   helpers from `node:path`. A backend accepts whatever separator style
 *   `node:path` produces on the host it runs on.
 * - Errors carry a string `code` in POSIX spelling. The library inspects
 *   exactly three: `ENOENT` and `ENOTDIR` (the path is absent) and `EEXIST`
 *   (an exclusive create found something there). Every other code is treated
 *   as "the question could not be answered" and surfaced, never guessed.
 * - Text is UTF-8 in both directions.
 * - Interfaces alone are not a sandbox (VER00 §8.6.4). The application that
 *   builds the port scopes it; `scopeDocShardFiles` is how this package does.
 */

/** What a path is, judged WITHOUT following a final symbolic link. */
export type DocFileKind = "absent" | "file" | "directory" | "symlink" | "other";

/** One child of a directory, also judged without following links. */
export interface DocDirectoryEntry {
  readonly name: string;
  /** Never `"absent"`: the entry was just listed. */
  readonly kind: Exclude<DocFileKind, "absent">;
}

/** Every file operation `@coding-adventures/doc-shard` performs. */
export interface DocShardFiles {
  /**
   * What `path` is, without following a final link. `"absent"` ONLY for
   * `ENOENT`/`ENOTDIR`; any other failure throws, carrying its `code`.
   * Capability: GAP (no-follow metadata; D21 has no stat action).
   */
  kind(path: string): DocFileKind;
  /** The whole file as UTF-8. Capability: D21 fs:read. */
  readText(path: string): string;
  /** The children of one directory, in no particular order. Capability: D21 fs:list. */
  list(directory: string): readonly DocDirectoryEntry[];
  /** `path` with every link resolved. Capability: GAP (canonicalisation). */
  realpath(path: string): string;
  /** Create `directory` and any missing parents. Capability: D21 fs:create (directory form). */
  makeDirectory(directory: string): void;
  /**
   * Create a NEW file. Fails with `EEXIST` if anything is there, and never
   * follows a link at `path`. Capability: D21 fs:create + fs:write
   * (exclusive, no-follow create is a GAP).
   */
  createText(path: string, text: string): void;
  /**
   * Overwrite an EXISTING file. Callers check first that it is a real file,
   * because truncation follows a final link. Capability: D21 fs:write.
   */
  replaceText(path: string, text: string): void;
  /** Remove one file. Capability: D21 fs:delete. */
  removeFile(path: string): void;
}

/**
 * The POSIX error code an operation failed with, or `undefined`.
 *
 * Errors cross the port as `unknown`; this reads the one property the
 * contract above promises without assuming anything else about the value.
 */
export function errorCode(cause: unknown): string | undefined {
  if (typeof cause === "object" && cause !== null && "code" in cause) {
    const code = (cause as { code: unknown }).code;
    return typeof code === "string" ? code : undefined;
  }
  return undefined;
}

/**
 * Narrow a port to the paths one operation may reach.
 *
 * `allowed(operation, path)` decides each call; `operation` is the method
 * name (`"kind"`, `"readText"`, ...), so a scope can permit canonicalising a
 * path without permitting a read of it. A refused call throws BEFORE the inner
 * port sees it, with a message naming the operation, so the inner port is
 * never asked to do something out of scope. The CLI scopes its port to one
 * document's file, its `.d/` directory and the entries directly inside that
 * directory — the smallest authority the operation needs (CLAUDE.md rule 18).
 *
 * `realpath` is scoped too. Canonicalising a path reveals where links point,
 * which is a read of the directory tree, so it is not free.
 */
export function scopeDocShardFiles(
  inner: DocShardFiles,
  allowed: (operation: keyof DocShardFiles, path: string) => boolean,
  scopeName: string,
): DocShardFiles {
  const guard = (operation: keyof DocShardFiles, path: string): void => {
    if (!allowed(operation, path)) {
      throw new Error(
        `doc-shard: ${operation} of '${path}' is outside the granted scope (${scopeName})`,
      );
    }
  };
  return Object.freeze({
    kind(path: string) {
      guard("kind", path);
      return inner.kind(path);
    },
    readText(path: string) {
      guard("readText", path);
      return inner.readText(path);
    },
    list(directory: string) {
      guard("list", directory);
      return inner.list(directory);
    },
    realpath(path: string) {
      guard("realpath", path);
      return inner.realpath(path);
    },
    makeDirectory(directory: string) {
      guard("makeDirectory", directory);
      inner.makeDirectory(directory);
    },
    createText(path: string, text: string) {
      guard("createText", path);
      inner.createText(path, text);
    },
    replaceText(path: string, text: string) {
      guard("replaceText", path);
      inner.replaceText(path, text);
    },
    removeFile(path: string) {
      guard("removeFile", path);
      inner.removeFile(path);
    },
  });
}
