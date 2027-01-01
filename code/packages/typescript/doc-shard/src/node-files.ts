/**
 * node-files.ts — the real `node:fs` binding for `DocShardFiles`
 * ==============================================================
 *
 * The ONLY module in this package that imports `node:fs`. Library modules
 * never import it; the CLI (the application boundary) does, and passes the
 * port it builds into the library. It is exported as the `./node` subpath so
 * a consumer that wants a different backend never loads this file.
 *
 * Every method is a direct translation of one `DocShardFiles` operation. The
 * choices worth knowing:
 *
 *   - `kind` uses `lstatSync`, never `statSync` or `existsSync`. Those follow
 *     links, so a dangling link would read as absent and every guard placed
 *     behind the check would be skipped. Only `ENOENT` and `ENOTDIR` mean
 *     absent; `EBUSY`, `EACCES`, `EMFILE` and the rest are re-thrown, because
 *     reporting "missing" about a directory that is there but busy is the
 *     intermittent false failure `isDocSharded` documents.
 *   - `createText` uses flag `wx` (`O_CREAT | O_EXCL`), which fails if the
 *     path exists and does not follow a link planted at it.
 *   - `list` uses `withFileTypes`, so each entry is classified from the
 *     directory listing itself without a second, racy `lstat`.
 *
 * Scope is the caller's job: this binding can reach anything the process can.
 * The CLI wraps it with `scopeDocShardFiles` before the library sees it.
 */
import {
  type Dirent,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import {
  type DocDirectoryEntry,
  type DocFileKind,
  type DocShardFiles,
  errorCode,
} from "./files.js";

/** Classify a directory entry from its own type bits. */
function entryKind(entry: Dirent): DocDirectoryEntry["kind"] {
  if (entry.isSymbolicLink()) return "symlink";
  if (entry.isFile()) return "file";
  if (entry.isDirectory()) return "directory";
  return "other";
}

/** The `node:fs` implementation. Frozen: nobody can swap a method later. */
/** One decoder for every read: refuses malformed UTF-8, keeps a byte order mark. */
const STRICT_UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export const nodeDocShardFiles: DocShardFiles = Object.freeze({
  kind(path: string): DocFileKind {
    let stat;
    try {
      stat = lstatSync(path);
    } catch (cause) {
      const code = errorCode(cause);
      if (code === "ENOENT" || code === "ENOTDIR") return "absent";
      throw cause;
    }
    if (stat.isSymbolicLink()) return "symlink";
    if (stat.isFile()) return "file";
    if (stat.isDirectory()) return "directory";
    return "other";
  },
  readText(path: string): string {
    // Strict, and byte-preserving. `readFileSync(path, "utf8")` silently turns
    // every invalid byte into U+FFFD, so a document holding one stray Latin-1
    // byte would be sharded with that byte changed, and `--check` would pass on
    // the changed text: a quiet loss of exactly the kind this package exists to
    // prevent (REPO01 1b found it with a generated document). `fatal` refuses
    // such a file instead. `ignoreBOM` keeps a leading byte order mark in the
    // text, as `readFileSync` did, so a document that starts with one still
    // renders back to the same bytes.
    try {
      return STRICT_UTF8.decode(readFileSync(path));
    } catch (cause) {
      if (cause instanceof TypeError) {
        throw new Error(`doc-shard: '${path}' is not valid UTF-8, so it cannot be split without changing its bytes`);
      }
      throw cause;
    }
  },
  list(directory: string): readonly DocDirectoryEntry[] {
    return readdirSync(directory, { withFileTypes: true }).map((entry) => ({
      name: entry.name,
      kind: entryKind(entry),
    }));
  },
  realpath(path: string): string {
    return realpathSync(path);
  },
  makeDirectory(directory: string): void {
    mkdirSync(directory, { recursive: true });
  },
  createText(path: string, text: string): void {
    writeFileSync(path, text, { encoding: "utf8", flag: "wx" });
  },
  replaceText(path: string, text: string): void {
    writeFileSync(path, text, "utf8");
  },
  removeFile(path: string): void {
    rmSync(path);
  },
});
