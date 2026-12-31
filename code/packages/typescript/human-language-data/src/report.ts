import type { ParsedLesson } from "./parse.js";
import { runChapterGates, type ChapterGateReport } from "./chapters.js";
import { CEFR_LEVELS, summarizeLevels, type LevelSummary } from "./levels.js";
import { measureRamp, type RampReport } from "./ramp.js";
import { measureContinuity, measureReinforcement, type ContinuityReport } from "./continuity.js";
import { measureScriptClosure, type ScriptClosureReport } from "./script-closure.js";
import { summarizeGentleRampSources, type GentleRampReport } from "./gentle-ramp.js";
import { runLevelGateWithReinforcement, type LevelGateReport } from "./level-gate.js";
import type { AssessmentPolicy } from "./assessment.js";
import { measureWritingStages, type WritingStageReport } from "./writing-stages.js";
import {
  measureEtymologyCoverage,
  renderEtymologyCoverage,
  type EtymologyCoverageSummary,
} from "./etymology-coverage.js";
import type {
  BookCorpus,
  ChapterPolicy,
  CurriculumSpine,
  LanguageCurriculum,
  LanguageRegistry,
  TrackChapters,
} from "./types.js";
import {
  summarizeModality,
  type ModalityOptions,
  type ModalitySummary,
  type UnstartableCause,
} from "./modality.js";
import { stripControlCharacters as clean } from "./constants.js";

export const DURATION_THRESHOLD_SECONDS = 300;

export interface DurationEstimate {
  lessonId: string;
  language: string;
  chapter: number | null;
  declaredSeconds: number;
  computedSeconds: number;
  effectiveSeconds: number;
  wordCount: number;
  promptCount: number;
  repeatCueCount: number;
  explicitPauseSeconds: number;
  authoredAudioSeconds: number;
  /** Sum of explicit `response_seconds` budgets on compiled activities. */
  activityResponseSeconds: number;
  reasons: Array<"declared" | "computed">;
}

export interface UnknownPrerequisite {
  lessonId: string;
  language: string;
  prerequisite: string;
}

export interface PrerequisiteRoot {
  lessonId: string;
  language: string;
  chapter: number | null;
}

export interface BookCoverage {
  language: string;
  hasBook: boolean;
  lessonChapters: number[];
  bookChapters: number[];
  missingBookChapters: number[];
  orphanBookChapters: number[];
  coveragePercent: number;
}

export type TrackSchemaStatus = "legacy" | "mixed" | "version-2";

export interface TrackSchemaCoverage {
  language: string;
  status: TrackSchemaStatus;
  lessonCount: number;
  versions: Record<string, number>;
}

export interface CurriculumGapReport {
  schemaVersion: 1;
  durationModel: {
    version: 2;
    thresholdSeconds: number;
    spokenWordsPerMinute: number;
    learnerResponseSecondsPerPrompt: number;
    repeatCueSeconds: number;
    safetyMarginPercent: number;
    audioDuration: "max(spoken estimate, authored audio seconds)";
    effectiveDuration: "max(declared, computed)";
  };
  summary: {
    registeredTracks: number;
    totalLessons: number;
    authoredBooks: number;
    durationViolations: number;
    unknownPrerequisites: number;
    laterChapterLessonsWithoutPrerequisites: number;
    tracksWithoutBooks: number;
    lessonChaptersWithoutBooks: number;
    legacySchemaTracks: number;
    mixedSchemaTracks: number;
    version2SchemaTracks: number;
    /**
     * HL08: lessons a hands-free view can deliver, and that share of the corpus.
     *
     * Counted on the lesson CORE — the lesson minus any detachable writing segment —
     * so a lesson that is voice apart from a short interspersed writing aside counts
     * here. The book still prints the segment; see `modality.ts`.
     */
    drivableLessons: number;
    drivablePercent: number;
    /** Chapters a commuter cannot even start — drivable prefix 0. */
    chaptersWithoutDrivablePrefix: number;
    /**
     * Of those, chapters that OPEN on a `type: writing` or `type: reading` lesson —
     * a lesson whose whole point is the hand or the eye. Honest zeros: no wording can
     * make such a lesson drivable, and HL08 forbids thinning the book to try, so no
     * test may push this number down by gate. See `unstartableCause` in `modality.ts`.
     */
    chaptersWithoutDrivablePrefixByType: number;
    /**
     * The rest: chapters that open on any other kind of lesson whose CORE still needs
     * eyes or hands — a pointing cue, an unspeakable table, a step said plainly. This
     * is the part an author can usually move, and the part held by a ceiling.
     */
    chaptersWithoutDrivablePrefixByContent: number;
    /** Authored `modality:` overrides that contradict the derivation unexplained. */
    unexplainedModalityOverrides: number;
    /**
     * HL05 chapter-gate headline counts. `null` when the caller supplied no chapter
     * ledgers — distinguishable from 0, which means "measured, and none found".
     */
    /** HL-C10: lessons no spine node claims, so no level could be derived. */
    lessonsWithoutLevel: number | null;
    /** HL08: lessons above `maxNewAtomsPerLesson`. Null when no policy was supplied. */
    rampOverBudgetLessons: number | null;
    /** HL08: lessons above `maxNewGlyphsPerLesson` — the decoding burden, newly counted. */
    scriptRampOverBudgetLessons: number | null;
    /** HL08: lessons opening more than one writing system at once. */
    lessonsOpeningMultipleScripts: number | null;
    /**
     * HL11: lessons asking the reader to decode a glyph nobody taught them.
     *
     * The question HL08's glyph budget cannot ask. A track satisfies that budget
     * perfectly while teaching no letters at all, which is what most non-Latin
     * tracks do, so a pace cap reports them as gentle.
     */
    scriptClosureViolations: number;
    /**
     * HL11: glyphs the exposure rule removed from load-bearing sets.
     *
     * Reported beside the violations, because the lesson count alone cannot see
     * the exemption's real size: it counts lessons the rule FLIPPED to clean,
     * and misses everything it shaved off lessons that violate anyway.
     */
    scriptExposureExemptedGlyphs: number;
    /** HL11: non-Latin tracks with no script lesson at all. */
    tracksTeachingNoScript: number;
    /**
     * HL11: native-script headwords with no romanization.
     *
     * The remediation queue, not a violation count. A headword beside its
     * romanization is exposure; without one it is something the reader has to
     * decode, so each of these becomes exempt the moment somebody writes down
     * how to say it.
     */
    headwordsWithoutRomanization: number;
    /**
     * HL24 §9: lessons that introduce a word -- a `<XX>-LEX-` atom, or `type:
     * word` / `phrase` -- the denominator of the two etymology counts below.
     */
    wordLessons: number;
    /**
     * HL24 §9: word lessons whose `etymology_hook` is empty or whitespace.
     *
     * The hook reaches the app's cards and nothing that prints, which is why
     * the next count exists beside it.
     */
    wordLessonsWithoutEtymologyHook: number;
    /**
     * HL24 §9: word lessons whose BODY -- what the book prints and narration
     * reads -- carries no recognisable origin statement. A conservative
     * pattern match; see `etymology-coverage.ts` for its known misses.
     */
    wordLessonsWithoutVisibleEtymology: number;
    /**
     * HL24 §9.4: word lessons counted visible only because a "taken apart"
     * block or origin heading is there, while no block says where the word
     * came from -- the empty etymology block. Disjoint from the count above.
     */
    wordLessonsWithEmptyEtymologyBlock: number;
    /** HL09: lessons with no declared reading order. Until zero, the rest is provisional. */
    lessonsWithoutSequence: number;
    /** HL09: lessons reviewing a lesson the learner has not reached yet. */
    forwardReviews: number;
    /** HL09: atoms taught once and never practised again — the headline gap. */
    atomsNeverRevisited: number;
    /** HL09: uses of target-language material a later lesson teaches. */
    forwardReferences: number;
    chaptersWithoutCapability: number | null;
    chapterPayoffsNotRepresentative: number | null;
    chapterGateCleanTracks: number | null;
    /** HL19: registered tracks with no explicit, valid writing-stage evidence. */
    tracksWithoutWritingStageEvidence: number | null;
    /** HL19: cumulative (track, level, stage) pairs still unproved. */
    missingWritingStagePairs: number | null;
    /** HL19: authored evidence that fails the strict evidence contract. */
    invalidWritingStageEvidence: number | null;
  };
  duration: {
    violations: DurationEstimate[];
  };
  prerequisites: {
    unknown: UnknownPrerequisite[];
    roots: PrerequisiteRoot[];
    laterChapterWithoutPrerequisites: PrerequisiteRoot[];
  };
  books: {
    tracks: BookCoverage[];
  };
  schemas: {
    tracks: TrackSchemaCoverage[];
  };
  /**
   * HL08 — what can be learned by ear.
   *
   * Report only, per the HL-V01 precedent: the findings list is published so the
   * debt is visible and burnable, and nothing here fails a build. Gates arrive
   * per track once each track's debt clears.
   */
  /**
   * HL05 chapter-capability gates (HL-C03), report-only.
   *
   * Absent when the caller supplied no chapter ledgers, so an existing consumer that
   * never passes them keeps its current report shape rather than seeing an empty
   * section it cannot distinguish from "measured and found nothing".
   */
  chapters?: ChapterGateReport;
  /**
   * HL-C10: what level each lesson builds toward, derived from the spine.
   *
   * Absent when the caller supplied no curricula/spine, so an existing consumer keeps its
   * report shape rather than seeing an empty section it cannot tell from "measured none".
   */
  levels?: LevelSummary;
  /**
   * HL08 gentle-ramp budgets — vocabulary atoms AND target-script glyphs.
   *
   * `measureRamp` existed and was called by nothing but its own unit test, so the
   * budgets in `chapter-policy.json` were policy in the sense that a sign is policy.
   * Absent when the caller supplied no policy, so a consumer that never passes one
   * keeps its report shape rather than seeing a section measured against defaults
   * nobody chose.
   */
  ramp?: RampReport;
  /**
   * HL09 step 1 — whether the course has a memory of itself.
   *
   * The ramp budgets measure how big each step is; this measures whether the
   * steps hold together. Always present: unlike `ramp` it needs no policy, since
   * order, reinforcement and forward references are all properties of the lessons.
   */
  continuity: ContinuityReport;
  /**
   * HL11 — closure: whether the reader was ever taught the letters they are shown.
   *
   * Always present, like `continuity` and for the same reason: it needs no
   * policy. Latin-script tracks are absent from it by construction, since their
   * reader arrives already knowing the alphabet.
   */
  scriptClosure: ScriptClosureReport;
  /**
   * HL24 §9 -- does every new word say where it comes from?
   *
   * Always present: like `continuity` it needs no policy, only the lessons.
   * Per track and summed, WITHOUT the per-lesson gap list: that list runs to
   * tens of thousands of entries and belongs to the ratchet test that names
   * the lessons behind a moved count, not to a report read by people.
   */
  etymologyCoverage: EtymologyCoverageSummary;
  /** HL19: cumulative writing capability, distinct from incidental writing practice. */
  writingStages?: WritingStageReport;
  /**
   * HL17 -- the per-track join of every learner-facing ramp measurement.
   *
   * This is a named-debt queue, not a weighted score: duration seconds, glyphs,
   * atoms and retrieval windows keep their own units so one cannot hide another.
   */
  gentleRamp?: GentleRampReport;
  /**
   * HL09 §3.1 — what it takes to CLAIM a level, as opposed to touch one.
   *
   * Present only when levels, ramp and continuity were all computed. When an
   * assessment policy is supplied, HL19 writing stages join the gate as a fifth
   * criterion. Absent is "not measured", never "not attained".
   */
  levelGate?: LevelGateReport;
  modality: ModalitySummary;
}

export interface CurriculumGapReportInput {
  registry: LanguageRegistry;
  lessons: ParsedLesson[];
  books: BookCorpus;
  /** HL08 tunables; defaults to no table being speakable until the lineariser lands. */
  modality?: ModalityOptions;
  /** HL-C10 level derivation needs the realization paths and the spine. */
  curricula?: LanguageCurriculum[];
  spine?: CurriculumSpine;
  /** HL05 chapter ledgers; when omitted the chapter gates do not run. */
  trackChapters?: TrackChapters[];
  /** HL05/HL08 thresholds; required for the chapter gates to run. */
  chapterPolicy?: ChapterPolicy;
  /** HL16/HL19 writing-stage ladder and its first-required-at levels. */
  assessmentPolicy?: AssessmentPolicy;
}

const SPOKEN_WORDS_PER_MINUTE = 120;
const RESPONSE_SECONDS_PER_PROMPT = 8;
const REPEAT_CUE_SECONDS = 4;
const SAFETY_MARGIN = 0.15;

function stringValue(value: ParsedLesson["frontmatter"][string] | undefined): string {
  return typeof value === "string" ? value : "";
}

function stringList(value: ParsedLesson["frontmatter"][string] | undefined): string[] {
  if (Array.isArray(value)) return value;
  return typeof value === "string" && value.trim() !== "" ? [value] : [];
}

function nonNegativeNumber(value: string): number | undefined {
  if (value.trim() === "") return undefined;
  const parsed = Number(value);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : undefined;
}

function declaredDurationSeconds(lesson: ParsedLesson): number {
  // The frontmatter parser flattens the indented `max_seconds` member from the
  // HL04 duration block. The old spelling keeps reports useful during migration.
  const maxSeconds =
    nonNegativeNumber(stringValue(lesson.frontmatter["duration.max_seconds"])) ??
    nonNegativeNumber(stringValue(lesson.frontmatter.max_seconds));
  if (maxSeconds !== undefined) return Math.ceil(maxSeconds);
  const minutes = nonNegativeNumber(stringValue(lesson.frontmatter.est_minutes));
  return minutes === undefined ? 0 : Math.ceil(minutes * 60);
}

function stripHtmlComments(markdown: string): string {
  const parts: string[] = [];
  let cursor = 0;
  while (cursor < markdown.length) {
    const start = markdown.indexOf("<!--", cursor);
    if (start === -1) {
      parts.push(markdown.slice(cursor));
      break;
    }
    parts.push(markdown.slice(cursor, start), " ");
    const end = markdown.indexOf("-->", start + 4);
    if (end === -1) break;
    cursor = end + 3;
  }
  return parts.join("");
}

function stripMarkdownLinks(markdown: string): string {
  type State = "text" | "label" | "destination-start" | "destination";
  const output: string[] = [];
  const label: string[] = [];
  const destination: string[] = [];
  let state: State = "text";
  let image = false;

  const reset = (): void => {
    label.length = 0;
    destination.length = 0;
    image = false;
    state = "text";
  };
  const flushUnclosed = (suffix = ""): void => {
    // Joined, not spread: spreading every buffered character as a separate
    // argument overflowed the call stack on an unclosed "[" followed by a few
    // hundred thousand characters.
    output.push(image ? "![" : "[", label.join(""));
    if (state === "destination-start" || state === "destination") output.push("]");
    if (state === "destination") output.push("(", destination.join(""));
    if (suffix !== "") output.push(suffix);
    reset();
  };

  for (let index = 0; index < markdown.length; index += 1) {
    if (state === "text") {
      // Plain text is copied a run at a time, jumping straight to the next "[".
      // Character-at-a-time copying made this the report's second-hottest
      // function; the output is identical. A "!" only opens an image when it is
      // met in text state right before the "[", exactly as the per-character
      // walk decided it.
      const open = markdown.indexOf("[", index);
      if (open === -1) {
        output.push(markdown.slice(index));
        break;
      }
      if (open > index && markdown[open - 1] === "!") {
        output.push(markdown.slice(index, open - 1));
        image = true;
      } else {
        output.push(markdown.slice(index, open));
      }
      state = "label";
      index = open;
      continue;
    }
    const character = markdown[index];
    if (state === "label") {
      if (character === "]") state = "destination-start";
      else label.push(character);
    } else if (state === "destination-start") {
      if (character === "(") state = "destination";
      else flushUnclosed(character);
    } else if (character === ")") {
      output.push(image ? " " : label.join(""));
      reset();
    } else {
      destination.push(character);
    }
  }
  if (state !== "text") flushUnclosed();
  return output.join("");
}

function stripAngleTags(text: string): string {
  const parts: string[] = [];
  let cursor = 0;
  while (cursor < text.length) {
    const start = text.indexOf("<", cursor);
    if (start === -1) {
      parts.push(text.slice(cursor));
      break;
    }
    const end = text.indexOf(">", start + 1);
    if (end === -1) {
      parts.push(text.slice(cursor));
      break;
    }
    parts.push(text.slice(cursor, start), " ");
    cursor = end + 1;
  }
  return parts.join("");
}

function instructionalText(markdown: string): string {
  return stripAngleTags(stripMarkdownLinks(stripHtmlComments(markdown))).replace(
    /[`*_>#|~]/g,
    " ",
  );
}

function countWords(text: string): number {
  return text.match(/[\p{L}\p{N}]+(?:['’\-][\p{L}\p{N}]+)*/gu)?.length ?? 0;
}

function countPromptLines(markdown: string): number {
  const imperative = /^(?:say|repeat|answer|choose|write|read|translate|recall|practice|produce|ask|respond|point|cover|rebuild|listen|speak|try)\b/i;
  let count = 0;
  for (const rawLine of markdown.split(/\r?\n/)) {
    const line = rawLine
      .replace(/^\s*(?:#{1,6}|[-*+] |\d+[.)] )\s*/, "")
      .trim();
    if (line === "") continue;
    if (/[?؟]/u.test(line) || imperative.test(line)) count += 1;
  }
  return count;
}

function explicitPauseSeconds(markdown: string): number {
  const pattern = /\b(?:pause|wait)\s+(?:for\s+)?(\d+)\s*(?:seconds?|secs?|s)\b/giu;
  let total = 0;
  for (const match of markdown.matchAll(pattern)) total += Number(match[1]);
  return total;
}

// The estimate is a pure function of one parsed lesson, and the same lesson objects
// are estimated repeatedly: once by curriculum validation and once per gap-report
// build, which callers and tests make several times over the whole corpus. Keyed
// weakly on the object, so a lesson that is dropped takes its entry with it.
// Callers must treat a ParsedLesson as immutable once estimated; nothing mutates one.
const durationEstimates = new WeakMap<ParsedLesson, DurationEstimate>();

/** Estimate a lesson independently from its author-declared duration. */
export function estimateLessonDuration(lesson: ParsedLesson): DurationEstimate {
  const cached = durationEstimates.get(lesson);
  if (cached) return cached;
  // Frozen because every later caller shares this object; a mutation would
  // otherwise leak into the next report built over the same lessons.
  const estimate = computeLessonDuration(lesson);
  Object.freeze(estimate.reasons);
  Object.freeze(estimate);
  durationEstimates.set(lesson, estimate);
  return estimate;
}

function computeLessonDuration(lesson: ParsedLesson): DurationEstimate {
  const text = instructionalText(lesson.body);
  const wordCount = countWords(text);
  const promptCount = countPromptLines(stripHtmlComments(lesson.body));
  const repeatCueCount = text.match(/\b(?:repeat|again|twice|three\s+times)\b/giu)?.length ?? 0;
  const pauseSeconds = explicitPauseSeconds(lesson.body);
  const authoredAudioSeconds = Math.ceil(
    nonNegativeNumber(stringValue(lesson.frontmatter.audio_duration_seconds)) ??
      nonNegativeNumber(stringValue(lesson.frontmatter.audio_seconds)) ??
      0,
  );
  const spokenSeconds = Math.ceil((wordCount / SPOKEN_WORDS_PER_MINUTE) * 60);
  const activityResponseSeconds = lesson.blocks.reduce(
    (total, block) =>
      total + (block.activities ?? []).reduce((sum, activity) => sum + activity.responseSeconds, 0),
    0,
  );
  const responseSeconds = promptCount * RESPONSE_SECONDS_PER_PROMPT + activityResponseSeconds;
  const repeatSeconds = repeatCueCount * REPEAT_CUE_SECONDS;
  const subtotal = Math.max(spokenSeconds, authoredAudioSeconds) + responseSeconds + repeatSeconds + pauseSeconds;
  const computedSeconds = Math.ceil(subtotal * (1 + SAFETY_MARGIN));
  const declaredSeconds = declaredDurationSeconds(lesson);
  const effectiveSeconds = Math.max(declaredSeconds, computedSeconds);
  const reasons: DurationEstimate["reasons"] = [];
  if (declaredSeconds >= DURATION_THRESHOLD_SECONDS) reasons.push("declared");
  if (computedSeconds >= DURATION_THRESHOLD_SECONDS) reasons.push("computed");

  return {
    lessonId: lesson.realization.lessonId,
    language: lesson.language,
    chapter: Number.isFinite(lesson.realization.chapter) ? lesson.realization.chapter : null,
    declaredSeconds,
    computedSeconds,
    effectiveSeconds,
    wordCount,
    promptCount,
    repeatCueCount,
    explicitPauseSeconds: pauseSeconds,
    authoredAudioSeconds,
    activityResponseSeconds,
    reasons,
  };
}

function sortedNumbers(values: Iterable<number>): number[] {
  return [...new Set(values)].sort((a, b) => a - b);
}

function bookCoverage(
  language: string,
  lessons: ParsedLesson[],
  books: BookCorpus,
): BookCoverage {
  const lessonChapters = sortedNumbers(
    lessons
      .filter((lesson) => lesson.language === language && Number.isFinite(lesson.realization.chapter))
      .map((lesson) => lesson.realization.chapter),
  );
  const book = books.books.find((candidate) => candidate.language === language);
  const bookChapters = sortedNumbers(book?.chapters.map((chapter) => chapter.chapter) ?? []);
  const bookSet = new Set(bookChapters);
  const lessonSet = new Set(lessonChapters);
  const covered = lessonChapters.filter((chapter) => bookSet.has(chapter)).length;
  return {
    language,
    hasBook: book !== undefined,
    lessonChapters,
    bookChapters,
    missingBookChapters: lessonChapters.filter((chapter) => !bookSet.has(chapter)),
    orphanBookChapters: bookChapters.filter((chapter) => !lessonSet.has(chapter)),
    coveragePercent: lessonChapters.length === 0 ? 100 : Math.round((covered / lessonChapters.length) * 100),
  };
}

function schemaCoverage(language: string, lessons: ParsedLesson[]): TrackSchemaCoverage {
  const trackLessons = lessons.filter((lesson) => lesson.language === language);
  const versions: Record<string, number> = {};
  for (const lesson of trackLessons) {
    const authored = stringValue(lesson.frontmatter.schema_version).trim();
    const version = authored === "" ? "1" : authored;
    versions[version] = (versions[version] ?? 0) + 1;
  }
  const version2 = versions["2"] ?? 0;
  const status: TrackSchemaStatus =
    trackLessons.length > 0 && version2 === trackLessons.length
      ? "version-2"
      : version2 === 0
        ? "legacy"
        : "mixed";
  return { language, status, lessonCount: trackLessons.length, versions };
}

/** The inputs `buildLevelGateSections` reads: a subset of the full report's. */
export type LevelGateSectionsInput = Pick<
  CurriculumGapReportInput,
  "registry" | "lessons" | "curricula" | "spine" | "chapterPolicy" | "assessmentPolicy"
>;

/** The report sections the level gate is built from, and the gate itself. */
export type LevelGateSections = Pick<
  CurriculumGapReport,
  "levels" | "ramp" | "continuity" | "scriptClosure" | "writingStages" | "levelGate"
>;

/** Build the level gate and its full report sections. */
export function buildLevelGateSections(input: LevelGateSectionsInput): LevelGateSections {
  const continuity = measureContinuity(input.lessons);
  const { levels, ramp, scriptClosure, writingStages, levelGate } =
    buildLevelGateSectionsWithReinforcement(input, continuity);
  return { levels, ramp, continuity, scriptClosure, writingStages, levelGate };
}

/** The plan reads these fields of the report and the gate consumes only reinforcement. */
export function buildCompletionPlanningSections(
  input: LevelGateSectionsInput,
): Pick<LevelGateSections, "levelGate" | "scriptClosure" | "writingStages"> {
  return buildLevelGateSectionsWithReinforcement(input, {
    reinforcement: measureReinforcement(input.lessons),
  });
}

function buildLevelGateSectionsWithReinforcement(
  input: LevelGateSectionsInput,
  continuity: Pick<ContinuityReport, "reinforcement">,
): Omit<LevelGateSections, "continuity"> {
  const { registry, lessons } = input;
  // HL-C10 level derivation needs the realization paths and the spine.
  const levels =
    input.curricula && input.spine
      ? summarizeLevels(lessons, input.curricula, input.spine)
      : undefined;

  // HL08 ramp budgets. Needs only the policy — every lesson carries its own atoms and
  // its own script, so unlike the chapter gates this does not wait on the ledgers.
  const ramp = input.chapterPolicy ? measureRamp(lessons, input.chapterPolicy) : undefined;
  const scriptClosure = measureScriptClosure(lessons);
  const writingStages =
    input.assessmentPolicy && input.curricula && input.spine
      ? measureWritingStages(
          input.assessmentPolicy,
          registry.languages.map((language) => language.id),
          lessons,
          input.curricula,
          input.spine,
        )
      : undefined;
  const levelGate =
    levels && ramp && input.curricula && input.spine
      ? runLevelGateWithReinforcement({
          lessons,
          levels,
          curricula: input.curricula,
          spine: input.spine,
          ramp,
          continuity,
          writingStages,
        })
      : undefined;
  return { levels, ramp, scriptClosure, writingStages, levelGate };
}

function durationViolationsFor(lessons: ParsedLesson[]): DurationEstimate[] {
  return lessons
    .map(estimateLessonDuration)
    .filter((estimate) => estimate.effectiveSeconds > DURATION_THRESHOLD_SECONDS)
    .sort((a, b) => a.language.localeCompare(b.language) || a.lessonId.localeCompare(b.lessonId));
}

function prerequisiteFindings(lessons: ParsedLesson[]): {
  unknown: UnknownPrerequisite[];
  roots: PrerequisiteRoot[];
} {
  const lessonIds = new Set(lessons.map((lesson) => lesson.realization.lessonId));

  const unknown: UnknownPrerequisite[] = [];
  const roots: PrerequisiteRoot[] = [];
  for (const lesson of lessons) {
    const prerequisites = stringList(lesson.frontmatter.prerequisites);
    const root = {
      lessonId: lesson.realization.lessonId,
      language: lesson.language,
      chapter: Number.isFinite(lesson.realization.chapter) ? lesson.realization.chapter : null,
    };
    if (prerequisites.length === 0) roots.push(root);
    for (const prerequisite of prerequisites) {
      if (!lessonIds.has(prerequisite)) {
        unknown.push({ lessonId: lesson.realization.lessonId, language: lesson.language, prerequisite });
      }
    }
  }
  roots.sort((a, b) => a.language.localeCompare(b.language) || a.lessonId.localeCompare(b.lessonId));
  unknown.sort((a, b) => a.language.localeCompare(b.language) || a.lessonId.localeCompare(b.lessonId));
  return { unknown, roots };
}

function measureChapterGates(input: CurriculumGapReportInput): ChapterGateReport | undefined {
  const { books, lessons } = input;
  // HL05 chapter gates. Only run when the caller supplied both the ledgers and the
  // policy: the representativeness rule is meaningless without its threshold, and a
  // silent default would publish a number measured at a floor nobody chose.
  return input.trackChapters && input.chapterPolicy
      ? runChapterGates({
          books,
          lessons,
          trackChapters: input.trackChapters,
          policy: input.chapterPolicy,
        })
      : undefined;
}

/** Compute the gentle ramp directly from the same inputs as the gap report. */
export function buildGentleRampReport(input: CurriculumGapReportInput): GentleRampReport | undefined {
  const { registry, lessons, chapterPolicy } = input;
  if (!chapterPolicy) return undefined;
  return summarizeGentleRampSources({
    languages: registry.languages.map((language) => language.id),
    lessons,
    durationViolations: durationViolationsFor(lessons),
    unknownPrerequisites: prerequisiteFindings(lessons).unknown,
    ramp: measureRamp(lessons, chapterPolicy),
    continuity: measureContinuity(lessons),
    scriptClosure: measureScriptClosure(lessons),
    chapters: measureChapterGates(input),
  });
}

/** Build a deterministic, machine-readable snapshot of known migration gaps. */
export function buildCurriculumGapReport(input: CurriculumGapReportInput): CurriculumGapReport {
  const { registry, lessons, books } = input;
  const durationViolations = durationViolationsFor(lessons);
  const { unknown, roots } = prerequisiteFindings(lessons);
  const laterChapterWithoutPrerequisites = roots.filter((root) => (root.chapter ?? 0) > 1);

  const coverage = registry.languages.map((language) => bookCoverage(language.id, lessons, books));
  const schemas = registry.languages.map((language) => schemaCoverage(language.id, lessons));
  const modality = summarizeModality(lessons, input.modality ?? {});
  const chaptersWithoutDrivablePrefix = modality.tracks.reduce(
    (sum, track) =>
      sum + track.chapters.filter((chapter) => chapter.drivablePrefix === 0).length,
    0,
  );
  const unstartableBy = (cause: UnstartableCause): number =>
    modality.tracks.reduce(
      (sum, track) =>
        sum + track.chapters.filter((chapter) => chapter.unstartable === cause).length,
      0,
    );

  // The gap report includes full continuity. It shares the level-gate
  // inputs and wiring with the completion plan.
  const { levels, ramp, continuity, scriptClosure, writingStages, levelGate } =
    buildLevelGateSections(input);
  // One linear pass over the lessons. The gap list is dropped here rather
  // than inside the measure, because the test suite needs it and the report
  // does not.
  const etymologyMeasured = measureEtymologyCoverage(lessons);
  const etymologyCoverage: EtymologyCoverageSummary = {
    tracks: etymologyMeasured.tracks,
    summary: etymologyMeasured.summary,
  };

  const chapterGates = measureChapterGates(input);
  const gentleRamp = ramp
    ? summarizeGentleRampSources({
        languages: registry.languages.map((language) => language.id),
        lessons,
        durationViolations,
        unknownPrerequisites: unknown,
        ramp,
        continuity,
        scriptClosure,
        chapters: chapterGates,
      })
    : undefined;

  return {
    schemaVersion: 1,
    durationModel: {
      version: 2,
      thresholdSeconds: DURATION_THRESHOLD_SECONDS,
      spokenWordsPerMinute: SPOKEN_WORDS_PER_MINUTE,
      learnerResponseSecondsPerPrompt: RESPONSE_SECONDS_PER_PROMPT,
      repeatCueSeconds: REPEAT_CUE_SECONDS,
      safetyMarginPercent: SAFETY_MARGIN * 100,
      audioDuration: "max(spoken estimate, authored audio seconds)",
      effectiveDuration: "max(declared, computed)",
    },
    summary: {
      registeredTracks: registry.languages.length,
      totalLessons: lessons.length,
      authoredBooks: books.books.length,
      durationViolations: durationViolations.length,
      unknownPrerequisites: unknown.length,
      laterChapterLessonsWithoutPrerequisites: laterChapterWithoutPrerequisites.length,
      tracksWithoutBooks: coverage.filter((track) => !track.hasBook).length,
      lessonChaptersWithoutBooks: coverage.reduce((sum, track) => sum + track.missingBookChapters.length, 0),
      legacySchemaTracks: schemas.filter((track) => track.status === "legacy").length,
      mixedSchemaTracks: schemas.filter((track) => track.status === "mixed").length,
      version2SchemaTracks: schemas.filter((track) => track.status === "version-2").length,
      lessonsWithoutLevel: levels?.unmapped ?? null,
      rampOverBudgetLessons: ramp?.summary.lessonViolations ?? null,
      scriptRampOverBudgetLessons: ramp?.script.summary.lessonViolations ?? null,
      lessonsOpeningMultipleScripts: ramp?.script.summary.systemViolations ?? null,
      scriptClosureViolations: scriptClosure.summary.violations,
      scriptExposureExemptedGlyphs: scriptClosure.summary.exposureExemptedGlyphs,
      tracksTeachingNoScript: scriptClosure.summary.tracksTeachingNothing,
      headwordsWithoutRomanization: scriptClosure.summary.headwordsWithoutRomanization,
      wordLessons: etymologyCoverage.summary.wordLessons,
      wordLessonsWithoutEtymologyHook: etymologyCoverage.summary.wordLessonsWithoutEtymologyHook,
      wordLessonsWithoutVisibleEtymology: etymologyCoverage.summary.wordLessonsWithoutVisibleEtymology,
      wordLessonsWithEmptyEtymologyBlock: etymologyCoverage.summary.wordLessonsWithEmptyEtymologyBlock,
      lessonsWithoutSequence: continuity.summary.lessonsWithoutSequence,
      forwardReviews: continuity.summary.forwardReviews,
      atomsNeverRevisited: continuity.summary.atomsNeverRevisited,
      forwardReferences: continuity.summary.forwardReferences,
      chaptersWithoutCapability: chapterGates?.summary.chaptersWithoutCapability ?? null,
      chapterPayoffsNotRepresentative: chapterGates?.summary.payoffsNotRepresentative ?? null,
      chapterGateCleanTracks: chapterGates?.summary.cleanTracks ?? null,
      tracksWithoutWritingStageEvidence: writingStages
        ? writingStages.summary.tracks - writingStages.summary.tracksWithAnyEvidence
        : null,
      missingWritingStagePairs: writingStages?.summary.missingTrackLevelStages ?? null,
      invalidWritingStageEvidence: writingStages?.summary.invalidEvidenceBlocks ?? null,
      drivableLessons: modality.coreVoice,
      drivablePercent: modality.drivablePercent,
      chaptersWithoutDrivablePrefix,
      chaptersWithoutDrivablePrefixByType: unstartableBy("lesson-type"),
      chaptersWithoutDrivablePrefixByContent: unstartableBy("lesson-content"),
      unexplainedModalityOverrides: modality.findings.filter(
        (finding) => finding.code === "modality-unexplained-override",
      ).length,
    },
    duration: { violations: durationViolations },
    prerequisites: { unknown, roots, laterChapterWithoutPrerequisites },
    books: { tracks: coverage },
    schemas: { tracks: schemas },
    chapters: chapterGates,
    levels,
    ramp,
    continuity,
    scriptClosure,
    etymologyCoverage,
    writingStages,
    gentleRamp,
    levelGate,
    modality,
  };
}

/** Compact text companion for CI logs and human review. */
export function renderCurriculumGapReport(report: CurriculumGapReport): string {
  const summary = report.summary;
  const lines = [
    "Human Languages curriculum gap report",
    "====================================",
    `${summary.registeredTracks} tracks, ${summary.totalLessons} lessons, ${summary.authoredBooks} books`,
    `${summary.durationViolations} lessons over ${report.durationModel.thresholdSeconds} effective seconds`,
    `${summary.unknownPrerequisites} unknown prerequisites; ${summary.laterChapterLessonsWithoutPrerequisites} later-chapter lessons without prerequisites`,
    `${summary.tracksWithoutBooks} tracks without books; ${summary.lessonChaptersWithoutBooks} lesson chapters without book chapters`,
    `${summary.legacySchemaTracks} legacy, ${summary.mixedSchemaTracks} mixed, ${summary.version2SchemaTracks} version-2 schema tracks`,
    `${summary.drivableLessons} drivable lessons (${summary.drivablePercent}% of the corpus)`,
    ...(report.levels
      ? [
          `levels: ${CEFR_LEVELS.filter((l) => report.levels!.byLevel[l] > 0)
            .map((l) => `${report.levels!.byLevel[l]} ${l}`)
            .join(", ")}; ${report.levels!.unmapped} unmapped (${report.levels!.mappedPercent}% placed)`,
        ]
      : []),
    ...(report.ramp
      ? [
          `ramp: ${report.ramp.summary.lessonViolations} lessons above ${report.ramp.policy.maxNewAtomsPerLesson} new atoms ` +
            `(${report.ramp.summary.unmeasurableLessons} unmeasurable, ${report.ramp.summary.measurablePercent}% measurable); ` +
            `${report.ramp.summary.chapterViolations} chapters above ${report.ramp.policy.maxNewAtomsPerChapter}`,
          `script ramp: ${report.ramp.script.summary.lessonViolations} lessons above ` +
            `${report.ramp.script.policy.maxNewGlyphsPerLesson} new glyphs; ` +
            `${report.ramp.script.summary.systemViolations} opening more than ` +
            `${report.ramp.script.policy.maxNewScriptSystemsPerLesson} writing system at once` +
            (report.ramp.script.summary.steepestLesson
              ? `; steepest ${report.ramp.script.summary.steepestLesson.lessonId} at ${report.ramp.script.summary.steepestLesson.glyphs}`
              : ""),
          `script instruction pace: ${report.ramp.scriptPace.summary.unitViolations} unit-budget violations; ` +
            `${report.ramp.scriptPace.summary.spacingViolations} spacing violations; ` +
            `${report.ramp.scriptPace.summary.unmeasuredSegments} unmeasured script/writing segments across ` +
            `${report.ramp.scriptPace.summary.unmeasuredTracks} unmeasured tracks (declared-segment scope; ` +
            `unit limit ${report.ramp.scriptPace.policy.maxNewLettersPerScriptSegment ?? "unmeasured"}, ` +
            `spacing ${report.ramp.scriptPace.policy.minLessonsBetweenScriptSegments ?? "unmeasured"})`,
          `cousin layer: ${report.ramp.script.summary.lessonsWithForeignScript} lessons show another script ` +
            `(max ${report.ramp.script.summary.maxForeignGlyphsInALesson} glyphs) — context, never charged to the budget`,
        ]
      : []),
    `script closure: ${report.scriptClosure.summary.violations} lessons ask the reader to decode ` +
      `a glyph nobody taught them, across ${report.scriptClosure.summary.tracksWithScript} non-Latin tracks; ` +
      `${report.scriptClosure.summary.tracksTeachingNothing} of those tracks teach NO letters at all`,
    `exposure: ${report.scriptClosure.summary.headwordsWithoutRomanization} native-script headwords carry no ` +
      `romanization, so they are load-bearing rather than exposure; the rule exempts ` +
      `${report.scriptClosure.summary.exposureExemptedGlyphs} glyphs and makes ` +
      `${report.scriptClosure.summary.exposureOnly} lessons clean on its own` +
      (report.scriptClosure.summary.tracksWithUnknownScript > 0
        ? `; ${report.scriptClosure.summary.tracksWithUnknownScript} tracks UNMEASURED (unknown script: ` +
          `${report.scriptClosure.unknownScriptTracks.join(", ")})`
        : ""),
    `order: ${report.continuity.summary.lessonsWithoutSequence} lessons with no declared sequence ` +
      `across ${report.continuity.summary.tracksWithUnorderedLessons} tracks; ` +
      `${report.continuity.summary.forwardPrerequisites} prerequisites and ` +
      `${report.continuity.summary.forwardReviews} reviews pointing forward`,
    `reinforcement: ${report.continuity.summary.atomsNeverRevisited} of ${report.continuity.summary.atomsTaught} ` +
      `atoms never revisited (${report.continuity.summary.neverRevisitedPercent}%); missed windows ` +
      Object.entries(report.continuity.summary.missedByWindow)
        .map(([name, count]) => `${name} ${count}`)
        .join(", "),
    `forward references: ${report.continuity.summary.forwardReferences} uses of material a later lesson teaches`,
    `etymology: ${summary.wordLessonsWithoutEtymologyHook} of ${summary.wordLessons} word-introducing lessons ` +
      `carry no etymology_hook; ${summary.wordLessonsWithoutVisibleEtymology} show the reader no origin ` +
      `in the body, and ${summary.wordLessonsWithEmptyEtymologyBlock} more only an empty etymology block ` +
      `(per track below)`,
    ...(report.writingStages
      ? [
          `writing stages: ${report.writingStages.summary.tracksCompleteAtPreA1}/${report.writingStages.summary.tracks} ` +
            `tracks prove the cumulative pre-A1 ladder; ${report.writingStages.summary.evidenceBlocks} evidence blocks, ` +
            `${report.writingStages.summary.invalidEvidenceBlocks} invalid; ` +
            `${report.writingStages.summary.missingTrackLevelStages} missing (track, level, stage) pairs`,
        ]
      : []),
    ...(report.gentleRamp
      ? [
          `super-gentle ramp: ${report.gentleRamp.summary.tracksWithDetectedCliffs}/` +
            `${report.gentleRamp.summary.tracks} tracks carry detected or unmeasured debt; ` +
            `${report.gentleRamp.summary.findings} named track/debt items`,
          `writing ramp: ${report.gentleRamp.summary.tracksWithNoWritingPractice} track(s) never practise writing; ` +
            `${report.gentleRamp.summary.tracksWhereWritingStartsLate} start after lesson one`,
          `gentleness measurement: ${report.gentleRamp.summary.atomMeasurementBlindLessons} lesson(s) ` +
            `remain atom-measurement blind`,
        ]
      : []),
    ...(report.levelGate
      ? [
          // VOCABULARY FIRST, and deliberately so (HL-C183). Spine coverage was
          // being quoted as the headline for a corpus that had not cleared
          // pre-A1: Spanish read "33/33 spine nodes" while teaching 267 words
          // against a 300-word pre-A1 floor and a 16,000-word C2 one. Spine
          // coverage measures FUNCTIONAL reach — a rung per can-do statement.
          // This measures whether there are enough words to stand on the rungs.
          // Printing it above the level line is what stops the wrong number
          // being read as completeness.
          `VOCABULARY vs HL09 §3.1 targets: ` +
            [...report.levelGate.tracks]
              .sort((a, b) => b.vocabulary - a.vocabulary || a.language.localeCompare(b.language))
              .slice(0, 5)
              .map((t) => {
                const next = t.inProgressAt ?? "C2";
                const target = report.levelGate!.vocabularyTargets[next];
                // TWO numbers, because printing only the first one misled a whole
                // session (HL-C195). `vocabulary` is the track's TOTAL headword
                // count; the level gate's criterion counts only headwords taught
                // AT OR BELOW the level in progress. Spanish read "227/300" while
                // the blocker said 48 — and sixteen new words on an A1 node moved
                // the blocker by zero. The second number is the one to author
                // against; the first is context.
                const atLevel = t.blockers.find((b) => b.criterion === "vocabulary");
                const scoped = atLevel ? target - atLevel.shortfall : t.vocabulary;
                return `${t.language} ${scoped}/${target} at-or-below ${next} (${t.vocabulary} total)`;
              })
              .join(", ") +
            `; ${report.levelGate.tracks.filter((t) => {
              const next = t.inProgressAt ?? "C2";
              return t.vocabulary < report.levelGate!.vocabularyTargets[next];
            }).length} of ${report.levelGate.tracks.length} tracks short of the level they are working on`,
          // NAMES, not just a count. This line printed the literal string "none" from
          // the day it was written until Spanish closed pre-A1, so its populated form
          // had never once been read — and it showed: "1 tracks at pre-A1" is a count
          // with a broken plural and no way to tell WHICH track. A reader who sees a
          // track arrive on the ladder wants to know which one, and the gate already
          // holds the answer in `tracks`. `attainedByLevel[l]` and the length of this
          // filter are the same number by construction (a track STOPS at exactly one
          // level), so naming them costs nothing in truthfulness and the count is
          // still printed beside the names.
          //
          // "ATTAINED" is what this line used to say, and it was the same class of
          // error the whole module exists to fix — one rung up. `touches` was
          // being read as `attained`; now `attained` was being read as a claim
          // about a READER. Every one of §3.1's criteria measures the CORPUS:
          // headword counts, verb counts, spine-node realization, reinforcement
          // windows, writing-stage evidence blocks. Not one of them scores a
          // person. "Spanish has attained pre-A1" therefore says a book covers
          // pre-A1, in a sentence shaped like "a reader of this book is a pre-A1
          // speaker" — and no exam item has ever been marked against any track.
          //
          // So the headline says what was measured, and the line under it says
          // what was not. The gate is unchanged; only the label is. Weakening a
          // criterion to match the humbler wording would be the same mistake in
          // the opposite direction.
          `levels with STRUCTURAL COVERAGE COMPLETE (HL09 §3.1 — coverage complete, performance UNVERIFIED): ` +
            `${CEFR_LEVELS.filter((l) => report.levelGate!.summary.attainedByLevel[l] > 0)
              .map((l) => {
                const names = report
                  .levelGate!.tracks.filter((t) => t.attained === l)
                  .map((t) => t.language)
                  .sort();
                return `${names.length} track${names.length === 1 ? "" : "s"} at ${l} (${names.join(", ")})`;
              })
              .join(", ") || "none"}; ` +
            `${report.levelGate!.summary.tracksOverstating} track(s) touch a level whose coverage is not complete`,
          `  ^ these five criteria measure the CORPUS — headwords, verbs, spine nodes, ` +
            `reinforcement windows, writing stages. None measures a learner. No track has had a ` +
            `single exam item scored against it, so no line above claims a reader can pass anything.`,
          // EVERY TRACK, NEAREST THE NEXT RUNG FIRST — and the reason it is a
          // table rather than another summary line is that the summary above is
          // true and useless for deciding what to do next. "23 track(s) touch a
          // level whose coverage is not complete" names no track, no criterion
          // and no distance, so the only way to act on it was to write a script.
          //
          // This is the whole backlog, derived. The gate already computes a
          // blocker per track with a shortfall in the criterion's own units; all
          // that was missing was printing it.
          //
          // GROUPED BY CRITERION, then sorted by shortfall ascending WITHIN a
          // group -- because "in the criterion's own units" means shortfalls
          // are NOT comparable across criteria. A first version sorted on the
          // bare number, and the claim written beside it ("the row order is the
          // priority order") was false the moment two criteria appeared: a
          // track blocked by `spine-nodes short 1` would sort above one needing
          // 79 headwords, while being the single track that authoring lessons
          // cannot advance at all. Every row happens to be vocabulary-blocked
          // today, so nothing would have caught it.
          //
          // That ordering is not decoration. When this was first printed it
          // showed telugu 79 and tamil 92 short of pre-A1 — the two tracks
          // nearest the first structurally complete level any non-pilot track
          // would reach — while recent effort had gone to malayalam (128) and
          // hindi (101). A count that hides which track is closest is how that
          // happens.
          "",
          // WHY EVERY BLOCKER, AND NOT THE WORST ONE (HL-C427)
          //
          // This printed ONE blocker per track, chosen by
          // `sort((a, b) => b.shortfall - a.shortfall)[0]` and called the worst.
          // Shortfalls are in each criterion\'s own units, and the units differ by
          // two orders of magnitude: vocabulary counts headwords (79-257),
          // reinforcement counts atoms (13-78), verb-vocabulary counts verbs
          // (1-29), atom-budget counts lessons (1-5), spine-nodes counts nodes (1).
          //
          // So `vocabulary` won for all 23 tracks, every time, and
          // `verb-vocabulary` and `atom-budget` could NEVER be shown. They were not
          // occasionally hidden -- they were structurally unprintable, and neither
          // has ever appeared in a plan. Measured when this was fixed: the gate
          // holds 64 blockers across 23 tracks (vocabulary 23, verb-vocabulary 16,
          // reinforcement 15, atom-budget 8, spine-nodes 2) and this ladder showed
          // 23 of them.
          //
          // §3.1 is a CONJUNCTION, so showing the first failing criterion presents
          // a necessary condition as if it were sufficient. Every per-track
          // estimate taken from the old ladder -- "telugu is 79 words from pre-A1"
          // among them -- was a lower bound on a number nobody had seen.
          //
          // The irony is that the unit rule was already known here: the test for
          // this block says a first version "would have ranked a track needing one
          // spine node above one needing 79 headwords". The guard was applied to
          // the row ORDERING and not to the SELECTION, one line apart.
          //
          // Grouping by criterion had to go with it: a track with four blockers
          // cannot sit in one group. Rows now order by HOW MANY criteria are left,
          // which is unit-free and is the honest reading of "nearest".
          "per-track ladder (HL09 §3.1), fewest criteria left first, " +
            "every blocker listed because §3.1 is a conjunction " +
            "(shortfalls are in each criterion's own units and never compare across criteria):",
          ...[...report.levelGate.tracks]
            .map((track) => {
              const next = track.inProgressAt ?? "C2";
              const target = report.levelGate!.vocabularyTargets[next];
              const vocabulary = track.blockers.find((b) => b.criterion === "vocabulary");
              // The AT-OR-BELOW count, not the track total, for the reason the
              // vocabulary line above already gives: the total is context and
              // the scoped number is the one to author against. A track with no
              // vocabulary blocker is not short, so its scoped count is its
              // target.
              const scoped = vocabulary ? target - vocabulary.shortfall : target;
              // Sorted by criterion NAME, not by shortfall: the numbers are in
              // different units, so any ordering among them would be the same
              // mistake this block exists to correct.
              const blockers = [...track.blockers].sort((a, b) =>
                a.criterion.localeCompare(b.criterion),
              );
              return { track, next, target, scoped, blockers };
            })
            .sort(
              (a, b) =>
                // A track with no blocker has cleared C2; zero sorts first, which
                // is correct here -- it has the fewest criteria left of anyone.
                a.blockers.length - b.blockers.length ||
                a.track.language.localeCompare(b.track.language),
            )
            .map(({ track, next, target, scoped, blockers }) => {
              const complete = track.attained ?? "none";
              const summary =
                blockers.length === 0
                  ? "no blocker — ladder complete"
                  : `${blockers.length} blocker${blockers.length === 1 ? "" : "s"}: ` +
                    blockers.map((b) => `${b.criterion} ${b.shortfall}`).join(", ");
              return (
                `  ${track.language.padEnd(11)} touches ${String(track.touches ?? "-").padEnd(6)} ` +
                `complete ${complete.padEnd(6)} working ${next.padEnd(6)} ` +
                `vocabulary ${scoped}/${target} — ${summary}`
              );
            }),
        ]
      : []),
    ...(report.chapters
      ? [
          `${report.chapters.summary.chaptersWithoutCapability} of ${report.chapters.summary.bookChapters} book chapters without an HL05 capability; ` +
            `${report.chapters.summary.payoffsNotRepresentative} payoffs below the ${report.chapters.summary.payoffRepresentativeness} representativeness floor; ` +
            `${report.chapters.summary.cleanTracks} tracks already clean`,
        ]
      : []),
    "",
    "Longest effective lessons:",
  ];
  for (const lesson of [...report.duration.violations]
    .sort((a, b) => b.effectiveSeconds - a.effectiveSeconds || a.lessonId.localeCompare(b.lessonId))
    .slice(0, 20)) {
    lines.push(
      `  ${lesson.lessonId}: ${lesson.effectiveSeconds}s ` +
        `(declared ${lesson.declaredSeconds}s, computed ${lesson.computedSeconds}s; ${lesson.reasons.join("+")})`,
    );
  }
  lines.push("", ...renderModalitySection(report.modality));
  lines.push("", ...renderEtymologyCoverage(report.etymologyCoverage));
  lines.push("");
  return `${lines.join("\n")}\n`;
}

/**
 * The HL08 modality section: "how much of this can I do in the car?"
 *
 * Whole-corpus percentage first, then per-track counts, then the chapter numbers a
 * commuter plans around. The full per-chapter prefix table lives in the JSON view —
 * there are hundreds of chapters — so the text companion prints each track's totals
 * and then names only the chapters whose prefix is 0, which are the ones that cannot
 * be started in the car at all and therefore the ones worth remediating first.
 */
function renderModalitySection(modality: CurriculumGapReport["modality"]): string[] {
  const lines = [
    "Modality (HL08) — derived from lesson type and block structure, never from `skills`:",
    `  ${modality.voice} voice, ${modality.sight} sight, ${modality.pen} pen ` +
      `of ${modality.totalLessons} lessons; ${modality.drivablePercent}% drivable`,
    `  tables of more than ${modality.maxLinearisableTableColumns} column(s) count as sight`,
    // The book prints every block, so the voice/sight/pen counts above describe the
    // book. Drivability is counted on the CORE — the lesson minus its detachable
    // writing segments — because that is what a hands-free view can deliver. The two
    // numerators are identical until a track carries an interspersed writing segment,
    // and this line is where the difference becomes visible instead of silent.
    `  ${modality.coreVoice} lessons have a voice CORE; ` +
      `${modality.lessonsWithWritingSegments} carry a detachable writing segment ` +
      `(${modality.coreVoice - modality.voice} rescued for the hands-free view)`,
  ];
  for (const track of modality.tracks) {
    const rescued = track.coreVoice - track.voice;
    lines.push(
      `  ${track.language}: ${track.voice} voice, ${track.sight} sight, ${track.pen} pen; ` +
        `${track.drivablePercent}% drivable; ${track.chapters.length} chapters, ` +
        `${track.drivablePrefixTotal} lessons reachable in chapter-prefix order` +
        (rescued > 0 ? `; ${rescued} rescued by a detachable writing segment` : ""),
    );
  }

  const blocked = modality.tracks.flatMap((track) =>
    track.chapters.filter((chapter) => chapter.drivablePrefix === 0),
  );
  const byContent = blocked.filter((chapter) => chapter.unstartable === "lesson-content");
  lines.push(
    "",
    `Chapters that cannot be started by ear (drivable prefix 0): ${blocked.length}`,
    `  ${blocked.length - byContent.length} open on a writing or reading lesson (honest by type); ` +
      `${byContent.length} open on another lesson whose core needs eyes or hands (by content)`,
  );
  // The by-content chapters are listed first: they are the ones a rewording can move.
  for (const chapter of [
    ...byContent,
    ...blocked.filter((chapter) => chapter.unstartable !== "lesson-content"),
  ].slice(0, 20)) {
    lines.push(
      `  ${chapter.language} ch${chapter.chapter}: 0 of ${chapter.lessonCount} ` +
        `(first blocker ${chapter.firstNonVoiceLesson ?? "n/a"}) — by ` +
        `${chapter.unstartable === "lesson-type" ? "type" : "content"}`,
    );
  }

  lines.push("", `Modality findings (report-only): ${modality.findings.length}`);
  for (const finding of modality.findings.slice(0, 20)) {
    lines.push(`  ${clean(finding.code)}: ${clean(finding.message)}`);
  }
  return lines;
}
