/**
 * gitdiff.ts -- Git-based Change Detection
 * ==========================================
 *
 * This module determines which packages changed by comparing the current
 * branch against a base branch (typically `origin/main`) using git.
 *
 * This is the DEFAULT change detection mechanism. It replaces the cache-based
 * approach with a stateless one -- git itself is the source of truth. No
 * cache file needed.
 *
 * ## How it works
 *
 * 1. Run `git diff --no-renames --name-only -z <base>...HEAD`
 *    This gives us every file that changed between the base and HEAD.
 *    The three-dot syntax means "changes since the merge base", which is
 *    exactly what we want for PR builds.
 *
 * 2. Map each changed file to a package by matching its path prefix
 *    against discovered package paths.
 *    e.g., "code/packages/python/logic-gates/src/gates.py"
 *          -> package "python/logic-gates"
 *
 * 3. Use the directed graph's `affectedNodes()` to find all packages
 *    that transitively depend on the changed packages.
 *
 * 4. Return the full set of affected packages to build.
 *
 * ## Why git-diff is better than hash-based caching
 *
 * The beauty of this approach: no state to manage, no cache file to commit,
 * and it works perfectly with CI (every PR naturally has a base branch to
 * diff against).
 */

import * as path from "node:path";
import { diffCommits } from "./gitexec.js";
import {
  compilePatterns,
  matchCompiledPath,
  type CompiledPattern,
} from "./glob-match.js";

/**
 * Get the list of files changed between diffBase and HEAD.
 *
 * Uses `git diff --no-renames --name-only -z <base>...HEAD` which shows files
 * changed on the current branch since it diverged from the base. The three-dot
 * syntax means "changes since the merge base", which is exactly what we want
 * for PR builds.
 *
 * Three arguments matter:
 *
 * - `-z` ends each path with a NUL byte and prints its bytes untouched.
 *   Without it git wraps any path holding non-ASCII bytes, `"`, `\` or a
 *   control character in quotes and C-escapes it. Such a string starts with a
 *   quote, matches no package prefix, and the package is silently skipped.
 * - `--no-renames` lists a rename as its old path and its new path, so the
 *   package a file left is rebuilt as well as the one it joined.
 * - The closing `--` ends the revisions. Without it, a committed file named
 *   like a revision makes git refuse to answer.
 *
 * Git is started through `diffCommits` (see gitexec.ts): the repository's
 * own `.git/config` cannot make it run a program, fetch, or read the work
 * tree, and diffBase is resolved to a commit id before the diff runs, so it
 * is never read as an option and never seen by a shell.
 *
 * For pushes to main, use `HEAD~1` as the base to compare against
 * the previous commit.
 *
 * If the three-dot diff fails (e.g., shallow clone or missing remote ref),
 * we fall back to a two-dot diff.
 *
 * @param repoRoot - The repository root directory (contains .git).
 * @param diffBase - The git ref to compare against (default: "origin/main").
 * @param timeoutMs - How long one git run may take (a FIFO include blocks
 *   git forever); a timeout returns the empty list at once.
 * @returns List of changed file paths relative to repoRoot. Empty if diff fails.
 */
export function getChangedFiles(
  repoRoot: string,
  diffBase: string = "origin/main",
  timeoutMs: number = 30_000,
): string[] {
  const options = ["--no-renames", "--name-only", "-z"];

  // Try three-dot diff first (preferred for PR builds).
  let result = diffCommits(repoRoot, diffBase, "HEAD", options, { timeoutMs });
  if (result.timedOut) {
    // A git that blocks once blocks again: do not wait a second time.
    return [];
  }
  if (!result.ok) {
    // Three-dot failed -- try two-dot fallback.
    result = diffCommits(repoRoot, diffBase, "HEAD", options, {
      mergeBase: false,
      timeoutMs,
    });
    if (!result.ok) {
      // Both failed -- return empty list.
      return [];
    }
  }
  return parseNulPaths(result.stdout.toString("utf-8"));
}

/**
 * Split NUL-terminated git output into paths.
 *
 * ```
 * "a/x.ts\0b/y.ts\0"  ->  ["a/x.ts", "b/y.ts"]
 * ```
 *
 * Nothing is trimmed: spaces and newlines are legal parts of a file name.
 * Output that does not end in NUL was cut short. A partial list would silently
 * skip packages, so it is treated like a failed diff (empty list).
 */
export function parseNulPaths(output: string): string[] {
  if (!output.endsWith("\0")) {
    return [];
  }
  return output.split("\0").filter((file) => file.length > 0);
}

/**
 * Map changed file paths to package names.
 *
 * For each changed file, check which package directory it falls under.
 * A file belongs to a package if its path starts with the package's
 * directory path (relative to repo root).
 *
 * ## Strict Starlark Filtering
 *
 * When a package has declared source patterns (from a Starlark BUILD file),
 * we apply an extra filter: a changed file only counts if it matches at
 * least one of the declared `srcs` glob patterns. This prevents spurious
 * rebuilds when non-source files (like documentation or editor configs)
 * change inside a package directory.
 *
 * For plain-shell BUILD files (no declared srcs), any changed file under
 * the package directory triggers a rebuild -- the old behavior.
 *
 * @param changedFiles - File paths relative to repo root.
 * @param packagePaths - Mapping of package name -> absolute package directory.
 * @param repoRoot - The repository root directory.
 * @param declaredSrcs - Optional mapping of package name -> list of glob
 *                       patterns from the Starlark BUILD file's `srcs` field.
 *                       If provided for a package, only files matching at
 *                       least one pattern count as "changed".
 * @returns Set of package names that contain at least one changed file.
 *
 * @example
 * ```
 * changedFiles = ["code/packages/python/logic-gates/src/gates.py"]
 * packagePaths = new Map([["python/logic-gates", "/repo/code/packages/python/logic-gates"]])
 * // Returns: Set(["python/logic-gates"])
 * ```
 */
export function mapFilesToPackages(
  changedFiles: string[],
  packagePaths: Map<string, string>,
  repoRoot: string,
  declaredSrcs?: Map<string, string[]>,
): Set<string> {
  const changed = new Set<string>();
  const compiledDeclaredSrcs = declaredSrcs
    ? new Map<string, readonly CompiledPattern[]>(
        [...declaredSrcs].map(([name, patterns]) => [
          name,
          compilePatterns(patterns),
        ]),
      )
    : undefined;

  // Convert package paths to relative strings for prefix matching.
  const relativePkgPaths = new Map<string, string>();
  for (const [name, absPath] of packagePaths) {
    // Git reports repository-relative paths with forward slashes on every
    // platform, while path.relative() uses the host separator on Windows.
    const relPath = path.relative(repoRoot, absPath).split(path.sep).join("/");
    relativePkgPaths.set(name, relPath);
  }

  for (const filepath of changedFiles) {
    for (const [pkgName, pkgRelPath] of relativePkgPaths) {
      // Step 1: Check if the file falls under this package's directory.
      const isUnderPackage =
        filepath.startsWith(pkgRelPath + "/") || filepath === pkgRelPath;

      if (!isUnderPackage) {
        continue;
      }

      // Step 2: If the package has declared srcs, apply strict filtering.
      //
      // The declared srcs patterns are relative to the package directory,
      // so we need the file path relative to the package directory too.
      const patterns = compiledDeclaredSrcs?.get(pkgName);
      if (patterns && patterns.length > 0) {
        const relToPackage = filepath.slice(pkgRelPath.length + 1);

        // BUILD files always count -- they define the build itself.
        const basename = relToPackage.split("/").pop() ?? "";
        const isBuildFile =
          basename === "BUILD" ||
          basename === "BUILD_mac" ||
          basename === "BUILD_linux" ||
          basename === "BUILD_windows" ||
          basename === "BUILD_mac_and_linux";

        if (!isBuildFile) {
          // Check if the file matches any declared source pattern.
          const matchesAny = patterns.some((pattern) =>
            matchCompiledPath(pattern, relToPackage),
          );
          if (!matchesAny) {
            continue; // File changed but doesn't match any declared src.
          }
        }
      }

      changed.add(pkgName);
      break; // A file belongs to at most one package.
    }
  }

  return changed;
}
