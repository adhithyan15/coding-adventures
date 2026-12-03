// A displayed glyph is not a taught sign. This report consumes explicit,
// source-backed author declarations; it never upgrades exposure or copying
// into independent writing. Legacy segments stay enumerable unknowns.
import type { ParsedLesson } from "./parse.js";
import type { ChapterPolicy } from "./types.js";
import { readingOrder } from "./lesson-order.js";

export type ScriptInstructionStage = "recognition" | "modelled-formation" | "independent-formation";
export interface ScriptPaceLesson {
  lessonId: string;
  language: string;
  units: string[];
  atoms: string[];
  stage: ScriptInstructionStage;
  newUnits: string[];
  previousIntroduction: string | null;
  interveningLessons: number | null;
  aboveUnitBudget: boolean | null;
  belowSpacingBudget: boolean | null;
}
export interface ScriptPaceReport {
  scope: "declared-script-and-writing-lessons";
  policy: { maxNewLettersPerScriptSegment: number | null; minLessonsBetweenScriptSegments: number | null };
  lessons: ScriptPaceLesson[];
  tracks: Array<{
    language: string;
    status: "measured" | "unmeasured";
    unmeasuredLessonIds: string[];
    measuredSegments: number;
  }>;
  summary: {
    measuredSegments: number;
    unmeasuredSegments: number;
    unitViolations: number;
    spacingViolations: number;
    unmeasuredTracks: number;
  };
}

const KEYS = ["script_units", "script_unit_atoms", "script_instruction_stage"] as const;
const STAGES = new Set<string>(["recognition", "modelled-formation", "independent-formation"]);

function declaration(lesson: ParsedLesson): { units: string[]; atoms: string[]; stage: ScriptInstructionStage } | null {
  const fm = lesson.frontmatter;
  if (!KEYS.some((key) => fm[key] !== undefined)) return null;
  const fail = (reason: string): never => {
    throw new Error(`${lesson.realization.lessonId}: invalid script instruction: ${reason}`);
  };
  const units = fm.script_units;
  const atoms = fm.script_unit_atoms;
  const stage = fm.script_instruction_stage;
  if (!Array.isArray(units) || !Array.isArray(atoms) || typeof stage !== "string" || !STAGES.has(stage)) {
    return fail("requires unit/atom lists and an explicit recognition/formation stage");
  }
  if (units.length !== atoms.length) return fail("each unit needs one aligned knowledge atom");
  const knowledge = new Set(["introduces.knowledge", "requires.knowledge", "practises.knowledge"]
    .flatMap((key) => Array.isArray(fm[key]) ? fm[key] as string[] : []));
  const normalized: string[] = [];
  const unique = new Set<string>();
  const body = lesson.body.normalize("NFC");
  for (let index = 0; index < units.length; index += 1) {
    const raw = units[index]!;
    const atom = atoms[index]!;
    if (typeof raw !== "string" || raw.trim() === "" || raw.trim() !== raw || typeof atom !== "string") {
      return fail("units and atoms must be nonempty strings");
    }
    const unit = raw.normalize("NFC");
    if (unique.has(unit)) return fail(`duplicate normalized unit ${unit}`);
    if (!body.includes(unit) || !knowledge.has(atom)) return fail(`unit ${unit} needs body and declared knowledge evidence`);
    normalized.push(unit);
    unique.add(unit);
  }
  return { units: normalized, atoms: [...atoms], stage: stage as ScriptInstructionStage };
}

/** Count first declared instruction and intervening lessons, never code points.
 * A track's "measured" status is limited to the declared-segment scope above;
 * it cannot detect instruction hidden in an ordinary untagged lesson.
 */
export function measureScriptPace(lessons: ParsedLesson[], policy: ChapterPolicy): ScriptPaceReport {
  const unitBudget = policy.maxNewLettersPerScriptSegment ?? null;
  const spacingBudget = policy.minLessonsBetweenScriptSegments ?? null;
  const report: ScriptPaceReport = {
    scope: "declared-script-and-writing-lessons",
    policy: { maxNewLettersPerScriptSegment: unitBudget, minLessonsBetweenScriptSegments: spacingBudget },
    lessons: [], tracks: [],
    summary: { measuredSegments: 0, unmeasuredSegments: 0, unitViolations: 0, spacingViolations: 0, unmeasuredTracks: 0 },
  };
  const groups = new Map<string, ParsedLesson[]>();
  for (const lesson of lessons) {
    const group = groups.get(lesson.language) ?? [];
    group.push(lesson);
    groups.set(lesson.language, group);
  }
  for (const [language, group] of [...groups].sort(([a], [b]) => a.localeCompare(b))) {
    const seen = new Set<string>();
    let previous: { id: string; index: number } | null = null;
    const unknown: string[] = [];
    let measured = 0;
    const ordered = [...group].sort(readingOrder);
    for (let index = 0; index < ordered.length; index += 1) {
      const lesson = ordered[index]!;
      const data = declaration(lesson);
      if (data === null) {
        if (lesson.frontmatter.delivery === "script" || lesson.realization.type === "writing") {
          unknown.push(lesson.realization.lessonId);
        }
        continue;
      }
      measured += 1;
      const newUnits = data.units.filter((unit) => !seen.has(unit));
      for (const unit of data.units) seen.add(unit);
      const interval = newUnits.length > 0 && previous !== null ? index - previous.index - 1 : null;
      const record: ScriptPaceLesson = {
        lessonId: lesson.realization.lessonId, language, ...data, newUnits,
        previousIntroduction: newUnits.length > 0 ? previous?.id ?? null : null,
        interveningLessons: interval,
        aboveUnitBudget: unitBudget === null ? null : newUnits.length > unitBudget,
        belowSpacingBudget: spacingBudget === null ? null : interval !== null && interval < spacingBudget,
      };
      report.lessons.push(record);
      if (record.aboveUnitBudget) report.summary.unitViolations += 1;
      if (record.belowSpacingBudget) report.summary.spacingViolations += 1;
      if (newUnits.length > 0) previous = { id: record.lessonId, index };
    }
    const status = unknown.length === 0 && measured > 0 && unitBudget !== null && spacingBudget !== null
      ? "measured" : "unmeasured";
    report.tracks.push({ language, status, unmeasuredLessonIds: unknown, measuredSegments: measured });
    report.summary.measuredSegments += measured;
    report.summary.unmeasuredSegments += unknown.length;
    if (status === "unmeasured") report.summary.unmeasuredTracks += 1;
  }
  return report;
}
