import { describe, expect, it } from "vitest";
import {
  buildCompletionPlan,
  CERTIFIABLE_LEVELS,
  TASK_SHAPE_LEVELS,
  renderCompletionPlan,
  type CompletionPlanInput,
} from "../src/completion-plan.js";
import { LEVEL_VOCABULARY, type LevelGateReport } from "../src/level-gate.js";
import type { ScriptClosureReport, TrackClosure } from "../src/script-closure.js";
import type { CefrLevel } from "../src/levels.js";
import type { WritingStageReport } from "../src/writing-stages.js";

// A two-track fixture is enough to pin every ordering rule, and it keeps these
// tests off the corpus — which is the point of `buildCompletionPlan` being pure
// over report data rather than reading the filesystem itself.
function gate(
  tracks: {
    language: string;
    inProgressAt: CefrLevel | null;
    vocabulary?: number;
    blockers?: LevelGateReport["tracks"][number]["blockers"];
  }[],
): LevelGateReport {
  return {
    vocabularyTargets: LEVEL_VOCABULARY,
    tracks: tracks.map((track) => ({
      language: track.language,
      touches: null,
      attained: null,
      inProgressAt: track.inProgressAt,
      blockers: track.blockers ?? [],
      vocabulary: track.vocabulary ?? 0,
    })),
    summary: {
      tracksOverstating: 0,
      tracksWithAnyLevel: 0,
      attainedByLevel: { "pre-A1": 0, A1: 0, A2: 0, B1: 0, B2: 0, C1: 0, C2: 0 },
    },
  };
}

function closure(tracks: Partial<TrackClosure>[]): ScriptClosureReport {
  return {
    tracks: tracks.map((track) => ({
      language: track.language ?? "x",
      script: track.script ?? "devanagari",
      lessonCount: 0,
      scriptLessons: 0,
      taughtGlyphs: 0,
      shownGlyphs: 0,
      neverTaughtGlyphs: track.neverTaughtGlyphs ?? 0,
      violations: track.violations ?? 0,
      exposureOnly: 0,
      exposureExemptedGlyphs: 0,
      headwordsWithoutRomanization: 0,
    })),
    violations: [],
    unknownScriptTracks: [],
    summary: {
      tracksWithScript: tracks.length,
      tracksTeachingNothing: 0,
      violations: 0,
      exposureOnly: 0,
      exposureExemptedGlyphs: 0,
      headwordsWithoutRomanization: 0,
      tracksWithUnknownScript: 0,
    },
  };
}

const vocabularyBlocker = (short: number) =>
  [{ criterion: "vocabulary" as const, detail: `teaches ${300 - short} against 300`, shortfall: short }];

function plan(input: Partial<CompletionPlanInput> & Pick<CompletionPlanInput, "levelGate">) {
  const taskShapes = input.levelGate.tracks.flatMap((track) =>
    TASK_SHAPE_LEVELS.map((level) => ({ language: track.language, level })),
  );
  return buildCompletionPlan({
    scriptClosure: closure([]),
    inventories: [],
    // Most tests below isolate the older families. A fixture contract means
    // "assessment is not the variable under test", not that the real corpus has
    // paid this debt.
    assessmentContracts: input.levelGate.tracks.map((track) => track.language),
    assessmentPrerequisites: [],
    // Older-family fixtures are explicitly human-measured so unknown status
    // does not distract from the family each case is isolating.
    humanValidation: input.levelGate.tracks.flatMap((track) => TASK_SHAPE_LEVELS.map((level) => ({
      language: track.language, level, requiredMocks: 2, validatedMocks: 2, missingMocks: [],
    }))),
    taskShapes,
    ...input,
  });
}

describe("completion plan", () => {
  it("puts a missing pass-ready assessment contract ahead of proxy coverage", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1", blockers: vocabularyBlocker(250) }]),
      assessmentContracts: [],
      assessmentPrerequisites: [{ language: "alpha", missing: [] }],
    });
    expect(built.head[0]).toMatchObject({
      id: "assessment-contract/alpha",
      kind: "assessment-contract",
      language: "alpha",
    });
    expect(built.head[0]?.goal).toContain("independent reading, listening, writing and speaking passes");
  });

  it("keeps an artifact-blocked contract in the projection but queues its concrete prerequisite", () => {
    const built = plan({
      levelGate: gate([{ language: "italian", inProgressAt: "pre-A1" }]),
      assessmentContracts: [],
      assessmentPrerequisites: [{
        language: "italian",
        missing: ["task-shapes/a2.json", "mocks/a1/rubric.md", "mocks/a1/mock-1-answer-key.md"],
      }],
      taskShapes: [{ language: "italian", level: "pre-A1" }],
    });
    expect(built.head[0]).toMatchObject({ id: "task-shape/italian/A1" });
    expect(built.head.some((item) => item.kind === "assessment-contract")).toBe(false);
    expect(built.blocked).toEqual([expect.objectContaining({
      id: "assessment-contract/italian",
      blockedBy: ["task-shapes/a2.json", "mocks/a1/rubric.md", "mocks/a1/mock-1-answer-key.md"],
    })]);
    expect(built.projection.find((entry) => entry.kind === "assessment-contract")?.items).toBe(1);
    expect(built.summary.itemsOutstanding).toBeGreaterThan(built.summary.itemsInHead);
  });

  it("fails closed when a caller omits a track's prerequisite measurement", () => {
    const built = plan({
      levelGate: gate([{ language: "italian", inProgressAt: "pre-A1" }]),
      assessmentContracts: [],
    });
    expect(built.head.some((item) => item.id === "assessment-contract/italian")).toBe(false);
    expect(built.blocked[0]?.blockedBy).toContain("assessment artifact prerequisites not measured");
  });

  it("suppresses the assessment item only for a validated contracted track", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1" }]),
      assessmentContracts: ["alpha"],
    });
    expect(built.head.some((item) => item.kind === "assessment-contract")).toBe(false);
    expect(built.projection.find((entry) => entry.kind === "assessment-contract")?.items).toBe(0);
  });

  it("queues cumulative writing proof before downstream content and projects every missing stage", () => {
    const writingStages = {
      stages: [{ id: "observe-trace", firstRequiredAt: "pre-A1", prerequisites: [] }],
      tracks: [{
        language: "alpha",
        evidence: [],
        validEvidence: [],
        defects: [],
        levels: [{
          level: "pre-A1",
          requiredStages: ["observe-trace"],
          evidencedStages: [],
          missingStages: ["observe-trace"],
          complete: false,
        }],
      }],
      summary: {
        tracks: 1,
        tracksWithAnyEvidence: 0,
        tracksCompleteAtPreA1: 0,
        evidenceBlocks: 0,
        invalidEvidenceBlocks: 0,
        missingTrackLevelStages: 1,
      },
    } satisfies WritingStageReport;
    const built = plan({
      levelGate: gate([{
        language: "alpha",
        inProgressAt: "pre-A1",
        blockers: [
          { criterion: "writing-stage", detail: "observe-trace is unproved", shortfall: 1 },
          ...vocabularyBlocker(250),
        ],
      }]),
      writingStages,
    });
    expect(built.head[0]).toMatchObject({
      id: "writing-stage/alpha/pre-A1",
      kind: "writing-stage",
      outstanding: 1,
      tranches: 1,
    });
    expect(built.projection.find((entry) => entry.kind === "writing-stage")).toMatchObject({
      items: 1,
    });
  });

  it("queues a sourced four-skill task shape and removes exactly one completed pair", () => {
    const levelGate = gate([{ language: "alpha", inProgressAt: "A1" }]);
    const missing = plan({ levelGate, taskShapes: [] });
    expect(missing.head[0]).toMatchObject({
      id: "task-shape/alpha/A1",
      kind: "task-shape",
      language: "alpha",
    });
    expect(missing.projection.find((entry) => entry.kind === "task-shape")?.items).toBe(7);

    const withA1 = plan({ levelGate, taskShapes: [{ language: "alpha", level: "A1" }] });
    expect(withA1.head.some((item) => item.id === "task-shape/alpha/A1")).toBe(false);
    expect(withA1.head.some((item) => item.id === "task-shape/alpha/A2")).toBe(true);
    expect(withA1.projection.find((entry) => entry.kind === "task-shape")?.items).toBe(6);
  });

  it("queues the earliest human-validation deficit and closes it without hiding later rungs", () => {
    const levelGate = gate([{ language: "alpha", inProgressAt: "pre-A1" }]);
    const humanValidation = [
      {
        language: "alpha",
        level: "pre-A1" as const,
        requiredMocks: 2,
        validatedMocks: 1,
        missingMocks: ["pre-a1-mock-2"],
      },
      {
        language: "alpha",
        level: "A1" as const,
        requiredMocks: 2,
        validatedMocks: 0,
        missingMocks: ["a1-mock-1", "a1-mock-2"],
      },
    ];
    const mockAssessments = ["pre-A1", "A1"].map((level) => ({
      language: "alpha", level: level as CefrLevel, requiredMocks: 2, completeMocks: 2, missingMocks: [], blockedBy: [],
      forms: (level === "pre-A1" ? ["pre-a1-mock-2"] : ["a1-mock-1", "a1-mock-2"])
        .map((id) => ({ id, complete: true, blockedBy: [] })),
    }));
    const args = { levelGate, humanValidation, mockAssessments, ceiling: "A1" as const };
    const missing = plan(args);
    expect(missing.head[0]).toMatchObject({
      id: "human-validation/alpha/pre-A1",
      kind: "human-validation",
      outstanding: 1,
      tranches: 1,
    });
    expect(missing.projection.find((entry) => entry.kind === "human-validation")).toMatchObject({
      items: 2,
    });

    humanValidation[0] = { ...humanValidation[0]!, validatedMocks: 2, missingMocks: [] };
    const partial = plan(args);
    expect(partial.head.some((item) => item.id === "human-validation/alpha/pre-A1")).toBe(false);
    expect(partial.head.some((item) => item.id === "human-validation/alpha/A1")).toBe(true);

    humanValidation[1] = { ...humanValidation[1]!, validatedMocks: 2, missingMocks: [] };
    const complete = plan(args);
    expect(complete.head.some((item) => item.kind === "human-validation")).toBe(false);
    expect(complete.projection.find((entry) => entry.kind === "human-validation")?.items).toBe(0);
  });

  it("keeps missing full-mock evidence and its task-shape prerequisite on the queue", () => {
    const levelGate = gate([{ language: "alpha", inProgressAt: "pre-A1" }]);
    const mockAssessments = [
      { language: "alpha", level: "pre-A1" as const, requiredMocks: 2, completeMocks: 0,
        missingMocks: ["mock-1", "mock-2"], blockedBy: ["task-shape/alpha/pre-A1"] },
      { language: "alpha", level: "A1" as const, requiredMocks: 2, completeMocks: 1,
        missingMocks: ["mock-2"], blockedBy: [] },
    ];
    const missing = plan({ levelGate, mockAssessments });
    expect(missing.blocked.find((item) => item.id === "mock-assessment/alpha/pre-A1")).toMatchObject({
      id: "mock-assessment/alpha/pre-A1", outstanding: 2,
      blockedBy: ["task-shape/alpha/pre-A1"],
    });
    expect(missing.projection.find((entry) => entry.kind === "mock-assessment")?.items).toBe(2);

    mockAssessments[0] = { ...mockAssessments[0]!, completeMocks: 2, missingMocks: [], blockedBy: [] };
    const partial = plan({ levelGate, mockAssessments });
    expect(partial.head.some((item) => item.id === "mock-assessment/alpha/pre-A1")).toBe(false);
    expect(partial.head.some((item) => item.id === "mock-assessment/alpha/A1")).toBe(true);

    const advancedGate = gate([{ language: "alpha", inProgressAt: "A2" }]);
    expect(plan({ levelGate: advancedGate, mockAssessments }).head).toContainEqual(
      expect.objectContaining({ id: "mock-assessment/alpha/A1" }),
    );

    const finishedGate = gate([{ language: "alpha", inProgressAt: null }]);
    expect(plan({ levelGate: finishedGate, mockAssessments }).head).toContainEqual(
      expect.objectContaining({ id: "mock-assessment/alpha/A1" }),
    );
  });

  it("measures pre-A1 task shapes without inventing a pre-A1 exam inventory", () => {
    const levelGate = gate([{ language: "alpha", inProgressAt: "pre-A1" }]);
    const missing = plan({ levelGate, taskShapes: [] });
    expect(missing.head[0]).toMatchObject({
      id: "task-shape/alpha/pre-A1",
      kind: "task-shape",
      level: "pre-A1",
    });
    expect(missing.head.some((item) => item.id === "exam-inventory/alpha/pre-A1")).toBe(false);
    expect(missing.projection.find((entry) => entry.kind === "task-shape")?.items).toBe(7);
    expect(missing.projection.find((entry) => entry.kind === "exam-inventory")?.items).toBe(6);

    const present = plan({
      levelGate,
      taskShapes: [{ language: "alpha", level: "pre-A1" }],
    });
    expect(present.head.some((item) => item.id === "task-shape/alpha/pre-A1")).toBe(false);
    expect(present.head.some((item) => item.id === "task-shape/alpha/A1")).toBe(true);
    expect(present.projection.find((entry) => entry.kind === "task-shape")?.items).toBe(6);

    const duplicate = plan({
      levelGate,
      taskShapes: [
        { language: "alpha", level: "pre-A1" },
        { language: "alpha", level: "pre-A1" },
      ],
    });
    expect(duplicate.projection.find((entry) => entry.kind === "task-shape")?.items).toBe(6);
  });

  it("moves every track once before any track moves twice", () => {
    // Three tracks, each with two items. A flat sort by family would emit all
    // three script items and only then the vocabulary ones; the rotation must
    // emit one item per language first. This is the regression the round-robin
    // exists for.
    const built = plan({
      levelGate: gate([
        { language: "alpha", inProgressAt: "pre-A1", blockers: vocabularyBlocker(100) },
        { language: "beta", inProgressAt: "pre-A1", blockers: vocabularyBlocker(200) },
        { language: "gamma", inProgressAt: "pre-A1", blockers: vocabularyBlocker(150) },
      ]),
      scriptClosure: closure([
        { language: "alpha", neverTaughtGlyphs: 10 },
        { language: "beta", neverTaughtGlyphs: 10 },
        { language: "gamma", neverTaughtGlyphs: 10 },
      ]),
    });
    expect(built.head.slice(0, 3).map((item) => item.language)).toEqual(["beta", "gamma", "alpha"]);
    expect(built.head.slice(0, 3).every((item) => item.kind === "script-closure")).toBe(true);
    expect(built.head.slice(3, 6).map((item) => item.language)).toEqual(["beta", "gamma", "alpha"]);
  });

  it("orders tracks furthest-behind first", () => {
    const built = plan({
      levelGate: gate([
        { language: "ahead", inProgressAt: "pre-A1", blockers: vocabularyBlocker(20) },
        { language: "behind", inProgressAt: "pre-A1", blockers: vocabularyBlocker(280) },
      ]),
    });
    expect(built.head.slice(0, 2).map((item) => item.language)).toEqual(["behind", "ahead"]);
  });

  it("puts a lower rung ahead of a higher one, in any track", () => {
    const built = plan({
      levelGate: gate([
        { language: "climbing", inProgressAt: "A2", blockers: vocabularyBlocker(900) },
        { language: "floor", inProgressAt: "pre-A1", blockers: vocabularyBlocker(10) },
      ]),
    });
    expect(built.head[0]?.language).toBe("floor");
  });

  it("demotes an inventory for a rung the track has not reached", () => {
    // pre-A1 is not certifiable, so this track's inventory item is for A1 —
    // lookahead. It must sort behind the track's own floor work.
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1", blockers: vocabularyBlocker(250) }]),
    });
    expect(built.head.map((item) => item.kind)).toEqual(["vocabulary", "exam-inventory"]);
  });

  it("promotes the inventory to first once the track stands on that rung", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "A1", blockers: vocabularyBlocker(250) }]),
    });
    expect(built.head[0]?.kind).toBe("exam-inventory");
    expect(built.head[0]?.id).toBe("exam-inventory/alpha/A1");
  });

  it("rolls past an inventory that already exists to the next unwritten one", () => {
    // Spanish is the live case: it HAS an A1 inventory, so asking it for A1
    // again would be busywork. The queue must name the next rung with no target
    // written down, which is what keeps the climb always aimed at something
    // external.
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "A1" }]),
      inventories: [{ language: "alpha", level: "A1" }],
    });
    expect(built.head.map((item) => item.id)).toEqual(["exam-inventory/alpha/A2"]);
  });

  it("keeps a partial inventory in the queue while preserving its measured points", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "A1" }]),
      partialInventories: [{ language: "alpha", level: "A1" }],
      examCoverage: [{ language: "alpha", level: "A1", enumerated: 10, covered: 6 }],
    });
    const item = built.head.find((entry) => entry.id === "exam-inventory/alpha/A1");
    expect(item?.goal).toContain("complete the partial A1 assessment inventory");
    expect(built.head).toContainEqual(expect.objectContaining({ id: "exam-point/alpha/A1", outstanding: 4 }));
    expect(built.projection.find((entry) => entry.kind === "exam-inventory")).toMatchObject({
      items: 6,
      detail: expect.stringContaining("0 complete and 1 partial of 6"),
    });
  });

  it("asks for no inventory once every level up to the ceiling is written", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "A1" }]),
      inventories: CERTIFIABLE_LEVELS.map((level) => ({ language: "alpha", level })),
    });
    expect(built.head.filter((item) => item.kind === "exam-inventory")).toHaveLength(0);
  });

  it("counts a finished track as done and queues nothing for it", () => {
    const built = plan({ levelGate: gate([{ language: "alpha", inProgressAt: null }]) });
    expect(built.summary.tracksDone).toBe(1);
    expect(built.head).toHaveLength(0);
  });

  it("does not call a structurally finished track done while human evidence is missing", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: null }]),
      ceiling: "pre-A1",
      humanValidation: [{
        language: "alpha",
        level: "pre-A1",
        requiredMocks: 2,
        validatedMocks: 1,
        missingMocks: ["pre-a1-mock-2"],
      }],
      mockAssessments: [{
        language: "alpha", level: "pre-A1", requiredMocks: 2, completeMocks: 2, missingMocks: [], blockedBy: [],
        forms: [{ id: "pre-a1-mock-2", complete: true, blockedBy: [] }],
      }],
    });
    expect(built.summary.tracksDone).toBe(0);
    expect(built.head[0]).toMatchObject({
      id: "human-validation/alpha/pre-A1",
      level: "pre-A1",
      outstanding: 1,
    });
  });

  it("measures script work in glyphs to teach, not in lessons that break", () => {
    // Deleting the offending lessons would drop `violations` to zero without
    // teaching anybody a letter. The outstanding count must be the glyphs.
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1" }]),
      scriptClosure: closure([{ language: "alpha", neverTaughtGlyphs: 24, violations: 300 }]),
    });
    const item = built.head.find((entry) => entry.kind === "script-closure");
    expect(item?.outstanding).toBe(24);
    expect(item?.tranches).toBe(3);
  });

  it("respects the ceiling when projecting and when queueing", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "B2" }]),
      ceiling: "A2",
    });
    expect(built.summary.tracksDone).toBe(1);
    expect(built.ceiling).toBe("A2");
  });

  it("reports a non-projectable family as null rather than as zero", () => {
    // "Not projectable" and "nothing left to do" are opposite facts. A zero here
    // would read as the second.
    const built = plan({ levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1" }]) });
    const reinforcement = built.projection.find((entry) => entry.kind === "reinforcement");
    expect(reinforcement?.items).toBeNull();
  });

  it("projects vocabulary against the ceiling's cumulative target", () => {
    const built = plan({
      levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1", vocabulary: 100 }]),
      ceiling: "A1",
    });
    const vocabulary = built.projection.find((entry) => entry.kind === "vocabulary");
    // 600 at A1, holding 100, at 35 a tranche.
    expect(vocabulary?.items).toBe(Math.ceil(500 / 35));
  });

  it("excludes pre-A1 from the certifiable levels", () => {
    expect(CERTIFIABLE_LEVELS).not.toContain("pre-A1");
    expect(CERTIFIABLE_LEVELS).toHaveLength(6);
  });

  it("includes pre-A1 in the independently scored task-shape levels", () => {
    expect(TASK_SHAPE_LEVELS).toEqual(["pre-A1", "A1", "A2", "B1", "B2", "C1", "C2"]);
  });

  it("renders a head and a projection", () => {
    const text = renderCompletionPlan(
      plan({ levelGate: gate([{ language: "alpha", inProgressAt: "pre-A1", blockers: vocabularyBlocker(250) }]) }),
    ).join("\n");
    expect(text).toContain("Completion plan (HL15)");
    expect(text).toContain("alpha");
    expect(text).toContain("Projection to the ceiling");
  });
});

describe("exam points outrank vocabulary (HL-C226)", () => {
  const gateWith = (vocabShort: number) =>
    gate([{ language: "french", inProgressAt: "pre-A1", blockers: vocabularyBlocker(vocabShort) }]);

  it("puts the exam gap first when an inventory exists", () => {
    // The measurement this reordering was made against: French sits at pre-A1
    // with a 254-headword deficit, and 54 of its 74 A1 exam points have no
    // corresponding atom at all. Ranking vocabulary first recommended work that
    // cannot move the number the reader is graded on.
    const built = plan({
      levelGate: gateWith(254),
      inventories: [{ language: "french", level: "A1" }],
      examCoverage: [{ language: "french", level: "A1", enumerated: 74, covered: 20 }],
    });
    expect(built.head[0]).toMatchObject({ kind: "exam-point", language: "french", outstanding: 54 });
    expect(built.head.map((item) => item.kind)).toContain("vocabulary");
  });

  it("leaves vocabulary first for a track with NO inventory", () => {
    // Without an external list the headword count is the only measurement there
    // is, so the old ordering is still the right one.
    const built = plan({ levelGate: gateWith(254) });
    expect(built.head[0]!.kind).toBe("vocabulary");
  });

  it("emits nothing for an inventory that is fully covered", () => {
    const built = plan({
      levelGate: gateWith(254),
      inventories: [{ language: "french", level: "A1" }],
      examCoverage: [{ language: "french", level: "A1", enumerated: 74, covered: 74 }],
    });
    expect(built.head.filter((item) => item.kind === "exam-point")).toHaveLength(0);
  });

  it("ranks the exam gap at the track's IN-PROGRESS level, not the inventory's", () => {
    // Otherwise it sorts behind every pre-A1 item and the reordering does
    // nothing — an A1 inventory on a pre-A1 track is exactly the live case.
    const built = plan({
      levelGate: gateWith(254),
      inventories: [{ language: "french", level: "A1" }],
      examCoverage: [{ language: "french", level: "A1", enumerated: 74, covered: 20 }],
    });
    expect(built.head[0]!.level).toBe("pre-A1");
  });

  it("projects only over inventories that exist, and says so", () => {
    const built = plan({
      levelGate: gate([
        { language: "french", inProgressAt: "pre-A1" },
        { language: "tamil", inProgressAt: "pre-A1" },
      ]),
      inventories: [{ language: "french", level: "A1" }],
      examCoverage: [{ language: "french", level: "A1", enumerated: 74, covered: 20 }],
    });
    const projection = built.projection.find((entry) => entry.kind === "exam-point")!;
    expect(projection.items).toBe(Math.ceil(54 / 5));
    // The denominator is the honest part: guessing how many points the unwritten
    // inventories hold would be inventing a number.
    expect(projection.detail).toContain("1 track(s) cannot be measured");
  });

  it("still reports not-projectable when no inventory has been written", () => {
    const built = plan({ levelGate: gateWith(254) });
    expect(built.projection.find((entry) => entry.kind === "exam-point")!.items).toBeNull();
  });
});

describe("exact-form human-review dispatch (#20448)", () => {
  const form = (id: string, complete: boolean, blockedBy = complete ? [] : [`mock-evidence/alpha/B2/${id}`]) => ({ id, complete, blockedBy });
  function fixture(branch: CefrLevel | null) {
    return {
      levelGate: gate([{ language: "alpha", inProgressAt: branch }]),
      humanValidation: TASK_SHAPE_LEVELS.map((level) => ({
        language: "alpha", level, requiredMocks: 2, validatedMocks: level === "B2" ? 0 : 2,
        missingMocks: level === "B2" ? ["mock-1", "mock-2"] : [],
      })),
      mockAssessments: [{
        language: "alpha", level: "B2" as CefrLevel, requiredMocks: 2, completeMocks: 0,
        missingMocks: ["mock-1", "mock-2"], blockedBy: [],
        forms: [form("mock-1", false), form("mock-2", false)],
      }],
    };
  }
  for (const branch of ["B2", null] as const) {
    it(`blocks incomplete forms in the ${branch ?? "finished"} branch`, () => {
      const built = plan(fixture(branch));
      expect(built.head.filter((x) => x.kind === "human-validation")).toEqual([]);
      expect(built.blocked.find((x) => x.kind === "human-validation")).toMatchObject({
        id: "human-validation/alpha/B2/blocked", mockIds: ["mock-1", "mock-2"], outstanding: 2,
        blockedBy: ["mock-evidence/alpha/B2/mock-1", "mock-evidence/alpha/B2/mock-2"],
      });
      expect(built.summary.tracksDone).toBe(0);
    });
    it(`splits mixed readiness, including extra forms, in the ${branch ?? "finished"} branch`, () => {
      const args = fixture(branch);
      args.humanValidation.find((x) => x.level === "B2")!.missingMocks.push("extra");
      args.humanValidation.find((x) => x.level === "B2")!.requiredMocks = 3;
      args.mockAssessments[0] = { ...args.mockAssessments[0], completeMocks: 2, missingMocks: [],
        forms: [form("mock-1", true), form("mock-2", false), form("extra", true)] };
      const built = plan(args);
      expect(built.head.find((x) => x.kind === "human-validation")).toMatchObject({
        id: "human-validation/alpha/B2", mockIds: ["mock-1", "extra"], outstanding: 2,
      });
      expect(built.blocked.find((x) => x.kind === "human-validation")).toMatchObject({
        id: "human-validation/alpha/B2/blocked", mockIds: ["mock-2"], outstanding: 1,
      });
      const ids = [...built.head, ...built.blocked].map((x) => x.id);
      expect(new Set(ids).size).toBe(ids.length);
      expect(built.projection.find((x) => x.kind === "human-validation")?.detail).toContain("3 mock");
    });
  }
  it("retains an earlier eligible rung alongside later blocked forms", () => {
    const args = fixture("B2");
    args.humanValidation[0].missingMocks = ["early-1", "early-2"];
    args.humanValidation[0].validatedMocks = 0;
    args.mockAssessments.push({ language: "alpha", level: "pre-A1", requiredMocks: 2,
      completeMocks: 2, missingMocks: [], blockedBy: [], forms: [form("early-1", true), form("early-2", true)] });
    const built = plan(args);
    expect(built.head.find((x) => x.kind === "human-validation")).toMatchObject({
      id: "human-validation/alpha/pre-A1", level: "pre-A1", mockIds: ["early-1", "early-2"],
    });
    expect(built.blocked.find((x) => x.kind === "human-validation")?.id).toBe("human-validation/alpha/B2/blocked");
  });
  it("does not infer form readiness from aggregate counts", () => {
    const args = fixture(null);
    const { forms: _unmeasured, ...aggregate } = args.mockAssessments[0];
    const built = plan({ ...args, mockAssessments: [{ ...aggregate, completeMocks: 2, missingMocks: [] }] });
    expect(built.head.filter((x) => x.kind === "human-validation")).toEqual([]);
    expect(built.blocked.find((x) => x.kind === "human-validation")?.blockedBy)
      .toEqual(["mock-status/alpha/B2/mock-1", "mock-status/alpha/B2/mock-2"]);
  });
  it("preserves a teaching blocker despite a nominal complete flag", () => {
    const args = fixture(null);
    args.mockAssessments[0].forms = [form("mock-1", true, ["book-teaching/alpha/B2/frame"]), form("mock-2", true)];
    const built = plan(args);
    expect(built.head.find((x) => x.kind === "human-validation")?.mockIds).toEqual(["mock-2"]);
    expect(built.blocked.find((x) => x.kind === "human-validation")?.blockedBy).toEqual(["book-teaching/alpha/B2/frame"]);
  });
  for (const humanValidation of [undefined, []]) {
    it(`does not count unknown human status as done (${humanValidation})`, () => {
      const built = plan({ ...fixture(null), humanValidation });
      expect(built.summary.tracksDone).toBe(0);
      expect(built.projection.find((x) => x.kind === "human-validation")?.items).toBeNull();
      expect(built.blocked.find((x) => x.kind === "human-validation")).toMatchObject({
        id: "human-validation/alpha/status", blockedBy: expect.arrayContaining(["human-status/alpha/pre-A1"]),
      });
    });
  }
  it("keeps an omitted rung unmeasured", () => {
    const args = fixture(null);
    args.humanValidation = args.humanValidation.filter((x) => x.level !== "A1").map((x) => ({ ...x, missingMocks: [] }));
    const built = plan(args);
    expect(built.summary.tracksDone).toBe(0);
    expect(built.blocked.find((x) => x.kind === "human-validation")?.blockedBy).toEqual(["human-status/alpha/A1"]);
  });
});
