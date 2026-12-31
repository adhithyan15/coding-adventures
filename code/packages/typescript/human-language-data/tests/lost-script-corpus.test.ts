import { readdirSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";
import { measureLostScriptBodies } from "../src/lost-script.js";
import { parseLesson } from "../src/parse.js";
import { defaultCurriculumRoot, loadLessonBodiesAsync, readLessonSourcesBounded } from "../src/loader.js";

/** A minimal lesson in `language` whose body is `body`. */
const lesson = (body: string, language = "japanese") =>
  parseLesson(
    [
      "---",
      "schema_version: 2",
      "id: JA-W01-ko",
      "chapter: 1",
      "type: word",
      "headword: x",
      "gloss: x",
      "---",
      "",
      body,
    ].join("\n"),
    language,
  );

/** Every committed `.tex` under `<track>/book/`, as rendered-layer input. */
async function committedBookFiles(root: string): Promise<{ path: string; language: string; text: string }[]> {
  const paths: string[] = [];
  const walk = (dir: string): void => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.isFile() && entry.name.endsWith(".tex")) {
        paths.push(relative(root, full));
      }
    }
  };
  for (const track of readdirSync(root, { withFileTypes: true })) {
    if (!track.isDirectory()) continue;
    const book = join(root, track.name, "book");
    try {
      walk(book);
    } catch (error) {
      // A track with no book yet is normal; anything else is a real failure.
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
    }
  }
  return (await readLessonSourcesBounded(root, paths)).map(({ name, bytes }) => ({
    path: name,
    language: name.split(/[\\/]/)[0] ?? "",
    text: bytes.toString("utf8"),
  }));
}

// Prepare the read-only input texts once. Both timed cases still scan the
// complete corpus. The generated books come from the committed files whose
// bytes the separate book check verifies against the generator.
const root = defaultCurriculumRoot();
const [lessonsRead, booksRead] = await Promise.allSettled([
  loadLessonBodiesAsync(root),
  committedBookFiles(root),
]);
// Finish both bounded readers before reporting a failure.
if (lessonsRead.status === "rejected") throw lessonsRead.reason;
if (booksRead.status === "rejected") throw booksRead.reason;
const corpusLessons = lessonsRead.value;
const corpusBooks = booksRead.value;

describe("lost script: the corpus", () => {
  it("THE GATE: no lesson and no generated book has a '?' standing in for a word", () => {
    const lessons = corpusLessons;
    const books = corpusBooks;
    const report = measureLostScriptBodies(lessons, books);
    // Named rather than counted, so whoever breaks this knows which file to open.
    expect(report.findings.map((f) => `${f.where}:${f.line} [${f.rule}] ${f.excerpt}`)).toEqual([]);
    expect(lessons.length).toBeGreaterThan(1_000);
    expect(books.length).toBeGreaterThan(100);
  });

  it("is not vacuous: the same corpus plus one damaged line fires once", () => {
    const lessons = [...corpusLessons, lesson("[PAUSE 15s] Say ??? and tap all three morae.")];
    expect(measureLostScriptBodies(lessons).summary.sourceFindings).toBe(1);
  });
});
