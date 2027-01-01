/**
 * Pure Markdown note-title indexer (`VER37` §9.1 / `VER39` §5).
 *
 * Consumes ONLY `FileSystemReadView` (`readDir` and `readFile`), projected from
 * `note-index/warrant.capabilities`:
 *   - Cannot call `writeFile`, `makeDir`, `removeFile`, or `stat` (neither on
 *     the static TypeScript type nor on the frozen null-prototype runtime view).
 *   - Never depends on `filesystem-memory-implementation` or any concrete backend.
 *   - Explicitly sorts extracted titles in deterministic code-point order and
 *     awaits reads cleanly, making it immune to `readDir` permutation and
 *     `linearizable` async settlement schedules enforced by `filesystem-test-kit`.
 */

import {
  type FileSystemError,
  FileSystemErrorCode,
  type FileSystemReadView,
  type Result,
  err,
  makeFileSystemError,
  ok,
  utf8Decode,
} from "@coding-adventures/filesystem-contracts";

/** Canonical text of `note-index/warrant.capabilities` exported for composer delegation checks. */
export const NOTE_INDEX_CAPABILITIES_MANIFEST = [
  "warrant note_index v2 profile capabilities",
  "  package: typescript/note-index",
  "  role: consumer",
  "  host_grants: none",
  "  use contract filesystem",
  "    view FileSystemReadView of port FileSystem",
  "      ops: readDir, readFile",
  "",
].join("\n");

function joinDirAndEntry(dirPath: string, name: string): string {
  return dirPath === "/" ? `/${name}` : `${dirPath}/${name}`;
}

/**
 * Extract the title from a Markdown document: the trimmed text of the first ATX
 * `# Heading` line, or the filename stem (without `.md`) if no `# ` heading exists.
 */
export function extractMarkdownTitle(markdown: string, fallbackFileName: string): string {
  const lines = markdown.split("\n");
  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (trimmed.startsWith("# ") || trimmed.startsWith("#\t")) {
      const heading = trimmed.slice(1).trim();
      if (heading.length > 0) {
        return heading;
      }
    }
  }
  return fallbackFileName.endsWith(".md")
    ? fallbackFileName.slice(0, -".md".length)
    : fallbackFileName;
}

/**
 * Read every `.md` entry inside `dirPath` through the read-only capability view
 * `fs: FileSystemReadView` and return their extracted titles sorted in
 * deterministic code-unit order.
 */
export async function buildNoteIndex(
  fs: FileSystemReadView,
  dirPath: string,
): Promise<Result<readonly string[], FileSystemError>> {
  const dirRes = await fs.readDir(dirPath);
  if (!dirRes.ok) return dirRes;

  const mdNames = dirRes.value.filter((name) => name.endsWith(".md"));
  const fileResults = await Promise.all(
    mdNames.map(async (name) => ({
      name,
      res: await fs.readFile(joinDirAndEntry(dirPath, name)),
    })),
  );

  const titles: string[] = [];
  for (const { name, res } of fileResults) {
    if (!res.ok) return res;
    const decoded = utf8Decode(res.value);
    if (!decoded.ok) {
      return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
    }
    titles.push(extractMarkdownTitle(decoded.value, name));
  }

  titles.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  return ok(Object.freeze(titles));
}
