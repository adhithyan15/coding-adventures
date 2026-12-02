/**
 * lessons.ts — read the `lessons.d/` shards through git.
 *
 * Every lesson in this repository is one Markdown file in `lessons.d/` with a
 * small frontmatter block:
 *
 *     ---
 *     category: CI & GitHub Actions
 *     ---
 *
 *     # A bare '! grep' never fails a set -e bash step
 *
 * The /factory/lessons/ page shows how many lessons each category holds.  That
 * number must never be typed by hand, so this module counts it from the files:
 * `git ls-files` names the tracked shards (the index, never a directory
 * listing, so the answer is the same in a sparse checkout), and each file is
 * read for its `category:` line and its `# ` title.  A lesson with no category
 * is counted as "Uncategorised" rather than dropped, because hiding the gap
 * would be the opposite of what the page is for.
 *
 * The functions take their I/O as parameters so the unit tests can feed them a
 * fixture instead of the real repository.
 */

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { gitExecutable } from "./claims.ts";

export const UNCATEGORISED = "Uncategorised";

export interface Lesson {
  /** File name without `.md`; the lesson's identity. */
  readonly file: string;
  readonly category: string;
  readonly title: string;
}

export interface LessonIo {
  /** Tracked paths under `lessons.d/`, repository-relative with forward slashes. */
  readonly list: () => readonly string[];
  readonly read: (path: string) => string;
}

/** The real I/O: git for the list, the file system for the contents. */
export function repoLessonIo(repoRoot: string): LessonIo {
  return {
    list: () =>
      execFileSync(gitExecutable(), ["ls-files", "-z", "--", "lessons.d"], { cwd: repoRoot, encoding: "utf8", maxBuffer: 1 << 26 })
        .split("\0")
        .filter(name => name !== ""),
    read: path => readFileSync(resolve(repoRoot, path), "utf8"),
  };
}

/** Parse one shard; throws on a file with no title, because that is a broken lesson. */
export function parseLesson(path: string, content: string): Lesson {
  const file = path.replace(/^lessons\.d\//, "").replace(/\.md$/, "");
  let body = content;
  let category = UNCATEGORISED;
  if (content.startsWith("---\n")) {
    const end = content.indexOf("\n---\n", 4);
    if (end > 0) {
      const match = /^category:[ \t]*(.*?)[ \t]*$/m.exec(content.slice(4, end));
      if (match !== null && match[1] !== "") category = match[1];
      body = content.slice(end + 5);
    }
  }
  const title = /^# (.+?)\s*$/m.exec(body);
  if (title === null) throw new Error(`lessons: ${path} has no "# " title`);
  return { file, category, title: title[1]! };
}

/** Every lesson shard except the `_meta.md` guide, sorted by file name. */
export function readLessons(io: LessonIo): Lesson[] {
  const paths = io.list().filter(p => /^lessons\.d\/[^/]+\.md$/.test(p) && p !== "lessons.d/_meta.md").sort();
  if (paths.length === 0) throw new Error("lessons: git lists no lesson shards under lessons.d");
  return paths.map(path => parseLesson(path, io.read(path)));
}

export interface CategoryCount {
  readonly category: string;
  readonly count: number;
}

/** Largest first; ties by name so the order is stable. */
export function categoryCounts(lessons: readonly Lesson[]): CategoryCount[] {
  const counts = new Map<string, number>();
  for (const lesson of lessons) counts.set(lesson.category, (counts.get(lesson.category) ?? 0) + 1);
  return [...counts.entries()]
    .map(([category, count]) => ({ category, count }))
    .sort((a, b) => b.count - a.count || a.category.localeCompare(b.category));
}
