import { afterEach, describe, expect, it } from "vitest";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defaultCurriculumRoot, loadChapterPolicy, loadEverything } from "../src/loader.js";
import { parseLesson } from "../src/parse.js";
import { measureRamp } from "../src/ramp.js";
import { buildCurriculumGapReport, renderCurriculumGapReport } from "../src/report.js";
import type { ChapterPolicy, LanguageRegistry } from "../src/types.js";

const policy: ChapterPolicy = {
  version: 1, payoffRepresentativeness: 0.5, maxNewAtomsPerLesson: 3,
  maxNewAtomsPerChapter: 12, maxNewLettersPerScriptSegment: 1,
  minLessonsBetweenScriptSegments: 2,
};
function lesson(id: string, sequence: number, units?: string[], stage = "recognition", language = "punjabi") {
  const atoms = (units ?? []).map((_, index) => `SCRIPT-${id}-${index}`);
  const declaration = units === undefined ? "" :
    `script_units: [${units.join(", ")}]\nscript_unit_atoms: [${atoms.join(", ")}]\nscript_instruction_stage: ${stage}\n`;
  return parseLesson(`---\nschema_version: 2\nid: ${id}\nchapter: 1\nsequence: ${sequence}\n` +
    `type: writing\ndelivery: script\nintroduces:\n  knowledge: [${atoms.join(", ")}]\n${declaration}---\n` +
    `# ${id}\n\n## Script\n${(units ?? ["ਮ"]).join(" ")}\n`, language);
}
const measure = (lessons: ReturnType<typeof lesson>[], config = policy) => measureRamp(lessons, config).scriptPace;

describe("explicit script instruction pace through the canonical ramp", () => {
  it("counts declared units, including multi-code-point units, separately from exposure", () => {
    const segment = lesson("PA-UNIT", 1000, ["क्ष"]);
    const exposure = lesson("PA-EXPOSURE", 1);
    exposure.frontmatter.delivery = "voice";
    exposure.realization.type = "word";
    exposure.body = "ਮ ਰ ੇ क्ष";
    const report = measure([segment, exposure]);
    expect(report.lessons[0]).toMatchObject({ units: ["क्ष"], newUnits: ["क्ष"], aboveUnitBudget: false });
    expect(report.summary.unmeasuredSegments).toBe(0);
  });

  it("counts intervening lessons rather than sequence-number gaps, in canonical order", () => {
    const first = lesson("PA-FIRST", 1, ["ਮ"]);
    const second = lesson("PA-SECOND", 10000, ["ਰ"]);
    expect(measure([second, first]).lessons[1]).toMatchObject({
      previousIntroduction: "PA-FIRST", interveningLessons: 0, belowSpacingBudget: true,
    });
    const middle = [lesson("PA-REVIEW-A", 2, []), lesson("PA-REVIEW-B", 3, [])];
    expect(measure([second, ...middle, first]).lessons.at(-1)).toMatchObject({
      previousIntroduction: "PA-FIRST", interveningLessons: 2, belowSpacingBudget: false,
    });
  });

  it("does not charge reused or canonically equivalent signs again", () => {
    const report = measure([lesson("PA-FIRST", 1, ["e\u0301"]), lesson("PA-AGAIN", 2, ["é"]), lesson("PA-NEXT", 3, ["ਰ"])]);
    expect(report.lessons[1]).toMatchObject({ newUnits: [], previousIntroduction: null, belowSpacingBudget: false });
    expect(report.lessons[2]).toMatchObject({ previousIntroduction: "PA-FIRST", interveningLessons: 1 });
  });

  it.each(["recognition", "modelled-formation", "independent-formation"])("retains %s as an author claim", (stage) => {
    expect(measure([lesson("PA-STAGE", 1, ["ਮ"], stage)]).lessons[0]!.stage).toBe(stage);
  });

  it("responds to both policy knobs without changing the exposure measurement", () => {
    const lessons = [lesson("PA-FIRST", 1, ["ਮ", "ਰ"]), lesson("PA-SECOND", 2, ["ੇ"])];
    const normal = measureRamp(lessons, policy);
    const changed = measureRamp(lessons, { ...policy, maxNewLettersPerScriptSegment: 3, minLessonsBetweenScriptSegments: 0 });
    expect(normal.scriptPace.summary).toMatchObject({ unitViolations: 1, spacingViolations: 1 });
    expect(changed.scriptPace.summary).toMatchObject({ unitViolations: 0, spacingViolations: 0 });
    expect(normal.script).toEqual(changed.script);
  });

  it("keeps exact missing declarations and missing policy unmeasured", () => {
    const unknown = lesson("PA-UNKNOWN", 1);
    expect(measure([unknown]).tracks[0]).toMatchObject({ status: "unmeasured", unmeasuredLessonIds: ["PA-UNKNOWN"] });
    const old = { ...policy };
    delete old.maxNewLettersPerScriptSegment;
    delete old.minLessonsBetweenScriptSegments;
    const historical = measure([lesson("PA-KNOWN", 1, ["ਮ"])], old);
    expect(historical.tracks[0]!.status).toBe("unmeasured");
    expect(historical.lessons[0]).toMatchObject({ aboveUnitBudget: null, belowSpacingBudget: null });
    expect(measure([]).summary.measuredSegments).toBe(0);
  });

  it("does not declare a track with no script segments clean, or mix track frontiers", () => {
    const plain = lesson("PA-PLAIN", 1);
    plain.frontmatter.delivery = "voice";
    plain.realization.type = "word";
    expect(measure([plain]).tracks[0]!.status).toBe("unmeasured");
    const separate = measure([lesson("PA-ONE", 1, ["ਮ"]), lesson("HI-ONE", 1, ["ਮ"], "recognition", "hindi")]);
    expect(separate.lessons.map((item) => item.newUnits)).toEqual([["ਮ"], ["ਮ"]]);
  });

  it.each([
    { script_units: "ਮ" },
    { script_unit_atoms: [] },
    { script_instruction_stage: "tracing-is-independent" },
    { script_units: ["ਮ", "ਮ"], script_unit_atoms: ["SCRIPT-PA-BAD-0", "SCRIPT-PA-BAD-0"] },
    { script_units: [" "] },
    { script_units: ["ਰ"] },
    { script_unit_atoms: ["UNDECLARED"] },
  ])("refuses malformed declarations rather than printing zero debt: %j", (override) => {
    const bad = lesson("PA-BAD", 1, ["ਮ"]);
    Object.assign(bad.frontmatter, override);
    expect(() => measure([bad])).toThrow(/PA-BAD: invalid script instruction/);
  });

  it("exposes the real Punjabi three-sign witness in the actual corpus and text/JSON report", () => {
    const source = readFileSync(join(defaultCurriculumRoot(), "punjabi/lessons/PA-S02-mamma-rara-lava.md"), "utf8");
    const witness = parseLesson(source, "punjabi");
    const report = measure([witness]);
    expect(report.lessons[0]).toMatchObject({
      lessonId: "PA-S02-mamma-rara-lava", newUnits: ["ਮ", "ਰ", "ੇ"], stage: "recognition", aboveUnitBudget: true,
    });
    const registry: LanguageRegistry = { version: 1, languages: [{ id: "punjabi", name: "Punjabi", family: "Test", script: "gurmukhi", status: "active", bridges: [] }] };
    const gap = buildCurriculumGapReport({ registry, lessons: [witness], books: { books: [] }, chapterPolicy: policy });
    expect(gap.ramp!.scriptPace).toEqual(report);
    expect(renderCurriculumGapReport(gap)).toContain("script instruction pace: 1 unit-budget violations");
  });

  // The same witness, seen through the WHOLE corpus: this loads and ramps every
  // lesson in every track, so like the package's other corpus-wide cases it
  // states its own budget instead of borrowing the 30s default (see
  // vitest.config.ts).  It used to share one test with the single-lesson checks
  // above, and on a loaded macOS runner the pair ran past 30s.
  it("finds that witness as the corpus's only measured segment and only unit violation", () => {
    const all = measureRamp(loadEverything().lessons, loadChapterPolicy()).scriptPace;
    expect(all.summary.measuredSegments).toBe(1);
    expect(all.summary.unitViolations).toBe(1);
    expect(all.summary.unmeasuredSegments).toBeGreaterThan(0);
    expect(all.tracks.every((track) => track.status === "unmeasured")).toBe(true);
  }, 120_000);
});

describe("actual policy-loader instruction budgets", () => {
  const temporary: string[] = [];
  afterEach(() => { for (const root of temporary.splice(0)) rmSync(root, { recursive: true, force: true }); });
  it.each(["maxNewLettersPerScriptSegment", "minLessonsBetweenScriptSegments"] as const)("validates %s", (key) => {
    const root = mkdtempSync(join(tmpdir(), "hl-script-pace-"));
    temporary.push(root);
    mkdirSync(join(root, "core"));
    const path = join(root, "core/chapter-policy.json");
    for (const invalid of ["invalid", -1, 0.5, null, {}, true]) {
      writeFileSync(path, JSON.stringify({ ...policy, [key]: invalid }));
      expect(() => loadChapterPolicy(root)).toThrow(key);
    }
    writeFileSync(path, JSON.stringify(policy).replace(`"${key}":${policy[key]}`, `"${key}":1e999`));
    expect(() => loadChapterPolicy(root)).toThrow(key);
    writeFileSync(path, JSON.stringify({ ...policy, [key]: 0 }));
    expect(loadChapterPolicy(root)[key]).toBe(0);
  });
});
