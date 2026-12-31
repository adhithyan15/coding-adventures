import assert from "node:assert/strict";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  defaultCurriculumRoot,
  forEachTrackLessonsAsync,
  loadModalityManifestAsync,
} from "../src/loader.js";
import { runModalityManifestAsync } from "../src/modality-cli.js";
import {
  buildModalityManifest,
  mergeModalityManifests,
  type ModalityManifest,
} from "../src/modality-manifest.js";

// Derive and read the two immutable corpus manifests once. These use
// independent paths: lesson ASTs for the first and committed owners for
// the second. The end-to-end CLI check still does all its own reading.
async function buildCorpusFixture() {
  const realLessonFacts: Array<{ lessonId: string; language: string; type: string }> = [];
  const trackManifests: ModalityManifest[] = [];
  await forEachTrackLessonsAsync(defaultCurriculumRoot(), (_language, lessons) => {
    if (lessons.length === 0) return;
    trackManifests.push(buildModalityManifest(lessons));
    for (const lesson of lessons) {
      realLessonFacts.push({
        lessonId: lesson.realization.lessonId,
        language: lesson.language,
        type: lesson.realization.type,
      });
    }
  });
  return { realLessonFacts, realManifest: mergeModalityManifests(trackManifests) };
}

const [derived, committed] = await Promise.allSettled([
  buildCorpusFixture(),
  loadModalityManifestAsync(),
]);
if (derived.status === "rejected") throw derived.reason;
if (committed.status === "rejected") throw committed.reason;
const { realLessonFacts, realManifest } = derived.value;
const committedManifest = committed.value;

afterEach(() => vi.restoreAllMocks());

// ---------------------------------------------------------------------------
// The real corpus
// ---------------------------------------------------------------------------

describe("the script strand is declared, not inferred", () => {
  // A spoken-only edition has to know which lessons are writing lessons. `type: writing`
  // already implies it, but a book target should not have to know that `type` doubles as
  // a strand marker, so writing lessons declare `delivery: script` outright and the
  // manifest carries it.
  //
  // Every assertion below runs through `buildModalityManifest`, not the frontmatter,
  // because the manifest is what a consumer reads. Reading `lesson.frontmatter.delivery`
  // here would pass even if the export were deleted or wired to the wrong field.
  const built = () => realManifest;

  it("never marks a lesson that is not a writing lesson, in any track", () => {
    const type = new Map(realLessonFacts.map((lesson) => [lesson.lessonId, lesson.type]));
    const misapplied = realManifest.lessons.filter((entry) => entry.delivery !== undefined)
      .filter((entry) => type.get(entry.id) !== "writing")
      .map((entry) => entry.id);
    expect(misapplied).toEqual([]);

    // `delivery` stays a two-state field: "script", or absent. A typo like `sript`
    // reaches the published manifest unchallenged otherwise — nothing in validate.ts
    // constrains it.
    const values = new Set(
      built()
        .lessons.map((entry) => entry.delivery)
        .filter((value) => value !== undefined),
    );
    expect([...values]).toEqual(["script"]);
  });

  it("covers every writing lesson of every track that has adopted it", () => {
    const lessons = realLessonFacts;
    const manifest = realManifest;
    const marked = manifest.lessons.filter((entry) => entry.delivery === "script");
    expect(marked.length).toBeGreaterThan(0);

    const language = new Map(lessons.map((lesson) => [lesson.lessonId, lesson.language]));
    const adopted = new Set(marked.map((entry) => language.get(entry.id)));
    for (const track of adopted) {
      const writing = lessons
        .filter((lesson) => lesson.language === track && lesson.type === "writing")
        .map((lesson) => lesson.lessonId)
        .sort();
      const declared = marked
        .filter((entry) => language.get(entry.id) === track)
        .map((entry) => entry.id)
        .sort();
      expect(declared).toEqual(writing);
      // Guard the vacuous case per track, not just globally: a track that adopted the
      // marker and then lost every one of it would otherwise drop out of `adopted`.
      expect(declared.length).toBeGreaterThan(0);
    }
  });

  it("carries the marker into the committed manifest, not just a freshly built one", () => {
    const fresh = built().lessons.filter((entry) => entry.delivery === "script").map((e) => e.id);
    const committedRows = committedManifest
      .lessons.filter((entry) => entry.delivery === "script")
      .map((entry) => entry.id);
    expect(fresh.length).toBeGreaterThan(0);
    expect(committedRows.sort()).toEqual([...fresh].sort());
    // Absent, not empty, on everything else — the manifest's house rule for optionals.
    expect(committedManifest.lessons.filter((entry) => "delivery" in entry).length).toBe(
      fresh.length,
    );
  });
});

describe("corpus regression", () => {
  it("never lets the core answer be stronger than the whole-lesson one", () => {
    // The structural invariant. `coreModality` is derived from a SUBSET of the blocks,
    // so it can only ever be weaker or equal. If this ever fails, the derivation has a
    // bug that would hand a driver a lesson needing a pen.
    const order = { voice: 0, sight: 1, pen: 2 } as const;
    for (const row of realManifest.lessons) {
      expect(order[row.coreModality]).toBeLessThanOrEqual(order[row.modality]);
      if (row.coreDrivable) expect(row.coreModality).toBe("voice");
    }
  });

  // Exact corpus state is checked per language in tests/corpus/*.test.ts.
  // This shared file keeps only size-independent manifest invariants.
  it("keeps every rollup internally consistent", () => {
    const manifest = realManifest;
    expect(manifest.summary.totalLessons).toBe(manifest.lessons.length);
    // Index the manifest once. Looking each drivable id up with
    // `manifest.lessons.find` scanned all ~1,400 entries per id, which made this
    // check quadratic in the corpus and pushed it past the 30s budget under
    // full-suite load on CI; a Map keeps it linear without changing what it checks.
    const byId = new Map(manifest.lessons.map((entry) => [entry.id, entry]));
    let trackLessons = 0;
    for (const track of manifest.tracks) {
      expect(track.voice + track.sight + track.pen).toBe(track.lessonCount);
      trackLessons += track.lessonCount;
      for (const chapter of track.chapters) {
        expect(chapter.voice + chapter.sight + chapter.pen).toBe(chapter.lessonCount);
        expect(chapter.drivableLessonIds).toHaveLength(chapter.drivablePrefix);
        expect(chapter.drivablePrefix).toBeLessThanOrEqual(chapter.lessonCount);
        expect(chapter.drivable).toBe(chapter.drivablePrefix === chapter.lessonCount);
        for (const id of chapter.drivableLessonIds) {
          expect(byId.get(id)?.drivable).toBe(true);
        }
      }
    }
    expect(trackLessons).toBe(manifest.summary.totalLessons);
    expect(manifest.lessons.filter((entry) => entry.drivable)).toHaveLength(
      manifest.summary.drivableLessons,
    );
  });

  // An end-to-end `--check` makes the CLI parse the whole corpus itself, which is
  // the path under test, so the shared parse above cannot absorb it. It keeps a
  // file-local integration budget, like narration-cli's "is in sync" gate: under
  // full-suite parallel load on CI it measured 35.3s against the 30s default.
  it("keeps the committed manifest in step with the lessons", { timeout: 60_000 }, async () => {
    // The gate itself, run against the real curriculum. If this fails, run
    // `npm run generate:modality` and commit the result — exactly what CI will say.
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
    expect(await runModalityManifestAsync(["--check"])).toBe(0);
    // The read-back half: what a consumer loads from those files equals what the
    // lessons derive. `--check` only reads, so the shared read is the same bytes a
    // fresh read after it would see.
    assert.deepStrictEqual(committedManifest, realManifest);
  });

  it("carries no unexplained overrides", () => {
    expect(realManifest.findings).toEqual([]);
  });
});
