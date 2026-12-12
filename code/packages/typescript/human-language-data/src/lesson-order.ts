import type { ParsedLesson } from "./parse.js";

/** One reading order for continuity, glyph exposure and explicit instruction.
 * Sequence numbers are ordering keys, not elapsed lesson counts. Missing
 * chapters/sequences sort last; the ID makes ties deterministic.
 */
export function readingOrder(a: ParsedLesson, b: ParsedLesson): number {
  const chapter = (lesson: ParsedLesson) =>
    typeof lesson.realization.chapter === "number" && Number.isFinite(lesson.realization.chapter)
      ? lesson.realization.chapter
      : Number.MAX_SAFE_INTEGER;
  const sequence = (lesson: ParsedLesson) => {
    const raw = lesson.frontmatter.sequence;
    const value = typeof raw === "number" ? raw : Number(raw);
    return Number.isFinite(value) ? value : Number.MAX_SAFE_INTEGER;
  };
  return chapter(a) - chapter(b) || sequence(a) - sequence(b) ||
    a.realization.lessonId.localeCompare(b.realization.lessonId);
}
