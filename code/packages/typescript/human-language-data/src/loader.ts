// The filesystem boundary. Everything impure lives here: it reads the curriculum
// directory off disk and hands strings to the pure parse/build/validate core.
// This is the only module that needs the `filesystem` capability.
//
// ---------------------------------------------------------------------------
// Every JSON read in this file goes through `shard.ts`. None of them parse.
// ---------------------------------------------------------------------------
//
// A ledger is read one of exactly two ways:
//
//   readMaybeSharded(path, merge)   the ledger may live as `X.d/`; merge folds
//                                   the shards back into the document
//   readLedgerFile(path)            the ledger is one file, and if an `X.d/`
//                                   ever appears beside it this REFUSES
//
// Never `JSON.parse(readFileSync(...))`. That form was how seventeen reads in
// this file came to skip, all at once, four controls that `shard.ts` applies:
// the symlink refusal (a committed `core/spine.json -> ~/.aws/credentials` is
// refused rather than followed), the `__proto__`/`constructor`/`prototype`
// rejection, the parse-error scrubbing that keeps V8 from splicing file bytes
// into a CI log, and — since HL21 — the check that the file being opened has
// not been superseded by a sibling `X.d/`.
//
// That last one is the reason this convention is worth stating rather than just
// following. `chapters.d/`, `curriculum.d/` and `core/book-generation.d/` are
// now the source of truth, and the `.json` beside each is a GENERATED artifact
// that is current only until somebody edits a shard. A bare parse of one of
// those reads stale data that parses cleanly, validates cleanly, and is wrong —
// no exception, no diagnostic, just a quietly older corpus. `readLedgerFile`
// turns that into an error naming the directory that actually holds the data.
//
// `readFileSync` still appears below, for `.tex` sources and for font binaries.
// Those are not ledgers and have no sharded form.

import { readFileSync, readdirSync, existsSync } from "node:fs";
import { scanFontDeclarations } from "./font-declarations.js";
import { readFile } from "node:fs/promises";
import { join, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  type ModalityManifest,
  type ModalityManifestLesson,
} from "./modality-manifest.js";
import {
  readModalityManifestOwners,
  readModalityManifestOwnersAsync,
} from "./modality-shards.js";
import type { TrackGentleRamp } from "./gentle-ramp.js";
import { assertGentleRampSnapshotsRetired } from "./gentle-ramp-retirement.js";
import {
  narrationLessonIdentityIndex,
  narrationLessonIdentityIndexBatch,
} from "./generated-hash-shards.js";
import { buildCurriculumGapReport, type CurriculumGapReportInput } from "./report.js";
import { buildDataset, parseLesson, readLessonSource, type LessonSourceBody, type ParsedLesson } from "./parse.js";
import { lessonCacheFor, type LessonCache } from "./lesson-cache.js";
import {
  EXAM_CONTENT_DIMENSIONS,
  type ExamContentDimension,
  type ExamInventory,
} from "./exam-inventory.js";
import { readExamInventoryOwnersIfPresent } from "./exam-inventory-shards.js";
import { parseTaskShapeInventory, type TaskShapeInventory } from "./task-shapes.js";
import {
  LedgerParseError,
  isSharded,
  mergeCurriculumShards,
  mergeMetaAndList,
  readLedgerFile,
  readMaybeSharded,
} from "./shard.js";
import {
  attachCurriculumLessonMemberships,
  type AuthoredLanguageCurriculum,
} from "./curriculum-membership.js";
import {
  readCurriculumMembershipOwners,
  readCurriculumMembershipOwnersBatchAsync,
} from "./curriculum-membership-shards.js";
import { CEFR_LEVELS, type CefrLevel } from "./levels.js";
import { mergeScriptInventoryShards } from "./script-shards.js";
import {
  parseAssessmentContract,
  parseAssessmentPolicy,
  type AssessmentContract,
  type AssessmentPolicy,
} from "./assessment.js";
import { artifactExists } from "./artifact-presence.js";
import type { LedgerLetter, LetterLedger } from "./letter-ledger.js";
import {
  type SoundTagRegistry,
} from "./sound-tags.js";
import { readSoundTagRegistryOwners } from "./sound-tag-shards.js";
import {
  readReadingReachFloorOwners,
  type ReadingReachFloorRegistry,
} from "./reading-reach-floor-shards.js";
import type {
  BookChapter,
  BookCorpus,
  ChapterPolicy,
  CurriculumSpine,
  Dataset,
  LanguageCurriculum,
  LanguageRegistry,
  Script,
  ScriptData,
  Taxonomy,
  TrackChapters,
  GrammarSlotInventory,
  MetalanguageInventory,
  TrackGrammarCells,
} from "./types.js";

/** Default curriculum root: code/learning/human-languages, relative to this package. */
/**
 * Directory entries in a stable order.
 *
 * `readdirSync` returns whatever the filesystem hands back, which differs
 * between APFS and ext4 and shifts as files are added. That leaked once
 * already: the cross-track cousin join resolved ties by "whichever lesson the
 * corpus yielded first", so reversing the corpus changed the printed cousin for
 * 35 lessons. That module now carries a total order of its own — but every
 * other consumer inherits this iteration order, and one of the chapter reads
 * below was ALREADY sorting, so the convention existed and had simply not been
 * applied everywhere. Sorting here removes the class of problem rather than the
 * one instance that happened to be found.
 */
function sortedEntries(root: string) {
  return readdirSync(root, { withFileTypes: true }).sort((a, b) =>
    a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
  );
}

/**
 * A track id, and therefore a directory name this file is willing to build a
 * path out of.
 *
 * One constant rather than the four hand-written copies that were here, because
 * they had already drifted: `loadTaskShapeInventory` and `loadTrackLessons`
 * used different patterns for the same thing, and `loadTrackGrammarCells` and
 * `trackScript` had none at all. A guard that is spelled differently in each
 * place it appears is a guard whose absence in the fifth place nobody notices.
 *
 * Anchored at both ends, and `$` in JavaScript means end-of-input rather than
 * end-of-line unless `m` is set — so `"spanish\n../../etc"` does not slip past.
 * It admits no `/`, no `\`, no `:` and no `.`, which makes it strictly stronger
 * than `assertRelativeManifestPath`: there is no relative traversal, no
 * drive-qualified `D:\…` and no UNC `\\server\share` that can satisfy it.
 * That is why the manifest-path helper is not additionally needed here — an id
 * that matches this cannot be any of the shapes that helper exists to catch.
 *
 * Must start with a letter, so a directory like `_fonts` or `0-scratch` is
 * refused rather than treated as a track.
 */
const TRACK_ID = /^[a-z][a-z0-9-]*$/;

export function defaultCurriculumRoot(): string {
  const here = dirname(fileURLToPath(import.meta.url));
  // src/ -> human-language-data -> typescript -> packages -> code
  return join(here, "..", "..", "..", "..", "learning", "human-languages");
}

export function loadTaxonomy(root = defaultCurriculumRoot()): Taxonomy {
  const raw = readLedgerFile<{ version?: number; concepts?: Taxonomy["concepts"] }>(
    join(root, "concepts", "taxonomy.json"),
  );
  return { version: raw.version ?? 1, concepts: raw.concepts ?? {} };
}

export function loadLanguageRegistry(root = defaultCurriculumRoot()): LanguageRegistry {
  return readLedgerFile<LanguageRegistry>(join(root, "core", "languages.json"));
}

/** The reviewed, per-track vocabulary accepted in lesson `sounds:` fields. */
export function loadSoundTagRegistry(
  root = defaultCurriculumRoot(),
  registry = loadLanguageRegistry(root),
): SoundTagRegistry {
  return readSoundTagRegistryOwners(root, {
    expectedLanguages: registry.languages.map((language) => language.id),
  });
}

/** HL16: the universal five-minute, four-skill and writing-ramp contract. */
export function loadAssessmentPolicy(root = defaultCurriculumRoot()): AssessmentPolicy {
  return parseAssessmentPolicy(readLedgerFile(join(root, "core", "assessment-policy.json")));
}

export interface LoadedAssessmentContract {
  language: string;
  contract: AssessmentContract;
}

/**
 * Every track whose assessment contract is present and valid, parsed once.
 *
 * Absence is backlog. Invalidity is an error: treating a malformed contract as
 * absent would send the next contributor to create a second file while hiding
 * the broken one already in the tree.
 *
 * The presence probe is `artifactExists`, not `existsSync`, and the difference
 * is the whole point. `existsSync` answers "false" to both "no such file" and
 * "I was not allowed to look", so an unreadable `assessment.json` would read as
 * a track that has not written one yet — and the track would vanish from every
 * audit built on this list, taking its debt with it. Only ENOENT/ENOTDIR mean
 * absent here; anything else throws naming the errno.
 */
export function loadAssessmentContracts(
  root = defaultCurriculumRoot(),
): LoadedAssessmentContract[] {
  const policy = loadAssessmentPolicy(root);
  const registry = loadLanguageRegistry(root);
  const out: LoadedAssessmentContract[] = [];
  for (const track of registry.languages) {
    // BEFORE the join, not after. `loadLanguageRegistry` is an unchecked cast
    // over `core/languages.json`, so `id` is whatever that file says — and a
    // `"../../../../etc"` would otherwise be stat'ed and read outside the tree.
    // `auditTrackArtifacts` applies the same pattern, but it runs on the
    // contracts this function has ALREADY opened, which is too late to be the
    // guard. The comment on TRACK_ID above predicts exactly this: a rule spelled
    // in four places is a rule whose absence in the fifth nobody notices.
    if (!TRACK_ID.test(track.id)) {
      throw new Error(`assessment: registry declares unsafe track id '${String(track.id)}'`);
    }
    const path = join(root, track.id, "assessment.json");
    if (!artifactExists(path)) continue;
    out.push({
      language: track.id,
      contract: parseAssessmentContract(readLedgerFile(path), track.id, policy),
    });
  }
  return out;
}

/** Track ids whose complete assessment contract is present and valid. */
export function listAssessmentContracts(root = defaultCurriculumRoot()): string[] {
  return loadAssessmentContracts(root).map((entry) => entry.language);
}

/** Measured human-review evidence for every CEFR-rung mock in each valid contract. */
export interface HumanValidationStatus {
  language: string;
  level: CefrLevel;
  requiredMocks: number;
  validatedMocks: number;
  /** Mock ids whose evidence is absent, or whose declared evidence artifact is absent. */
  missingMocks: string[];
}

/**
 * Turn the policy's human-validation promise into schedulable evidence debt.
 *
 * Declaration and presence both count. A declared reference to a file that is
 * not on disk is still missing evidence; an absent optional reference remains
 * measurable without making the surrounding legacy contract unreadable.
 */
export function listHumanValidationStatuses(
  root = defaultCurriculumRoot(),
): HumanValidationStatus[] {
  return loadAssessmentContracts(root).flatMap(({ language, contract }) =>
    contract.levels.map((level) => {
      const missingMocks = level.fullMocks
        .filter((mock) => {
          if (mock.humanValidation === undefined) return true;
          const path = mock.humanValidation.split("#", 1)[0] ?? "";
          return !artifactExists(join(root, language, path));
        })
        .map((mock) => mock.id);
      return {
        language,
        level: level.level,
        requiredMocks: level.fullMocks.length,
        validatedMocks: level.fullMocks.length - missingMocks.length,
        missingMocks,
      };
    }),
  );
}

export interface ExternalExamCapstoneStatus {
  language: string;
  id: string;
  requiredAfterLevel: CefrLevel;
  name: string;
  complete: boolean;
  missingArtifacts: string[];
}

/** Declared non-CEFR-mapped external capstones and whether their artifacts exist. */
export function listExternalExamCapstones(root = defaultCurriculumRoot()): ExternalExamCapstoneStatus[] {
  const out: ExternalExamCapstoneStatus[] = [];
  for (const { language, contract } of loadAssessmentContracts(root)) {
    for (const capstone of contract.externalCapstones) {
      const references = [
        ...Object.values(capstone.skills).flatMap((skill) => skill.taskInventory),
        ...Object.values(capstone.additionalComponents).flatMap((component) => component.taskInventory),
        ...capstone.fullMocks.flatMap((mock) => [
          ...(mock.paper === undefined ? [] : [mock.paper]),
          mock.rubric,
          mock.answerKey,
          ...(mock.humanValidation === undefined ? [] : [mock.humanValidation]),
        ]),
      ];
      // `artifactExists`, not `existsSync`: an EACCES here would have reported a
      // capstone's artifacts as missing on the strength of never having looked.
      const missingDeclarations = capstone.fullMocks
        .flatMap((mock) => [
          ...(mock.paper === undefined ? [`fullMocks[${mock.id}].paper (not declared)`] : []),
          ...(mock.humanValidation === undefined
            ? [`fullMocks[${mock.id}].humanValidation (not declared)`]
            : []),
        ]);
      const missingArtifacts = [...new Set([
        ...missingDeclarations,
        ...references
          .map((reference) => reference.split("#", 1)[0]!)
          .filter((reference) => !artifactExists(join(root, language, reference))),
      ])];
      out.push({
        language,
        id: capstone.id,
        requiredAfterLevel: capstone.requiredAfterLevel,
        name: capstone.target.name,
        complete: missingArtifacts.length === 0,
        missingArtifacts,
      });
    }
  }
  return out;
}

/** Load and validate one `<track>/task-shapes/<level>.json` inventory. */
export function loadTaskShapeInventory(
  language: string,
  level: string,
  root = defaultCurriculumRoot(),
): TaskShapeInventory {
  if (!TRACK_ID.test(language) || !/^(pre-a1|a1|a2|b1|b2|c1|c2)$/i.test(level)) {
    throw new Error("task shapes: unsafe language or level path");
  }
  const path = join(root, language, "task-shapes", `${level.toLowerCase()}.json`);
  const inventory = parseTaskShapeInventory(readLedgerFile(path), language);
  if (inventory.level.toLowerCase() !== level.toLowerCase()) {
    throw new Error(`task shapes: ${language}/${level} file declares level ${inventory.level}`);
  }
  return inventory;
}

/** Valid task-shape inventories present in the registry, ordered by track and level. */
export function listTaskShapeInventories(root = defaultCurriculumRoot()): Array<{ language: string; level: CefrLevel }> {
  const registry = loadLanguageRegistry(root);
  const found: Array<{ language: string; level: CefrLevel }> = [];
  for (const track of registry.languages) {
    for (const current of CEFR_LEVELS) {
      const path = join(root, track.id, "task-shapes", `${current.toLowerCase()}.json`);
      if (!existsSync(path)) continue;
      const inventory = loadTaskShapeInventory(track.id, current, root);
      if (inventory.level !== current) {
        throw new Error(`task shapes: ${track.id}/${current} file declares level ${inventory.level}`);
      }
      found.push({ language: track.id, level: current });
    }
  }
  return found;
}

/** Load the sharded reading-reach ratchet against independent task-shape identities. */
export function loadReadingReachFloors(
  root = defaultCurriculumRoot(),
): ReadingReachFloorRegistry {
  return readReadingReachFloorOwners(root, {
    expectedInventories: listTaskShapeInventories(root),
  });
}

/**
 * The shared can-do spine, from `core/spine.d/` if it exists and `core/spine.json`
 * if it does not (HL21).
 *
 * The fallback remains for fixtures and unmigrated ledgers. In the real corpus
 * the monolith is absent: Language Ladder's build-time virtual module uses this
 * same shard projection before browser code is emitted.
 */
export function loadCurriculumSpine(root = defaultCurriculumRoot()): CurriculumSpine {
  return readMaybeSharded<CurriculumSpine>(
    join(root, "core", "spine.json"),
    (shards) => mergeMetaAndList(shards, "nodes") as unknown as CurriculumSpine,
  );
}

/** HL10 section 7.5: the metalanguage ramp -- the words for talking about language. */
export function loadMetalanguage(root = defaultCurriculumRoot()): MetalanguageInventory {
  return readLedgerFile<MetalanguageInventory>(join(root, "core", "metalanguage.json"));
}

/** HL10 section 5.1: the universal grammar-slot inventory, generated and committed. */
export function loadGrammarSlots(root = defaultCurriculumRoot()): GrammarSlotInventory {
  return readLedgerFile<GrammarSlotInventory>(join(root, "core", "grammar-slots.json"));
}

/** HL10 section 5: one track's filling of those slots, with its prerequisite ordering. */
export function loadTrackGrammarCells(
  language: string,
  root = defaultCurriculumRoot(),
): TrackGrammarCells {
  // `language` is interpolated straight into a path, and `join` NORMALISES an
  // embedded `..` rather than refusing it — so `"../../.."` reaches out of the
  // curriculum root entirely and the trailing `grammar-cells.json` is no
  // protection. Every sibling loader that interpolates a track id already
  // allowlists it (`loadTaskShapeInventory`, `loadExamInventory`,
  // `loadTrackLessons`, `book-cli`'s `manifestPath`); this one was the gap.
  //
  // Both callers pass the literal `"spanish"`, which is exactly when the guard
  // is free — and this is an EXPORTED function, so the callers it has today are
  // not the callers it will have.
  if (!TRACK_ID.test(language)) {
    throw new Error(`grammar cells: refusing unsafe language id '${language}'`);
  }
  return readLedgerFile<TrackGrammarCells>(join(root, language, "grammar-cells.json"));
}

/** Read the canonical curriculum owners before lesson membership is projected. */
export function loadAuthoredLanguageCurricula(
  root = defaultCurriculumRoot(),
): AuthoredLanguageCurriculum[] {
  const out: AuthoredLanguageCurriculum[] = [];
  for (const { path } of authoredCurriculumSources(root)) {
    out.push(
      readMaybeSharded<AuthoredLanguageCurriculum>(
        path,
        (shards) => mergeCurriculumShards(shards) as unknown as AuthoredLanguageCurriculum,
      ),
    );
  }
  return out.sort((left, right) => left.language.localeCompare(right.language));
}

function authoredCurriculumSources(root: string): Array<{ name: string; path: string }> {
  const out: Array<{ name: string; path: string }> = [];
  for (const track of sortedEntries(root)) {
    if (!track.isDirectory()) continue;
    const path = join(root, track.name, "curriculum.json");
    // A migrated track may have only curriculum.d; never silently drop it.
    if (!existsSync(path) && !isSharded(path)) continue;
    out.push({ name: track.name, path });
  }
  return out;
}

/** Read each track's executable shared-spine map with derived lesson arrays. */
export function loadLanguageCurricula(root = defaultCurriculumRoot()): LanguageCurriculum[] {
  return loadAuthoredLanguageCurricula(root).map((authored) =>
    attachCurriculumLessonMemberships(
      authored,
      readCurriculumMembershipOwners(root, authored.language).owners,
    ),
  );
}

/** Read every canonical membership owner through bounded pinned directory handles. */
export async function loadLanguageCurriculaAsync(
  root = defaultCurriculumRoot(),
): Promise<LanguageCurriculum[]> {
  const sources = authoredCurriculumSources(root);
  if (sources.length === 0) return [];
  // Pin/read owner directories while authored shards are being parsed. These
  // independent source sets are validated against each other before assembly.
  const ownersPromise = readCurriculumMembershipOwnersBatchAsync(
    root, sources.map((source) => source.name),
  );
  let authored: AuthoredLanguageCurriculum[];
  try {
    authored = loadAuthoredLanguageCurricula(root);
  } catch (cause) {
    await ownersPromise.catch(() => undefined);
    throw cause;
  }
  const owners = await ownersPromise;
  if (authored.length !== sources.length ||
      authored.some((curriculum) => !owners.has(curriculum.language))) {
    throw new Error("authored curriculum languages do not match owner directories");
  }
  return authored.map((curriculum) => attachCurriculumLessonMemberships(
    curriculum,
    owners.get(curriculum.language)!.owners,
  ));
}

/** Read one track's curriculum without scanning every other track's owners. */
export function loadTrackLanguageCurriculum(
  language: string,
  root = defaultCurriculumRoot(),
): LanguageCurriculum | undefined {
  if (!TRACK_ID.test(language)) throw new Error(`unsafe language id '${language}'`);
  const path = join(root, language, "curriculum.json");
  if (!existsSync(path) && !isSharded(path)) return undefined;
  const authored = readMaybeSharded<AuthoredLanguageCurriculum>(
    path,
    (shards) => mergeCurriculumShards(shards) as unknown as AuthoredLanguageCurriculum,
  );
  return attachCurriculumLessonMemberships(
    authored,
    readCurriculumMembershipOwners(root, language).owners,
  );
}

/**
 * Read each track's authored chapter capability ledger (HL05).
 *
 * Tracks without a `chapters.json` are skipped rather than defaulted. That is
 * deliberate: an absent ledger means "not yet authored", which the gap report must
 * be able to distinguish from "authored and empty". Inventing a placeholder here
 * would erase exactly the debt the report exists to measure.
 */
export function loadTrackChapters(root = defaultCurriculumRoot()): TrackChapters[] {
  const out: TrackChapters[] = [];
  for (const track of sortedEntries(root)) {
    if (!track.isDirectory()) continue;
    const path = join(root, track.name, "chapters.json");
    // `existsSync(path) || isSharded(path)`, and the second half is load-bearing
    // rather than defensive. HL21 DELETES the monolith of a sharded ledger, so
    // for every migrated track `existsSync` is now false — and this loop's
    // `continue` means "this track has not authored a chapter ledger yet".
    //
    // With only the `existsSync` half, migrating a track would therefore drop it
    // from the corpus entirely, and drop it SILENTLY: the gap report is designed
    // to treat an absent ledger as honest un-authored debt rather than an error,
    // so twenty tracks' chapters would vanish and every gate would go green on
    // the smaller corpus. That is the failure this whole file's docstring above
    // is about, arriving through the migration instead of through an author.
    if (!existsSync(path) && !isSharded(path)) continue;
    const track_ = readMaybeSharded<TrackChapters>(
      path,
      (shards) => mergeMetaAndList(shards, "chapters") as unknown as TrackChapters,
    );
    validateTrackChapterLabels(track_);
    out.push(track_);
  }
  return out.sort((left, right) => left.language.localeCompare(right.language));
}

/** Shared label gate for ordinary loads and a full shard check's reused fold. */
export function validateTrackChapterLabels(track_: TrackChapters): void {
  for (const chapter of track_.chapters ?? []) {
    // A chapter's `label` is interpolated RAW into `\label{...}` by the book
    // generator -- the one author-controlled field in that file with no guard,
    // while titles go through the LaTeX escaper, output paths through
    // `safeOutput`, activity ids through their own regex, and script commands
    // through `/^[A-Za-z@]+$/`.
    //
    // Left raw, a label of `ch:x}\immediate\write18{id}{` closes the brace and
    // emits a live control sequence into a generated .tex. Today's builds run
    // plain `latexmk -xelatex` with no `-shell-escape`, so `\write18` would be
    // refused -- but `\input` and `\openout` would not be, and "the compiler
    // flag saves us" is not a property this file can see or keep.
    //
    // The allowlist matches every label convention the corpus already uses:
    // `ch:greetings`, `ch:fa-alefbe`, `ch:persian-greetings`, `ch:zh-components`.
    if (typeof chapter.label !== "string" || !/^[A-Za-z0-9:_-]+$/.test(chapter.label)) {
      throw new Error(
        `${track_.language} chapter ${chapter.chapter}: label must match /^[A-Za-z0-9:_-]+$/, got '${chapter.label}'`,
      );
    }
  }
}

/**
 * Read the tunable chapter policy. Unlike the ledgers above, this file is required:
 * a missing policy would silently disable the payoff and ramp rules, and a gate that
 * quietly stops running is worse than one that fails loudly.
 */
export function loadChapterPolicy(root = defaultCurriculumRoot()): ChapterPolicy {
  const policy = readLedgerFile<ChapterPolicy>(join(root, "core", "chapter-policy.json"));

  // Validate the budgets, because the alternative is a gate that reads zero and looks
  // clean. `JSON.parse` turns `1e999` into `Infinity`, and `newTarget.size > Infinity`
  // is false for every lesson in the corpus — so a single typo publishes "0 violations",
  // which is indistinguishable in the report from "measured, found none". A string or an
  // object budget fails the same way. That silent-disable is the exact failure this
  // function's own docstring warns about, and it was unchecked.
  //
  // Required, not optional, for the atom budgets: `measureRamp` reads them with no
  // default, so a policy file missing them yields `undefined` and the same silent zero.
  const budgets: ReadonlyArray<readonly [keyof ChapterPolicy, boolean]> = [
    ["maxNewAtomsPerLesson", true],
    ["maxNewAtomsPerChapter", true],
    ["maxLinearisableTableColumns", false],
    ["maxNewGlyphsPerLesson", false],
    ["maxNewScriptSystemsPerLesson", false],
    ["maxNewLettersPerScriptSegment", false],
    ["minLessonsBetweenScriptSegments", false],
  ];
  for (const [key, required] of budgets) {
    const value = policy[key];
    if (value === undefined) {
      if (required) {
        throw new Error(`chapter-policy.json: ${key} is required and missing`);
      }
      continue;
    }
    if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
      throw new Error(
        `chapter-policy.json: ${key} must be a non-negative integer, got ${JSON.stringify(value)}`,
      );
    }
  }
  return policy;
}

/** Read a braced LaTeX command argument without truncating nested formatting commands. */
export function chapterTitleFromTex(tex: string, fallback: string): string {
  const command = /\\chapter(?:\s*\[[^\]]*\])?\s*\{/.exec(tex);
  if (!command) return fallback;
  const openingBrace = command.index + command[0].lastIndexOf("{");
  let depth = 1;
  for (let index = openingBrace + 1; index < tex.length; index += 1) {
    const character = tex[index];
    const escaped = index > 0 && tex[index - 1] === "\\";
    if (!escaped && character === "{") depth += 1;
    if (!escaped && character === "}") {
      depth -= 1;
      if (depth === 0) return tex.slice(openingBrace + 1, index);
    }
  }
  return fallback;
}

/**
 * Load the existing authored LaTeX books losslessly. The short Markdown lessons
 * remain the smallest teaching units; chapters are the narrative and sequencing
 * layer around them. Keeping both in the data package prevents an app or future
 * book generator from silently forgetting either source.
 */
export function loadBookCorpus(root = defaultCurriculumRoot()): BookCorpus {
  const books: BookCorpus["books"] = [];
  for (const track of sortedEntries(root)) {
    if (!track.isDirectory()) continue;
    const bookDir = join(root, track.name, "book");
    const frontmatter = join(bookDir, "frontmatter.tex");
    const backmatter = join(bookDir, "backmatter.tex");
    const chaptersDir = join(bookDir, "chapters");
    // `book.tex` is an on-demand projection, so the two authored halves are
    // the durable evidence that this track owns a book. Requiring the retired
    // generated root here would silently erase every migrated track from data
    // consumers even though its chapters and canonical generation owners are
    // still present.
    if (
      !existsSync(frontmatter) ||
      !existsSync(backmatter) ||
      !existsSync(chaptersDir)
    ) continue;

    const chapters: BookChapter[] = [];
    for (const file of readdirSync(chaptersDir).sort()) {
      const match = /^ch(\d+)-(.+)\.tex$/.exec(file);
      if (!match) continue;
      const tex = readFileSync(join(chaptersDir, file), "utf8");
      const title = chapterTitleFromTex(tex, match[2]);
      chapters.push({
        language: track.name,
        chapter: Number(match[1]),
        slug: match[2],
        title,
        source: `${track.name}/book/chapters/${file}`,
        tex,
      });
    }
    // Directory order is string order, so `ch100-...` lands between `ch10-...`
    // and `ch11-...` once a track passes ninety-nine chapters. Consumers read
    // this list as the book's chapter order, which is numeric -- the same rule
    // `chapterInputsFor` applies when it writes book.tex.
    chapters.sort((left, right) => left.chapter - right.chapter);
    books.push({
      language: track.name,
      entrypoint: `${track.name}/book/book.tex`,
      chapters,
    });
  }
  return { books: books.sort((a, b) => a.language.localeCompare(b.language)) };
}

/**
 * A track may declare its own script in `<track>/track.json` (`{ "script": "hebrew" }`),
 * so adding a new-script language needs no edit to the built-in map. Returns
 * `undefined` when there's no declaration, and the parser falls back to the map.
 */
export function trackScript(root: string, trackName: string): Script | undefined {
  // Allowlisted before the `join`, like every other exported loader that
  // interpolates a track id. `join` NORMALISES an embedded `..` rather than
  // refusing it, so `"../../../.."` reaches any `track.json` on the machine and
  // this function hands back its `script` field.
  //
  // THROWS rather than returning `undefined`, even though `undefined` is this
  // function's answer for every other kind of unusable declaration. A caller
  // that passed a traversing id has a bug or is hostile; folding that into the
  // ordinary "no declaration, use the built-in map" answer would let it retry
  // silently. The `catch` below deliberately sits inside the guard, not around
  // it, so a refusal cannot be swallowed by it.
  if (!TRACK_ID.test(trackName)) {
    throw new Error(`track script: refusing unsafe track id '${trackName}'`);
  }
  const p = join(root, trackName, "track.json");
  if (!existsSync(p)) return undefined;
  try {
    // Through the guarded door. Previously this FOLLOWED a symlinked
    // `track.json` and read whatever it pointed at; now such a file is refused
    // and the catch below RETHROWS it. Only a parse failure falls back to the
    // built-in map — see the catch for why that distinction is load-bearing.
    const t = readLedgerFile<{ script?: unknown }>(p);
    return typeof t?.script === "string" ? t.script : undefined;
  } catch (error) {
    // ONLY a parse failure falls back. This was a bare `catch {}`, which was
    // true to its comment when a parse was the only thing that could go wrong —
    // and stopped being true the moment `readLedgerFile` grew the symlink
    // refusal, the dangerous-key rejection and the sharded-sibling check.
    //
    // The consequence here is not abstract. `parse.ts` resolves an absent
    // script to the built-in map and ultimately to `latin`, so a track that
    // declares its script ONLY in `track.json` would have been silently
    // re-parsed as Latin because an antivirus scanner held the file for a
    // moment. Swallowing "I could not tell" is the exact fault `isAbsentErrno`
    // was written to remove; it is not better one layer up.
    if (error instanceof LedgerParseError) return undefined;
    throw error;
  }
}

/**
 * Told, for each track the lesson cache served, the content address its lessons
 * were served under — see `loadLessons`'s `onCacheKey`.
 */
export type LessonCacheKeyObserver = (language: string, key: string) => void;

/** Read every track's lessons/*.md into parsed lessons. */
export function loadTrackLessons(
  language: string,
  root = defaultCurriculumRoot(),
  onCacheKey?: LessonCacheKeyObserver,
): ParsedLesson[] {
  const input = trackLessonInputs(language, root);
  if (input === undefined) return [];
  const { lessonsDir, script, files } = input;
  // `undefined` everywhere except inside the test suite, and there only for the
  // real curriculum root — see `lesson-cache.ts`. Every CLI process and
  // generator takes the plain branch, which is this function exactly as it was
  // before the cache existed.
  const cache = lessonCacheFor(root);
  if (cache === undefined) {
    return files.map((file) =>
      parseLesson(readFileSync(join(lessonsDir, file), "utf8"), language, script),
    );
  }
  return cachedTrackLessons(cache, lessonsDir, files, language, script, onCacheKey);
}

/** The shared guards and sorted filename list for both source-reading routes. */
function trackLessonInputs(language: string, root: string): {
  lessonsDir: string;
  script: Script | undefined;
  files: string[];
} | undefined {
  // Validated FIRST, before the id reaches a path at all. It used to run after
  // the `join` and after the `existsSync` probe, which left an existence
  // oracle: a traversing id returned `[]` when the target had no `lessons/`
  // subdirectory and threw when it did, so the return value answered "does
  // <arbitrary path>/lessons exist" for any path on the machine. No read
  // happened past the guard, so this was disclosure only — but a check placed
  // after the thing it guards is not a check.
  if (!TRACK_ID.test(language)) throw new Error(`unsafe language id '${language}'`);
  const lessonsDir = join(root, language, "lessons");
  if (!existsSync(lessonsDir)) return undefined;
  const script = trackScript(root, language);
  const files = readdirSync(lessonsDir)
    .sort()
    .filter((file) => file.endsWith(".md"));
  return { lessonsDir, script, files };
}

/**
 * Read a track's exact source bytes with a fixed number of in-flight opens.
 * The indexed writes preserve filename order even when reads finish out of
 * order. On failure all already-started readers drain before we reject, so a
 * test teardown or caller never races an abandoned file operation.
 *
 * Exported from this filesystem module for a small deterministic bound test;
 * the package index does not expose this implementation detail.
 */
export async function readLessonSourcesBounded(
  lessonsDir: string,
  files: readonly string[],
  reader: (path: string) => Promise<Buffer> = readFile,
): Promise<{ name: string; bytes: Buffer }[]> {
  const sources = new Array<{ name: string; bytes: Buffer }>(files.length);
  let cursor = 0;
  let failed = false;
  let firstError: unknown;
  const readers = Array.from({ length: Math.min(16, files.length) }, async () => {
    while (!failed && cursor < files.length) {
      const index = cursor++;
      const name = files[index]!;
      try {
        sources[index] = { name, bytes: await reader(join(lessonsDir, name)) };
      } catch (error) {
        if (!failed) firstError = error;
        failed = true;
      }
    }
  });
  await Promise.all(readers);
  if (failed) throw firstError;
  return sources;
}

/** Async counterpart of `loadTrackLessons`, with identical guards and keys. */
export async function loadTrackLessonsAsync(
  language: string,
  root = defaultCurriculumRoot(),
  onCacheKey?: LessonCacheKeyObserver,
): Promise<ParsedLesson[]> {
  const input = trackLessonInputs(language, root);
  if (input === undefined) return [];
  const { lessonsDir, script, files } = input;
  const sources = await readLessonSourcesBounded(lessonsDir, files);
  const cache = lessonCacheFor(root);
  if (cache === undefined) {
    return sources.map(({ bytes }) => parseLesson(bytes.toString("utf8"), language, script));
  }
  const key = cache.key({ language, script, files: sources });
  onCacheKey?.(language, key);
  const hit = cache.read(language, key);
  if (hit !== undefined && hit.length === sources.length) return hit;
  const lessons = sources.map(({ bytes }) => parseLesson(bytes.toString("utf8"), language, script));
  cache.write(language, key, lessons);
  return lessons;
}

/**
 * `loadTrackLessons` for a process that has the lesson cache turned on.
 *
 * Every file is still READ on every call — the bytes are the cache key, which is
 * what makes a stale answer impossible rather than merely unlikely. What a hit
 * saves is the parse — frontmatter, body blocks and `sourceHash` — which is
 * about two thirds of a full `loadEverything()`.
 *
 * Only the guarded, validated part of the loader sits behind the cache. The
 * track id check, the `existsSync` probe and `trackScript`'s symlink refusal all
 * run above, on every call, hit or miss; and a lesson the parser rejects throws
 * here on every call too, because only a SUCCESSFUL parse is ever written.
 *
 * `Buffer#toString("utf8")` is what `readFileSync(path, "utf8")` does
 * internally, so a miss parses exactly the string the uncached branch would.
 */
function cachedTrackLessons(
  cache: LessonCache,
  lessonsDir: string,
  files: readonly string[],
  language: string,
  script: Script | undefined,
  onCacheKey: LessonCacheKeyObserver | undefined,
): ParsedLesson[] {
  const sources = files.map((name) => ({ name, bytes: readFileSync(join(lessonsDir, name)) }));
  const key = cache.key({ language, script, files: sources });
  // Reported before the lessons are returned, and for the very `sources` they are
  // parsed from (or were cached under): the key names exactly these lessons, with
  // no second read of the files in between that an edit could slip into.
  onCacheKey?.(language, key);
  const hit = cache.read(language, key);
  // The length check is not what keeps a hit honest — the key and the digest do
  // that — but it is free, and it turns a wildly wrong entry into a miss.
  if (hit !== undefined && hit.length === sources.length) return hit;
  const lessons = sources.map(({ bytes }) =>
    parseLesson(bytes.toString("utf8"), language, script),
  );
  cache.write(language, key, lessons);
  return lessons;
}

/**
 * Every track's lessons, in track order.
 *
 * `onCacheKey` is for the narration cache (`src/narration-cache.ts`) and nothing
 * else. Inside the test suite, each track the lesson cache serves is reported with
 * the SHA-256 it was served under — a hash of that track's lesson files' bytes, its
 * script and this package's source — so a consumer can key work it derives from
 * those lessons without hashing them a second time. Outside the suite the lesson
 * cache is off, nothing is ever reported, and this is the plain loader.
 */
export function loadLessons(
  root = defaultCurriculumRoot(),
  onCacheKey?: LessonCacheKeyObserver,
): ParsedLesson[] {
  const out: ParsedLesson[] = [];
  forEachTrackLessons(root, (_language, lessons) => out.push(...lessons), onCacheKey);
  return out;
}

/**
 * The awaitable form of `loadLessons` for consumers that can overlap source
 * reads. Tracks remain sequential and sorted; only the files inside one track
 * are read concurrently. It returns the same parsed lessons, not a projection.
 */
export async function loadLessonsAsync(
  root = defaultCurriculumRoot(),
  onCacheKey?: LessonCacheKeyObserver,
): Promise<ParsedLesson[]> {
  const out: ParsedLesson[] = [];
  for (const language of lessonTrackNames(root)) {
    out.push(...await loadTrackLessonsAsync(language, root, onCacheKey));
  }
  return out;
}

/**
 * `loadLessons`, handed over one track at a time instead of concatenated.
 *
 * The same tracks, in the same order, through the same guards: `loadLessons` is
 * this function with a visitor that appends. What differs is what the caller
 * has to hold. The whole corpus is ~62,000 parsed lessons and well over 2 GB of
 * heap, and a consumer that derives something small from each lesson — a test
 * that wants the filmstrip targets, or one boolean per lesson — never needs more
 * than one track of it alive at once. The visitor receives a fresh array it may
 * keep, but a caller that keeps every array has rebuilt `loadLessons` and should
 * call that instead.
 *
 * ```
 * loadLessons:          [arabic ......][bengali ......] ... [urdu ......]   all alive
 * forEachTrackLessons:  [arabic ......] -> visit -> drop
 *                                      [bengali ......] -> visit -> drop   one alive
 * ```
 */
export function forEachTrackLessons(
  root: string,
  visit: (language: string, lessons: ParsedLesson[]) => void,
  onCacheKey?: LessonCacheKeyObserver,
): void {
  for (const language of lessonTrackNames(root)) {
    visit(language, loadTrackLessons(language, root, onCacheKey));
  }
}

/** Bounded-source counterpart: visit and release one parsed track at a time. */
export async function forEachTrackLessonsAsync(
  root: string,
  visit: (language: string, lessons: ParsedLesson[]) => void,
  onCacheKey?: LessonCacheKeyObserver,
): Promise<void> {
  for (const language of lessonTrackNames(root)) {
    visit(language, await loadTrackLessonsAsync(language, root, onCacheKey));
  }
}

/** Read the exact bodies and ids needed by source-only checks without building lesson ASTs. */
export async function loadLessonBodiesAsync(root = defaultCurriculumRoot()): Promise<LessonSourceBody[]> {
  const lessons: LessonSourceBody[] = [];
  for (const language of lessonTrackNames(root)) {
    const input = trackLessonInputs(language, root);
    if (input === undefined) continue;
    for (const { bytes } of await readLessonSourcesBounded(input.lessonsDir, input.files)) {
      const { body, lessonId } = readLessonSource(bytes.toString("utf8"));
      lessons.push({ language, body, realization: { lessonId } });
    }
  }
  return lessons;
}

/** One guarded, lazy track walk shared by both loaders. */
function* lessonTrackNames(root: string): Generator<string> {
  for (const track of sortedEntries(root)) {
    if (!track.isDirectory()) {
      // `Dirent.isDirectory()` is FALSE for a symlink, so a committed
      // `spanish -> ../elsewhere` would be dropped here — before the id check
      // below could ever see it — and the track would vanish from the corpus in
      // silence. On a Windows checkout with `core.symlinks=false` git
      // materialises that link as a plain file, which lands on the same
      // `continue`. Every other symlink encounter in this package throws
      // (`isSharded`, `collectShardNames`, `assertRealFile`); this one did not,
      // and it is the one that can delete a whole track from every gate at
      // once.
      if (existsSync(join(root, track.name, "lessons"))) {
        throw new Error(
          `'${track.name}' is not a real directory but holds lessons/ — a track must ` +
            `be a real directory in the tree, not a link, so that the corpus cannot ` +
            `silently shrink`,
        );
      }
      continue;
    }
    // Not every directory under the root is a track. Measured, not assumed:
    // `_assets`, `_fonts` and `_shared` are the only three that fail
    // `TRACK_ID` — `concepts`, `core`, `data` and `progress` all match it and
    // fall through to `loadTrackLessons`, which returns `[]` because they hold
    // no `lessons/`. Skipping here exists so the id check can sit at the FRONT
    // of `loadTrackLessons`, where it closes the existence oracle described
    // there, rather than after the path it is supposed to guard.
    //
    // But `continue` alone would be fail-OPEN, and this package's recurring
    // defect is a loader that drops a track and leaves every gate green on the
    // smaller corpus. So a directory that fails the id test and NEVERTHELESS
    // holds lessons is an error, not a skip: that is a real track nobody can
    // load, and it should say so rather than quietly not exist. The set is
    // empty today, which is exactly when this is cheap to state.
    if (!TRACK_ID.test(track.name)) {
      if (existsSync(join(root, track.name, "lessons"))) {
        throw new Error(
          `'${track.name}' holds a lessons/ directory but is not a usable track id ` +
            `(must match ${TRACK_ID.source}) — it would be silently excluded from the corpus`,
        );
      }
      continue;
    }
    yield track.name;
  }
}

/**
 * Read the generated modality manifest (HL08 / HL-C44).
 *
 * The consumer-side counterpart of `modality-cli --write`. An app, a book builder, or
 * the future driving edition reads this instead of importing the derivation and
 * re-parsing 1,096 Markdown files — which is the point of emitting it at all.
 *
 * Required, not optional, and deliberately so. A missing manifest throws rather than
 * returning an empty one: "no modality data" and "no lesson needs eyes" are opposite
 * facts, and a loader that quietly returns the second when it means the first would
 * hand a driver the handwriting drills. CI's `--check` guarantees the file is present
 * and current, so the throw is unreachable in a healthy checkout.
 */
export function loadModalityManifest(
  root = defaultCurriculumRoot(),
  registry = loadLanguageRegistry(root),
): ModalityManifest {
  const languages = registry.languages.map((language) => language.id);
  // Narration chapter owners are a separately generated, chapter-sharded identity
  // projection. They let a consumer prove that a clean modality-owner deletion did
  // not merely shrink the corpus it happened to discover. The source-derived second
  // comparison remains `check:modality`'s job so loading the emitted artifact never
  // reparses thousands of Markdown lessons.
  const expectedLessonIds = narrationLessonIdentityIndex(root, languages);
  return readModalityManifestOwners(root, {
    expectedLanguages: languages,
    expectedLessonIds,
  });
}

/** Awaitable guarded direct-owner read for corpus-sized consumers. */
export async function loadModalityManifestAsync(
  root = defaultCurriculumRoot(),
  registry = loadLanguageRegistry(root),
): Promise<ModalityManifest> {
  const languages = registry.languages.map((language) => language.id);
  const expectedLessonIds = narrationLessonIdentityIndexBatch(root, languages);
  return readModalityManifestOwnersAsync(root, {
    expectedLanguages: languages,
    expectedLessonIds,
  });
}

/**
 * Preserve the historical public API while deriving every track from canonical
 * curriculum sources. No generated gentle-ramp state is read or accepted.
 */
export function loadGentleRampSnapshotTracks(
  root = defaultCurriculumRoot(),
  registry = loadLanguageRegistry(root),
): TrackGentleRamp[] {
  // Preserve the old refusal order before any canonical owner is opened.
  assertGentleRampSnapshotsRetired(root);
  return deriveGentleRampSnapshotTracks(root, {
    registry,
    lessons: loadLessons(root),
    books: loadBookCorpus(root),
    curricula: loadLanguageCurricula(root),
    spine: loadCurriculumSpine(root),
    chapterPolicy: loadChapterPolicy(root),
    trackChapters: loadTrackChapters(root),
  });
}

/**
 * The source-derived part of the retired-snapshot compatibility contract.
 *
 * A caller that already loaded the same canonical inputs can reuse those
 * arrays rather than traverse 63,000 source files again. This is still a fresh
 * full report computation, and the retired artifact path is checked on every
 * call. The historical loader above does not accept caller-supplied data: it
 * continues to open every canonical owner itself.
 */
export function deriveGentleRampSnapshotTracks(
  root: string,
  input: CurriculumGapReportInput,
): TrackGentleRamp[] {
  assertGentleRampSnapshotsRetired(root);
  const report = buildCurriculumGapReport(input).gentleRamp;
  if (report === undefined) {
    throw new Error("chapter policy was not loaded; cannot derive the gentle ramp");
  }
  return report.tracks;
}

/**
 * Index a manifest's lessons by id.
 *
 * A `Map`, never a plain object, and this is the one place in the package where that
 * choice is load-bearing rather than stylistic. The keys come straight out of parsed
 * JSON, so `obj[lesson.id] = lesson` with an id of `__proto__` writes the object's
 * prototype instead of a property — every later lookup then inherits attacker-chosen
 * fields, and `manifest["anything"]` starts answering with a modality nobody authored.
 * `Map` keys are plain data with no prototype chain behind them, so the same input is
 * simply a key named `__proto__`.
 *
 * Providing this here means no consumer has to rediscover that.
 */
export function modalityManifestById(
  manifest: ModalityManifest,
): Map<string, ModalityManifestLesson> {
  const index = new Map<string, ModalityManifestLesson>();
  for (const lesson of manifest.lessons) index.set(lesson.id, lesson);
  return index;
}

/** Suffix marking a letter ledger, which lives beside the script inventories. */
const LEDGER_SUFFIX = "-ledger.json";

/**
 * Is this a letter ledger rather than a script inventory?
 *
 * Case-insensitive on purpose. A file committed as `Tamil-Ledger.json` would
 * otherwise fail this test, be read as a script inventory, and collide with the
 * real `tamil.json` under the same key -- which is precisely the collision the
 * skip exists to prevent.
 */
function isLedgerFile(file: string): boolean {
  return file.toLowerCase().endsWith(LEDGER_SUFFIX);
}

/**
 * Read ordinary `*.json` and shard-native `*.d/` script inventories.
 *
 * The logical-name set prevents a transitional monolith beside its shards from
 * being read twice; `readMaybeSharded` then selects the canonical directory.
 * Calling `isSharded` for a discovered `.d` also refuses symlinks and
 * non-directories rather than silently skipping them.
 */
export function loadScripts(root = defaultCurriculumRoot()): Record<string, ScriptData> {
  const dir = join(root, "data", "scripts");
  const out: Record<string, ScriptData> = Object.create(null);
  if (!existsSync(dir)) return out;
  const logicalFiles = new Set<string>();
  for (const entry of readdirSync(dir).sort()) {
    if (entry.endsWith(".json")) {
      if (!isLedgerFile(entry)) logicalFiles.add(entry);
      continue;
    }
    if (!entry.endsWith(".d")) continue;
    const file = `${entry.slice(0, -".d".length)}.json`;
    if (!isLedgerFile(file) && isSharded(join(dir, file))) logicalFiles.add(file);
  }
  const owners = new Map<string, string>();
  for (const file of [...logicalFiles].sort()) {
    const sd = readMaybeSharded<ScriptData>(
      join(dir, file),
      mergeScriptInventoryShards,
    );
    const owner = owners.get(sd.script);
    if (owner !== undefined) {
      throw new Error(
        `script inventory '${file}' duplicates script id ${JSON.stringify(sd.script)} ` +
          `already owned by '${owner}'`,
      );
    }
    owners.set(sd.script, file);
    out[sd.script] = sd;
  }
  return out;
}

/**
 * Read data/scripts/*-ledger.json — the order a reader meets each script's
 * letters (HL11 section 4).
 *
 * Scripts without a ledger are SKIPPED, not defaulted to an empty one, for the
 * same reason `loadTrackChapters` skips tracks without a capability ledger:
 * "not yet authored" and "authored and empty" are different kinds of debt, and
 * collapsing the first into the second erases what the gap report exists to
 * measure.
 */
export function loadLetterLedgers(root = defaultCurriculumRoot()): LetterLedger[] {
  const dir = join(root, "data", "scripts");
  if (!existsSync(dir)) return [];
  const out: LetterLedger[] = [];
  for (const file of readdirSync(dir).sort()) {
    if (!isLedgerFile(file)) continue;
    const raw = readLedgerFile<Partial<LetterLedger>>(join(dir, file));
    // Shape-checked at the boundary. `validateLetterLedger` cannot report a
    // malformed ledger, because it walks these two arrays before it checks
    // anything -- so a missing key would surface as an unhandled TypeError out
    // of `loadEverything`, not as an issue anyone could read.
    if (!Array.isArray(raw.letters) || !Array.isArray(raw.tracks)) {
      throw new Error(
        `${file}: a letter ledger needs 'letters' and 'tracks' arrays`,
      );
    }
    // And the rows, not just the two arrays. The validator reads `glyph`,
    // `unicodeName` and `unlocks` off every row before it checks anything, so a
    // row missing one of them fails as an unhandled TypeError out of
    // `loadEverything` rather than as an error anyone can read. Checking the top
    // level alone moved that failure down a level; it did not remove it.
    raw.letters.forEach((row, index) => {
      const letter = row as Partial<LedgerLetter> | null;
      if (
        !letter ||
        typeof letter !== "object" ||
        typeof letter.glyph !== "string" ||
        typeof letter.unicodeName !== "string" ||
        typeof letter.codePoint !== "string" ||
        !Array.isArray(letter.unlocks)
      ) {
        throw new Error(
          `${file}: letters[${index}] needs string 'glyph', 'codePoint' and ` +
          `'unicodeName', and an 'unlocks' array`,
        );
      }
    });
    out.push(raw as LetterLedger);
  }
  return out;
}

/** Load and build everything from disk in one call. */
export function loadEverything(root = defaultCurriculumRoot()): {
  taxonomy: Taxonomy;
  registry: LanguageRegistry;
  spine: CurriculumSpine;
  curricula: LanguageCurriculum[];
  books: BookCorpus;
  lessons: ParsedLesson[];
  scripts: Record<string, ScriptData>;
  soundTags: SoundTagRegistry;
  letterLedgers: LetterLedger[];
  dataset: Dataset;
} {
  const taxonomy = loadTaxonomy(root);
  const registry = loadLanguageRegistry(root);
  const spine = loadCurriculumSpine(root);
  const curricula = loadLanguageCurricula(root);
  const books = loadBookCorpus(root);
  const lessons = loadLessons(root);
  const scripts = loadScripts(root);
  const soundTags = loadSoundTagRegistry(root, registry);
  const letterLedgers = loadLetterLedgers(root);
  return {
    taxonomy,
    registry,
    spine,
    curricula,
    books,
    lessons,
    scripts,
    soundTags,
    letterLedgers,
    dataset: buildDataset(taxonomy, lessons),
  };
}

/**
 * Awaitable twin of `loadEverything` for whole-corpus consumers.
 *
 * The metadata order is deliberately the same as the synchronous function.
 * Only lessons cross an await: `loadLessonsAsync` reads at most 16 source files
 * at once inside a track, then parses and validates those exact bytes in the
 * original sorted order. In particular, this does not trust a generated
 * manifest or an mtime to shortcut a source edit.
 */
export async function loadEverythingAsync(
  root = defaultCurriculumRoot(),
): Promise<ReturnType<typeof loadEverything>> {
  const taxonomy = loadTaxonomy(root);
  const registry = loadLanguageRegistry(root);
  const spine = loadCurriculumSpine(root);
  const curricula = loadLanguageCurricula(root);
  const books = loadBookCorpus(root);
  const lessons = await loadLessonsAsync(root);
  const scripts = loadScripts(root);
  const soundTags = loadSoundTagRegistry(root, registry);
  const letterLedgers = loadLetterLedgers(root);
  return {
    taxonomy,
    registry,
    spine,
    curricula,
    books,
    lessons,
    scripts,
    soundTags,
    letterLedgers,
    dataset: buildDataset(taxonomy, lessons),
  };
}

/**
 * The exam inventory for one language and level.
 *
 * Validated on load rather than trusted, for the same reason `loadChapterPolicy`
 * validates its budgets: a malformed probe would make the gate read HIGHER, not
 * lower. `probe: []` — an empty array rather than `null` — asks for zero atoms,
 * every one of which is trivially present, so the point would score as covered
 * while demonstrating nothing. That is the one shape this file must refuse.
 */
const SAFE_INVENTORY_SEGMENT = /^[A-Za-z0-9]+$/;

function declaredInventoryComplete(value: unknown): boolean {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const scope = (value as { scope?: unknown }).scope;
  if (typeof scope !== "object" || scope === null || Array.isArray(scope)) return false;
  return EXAM_CONTENT_DIMENSIONS.every((dimension) => {
    const entry = (scope as Record<string, unknown>)[dimension];
    return typeof entry === "object" && entry !== null && !Array.isArray(entry) &&
      (entry as { status?: unknown }).status === "complete";
  });
}

function validateInventoryScope(inventory: ExamInventory): void {
  if (typeof inventory.scope !== "object" || inventory.scope === null || Array.isArray(inventory.scope)) {
    throw new Error("exam inventory: scope must be an object covering every required content dimension");
  }
  const keys = Object.keys(inventory.scope);
  const extras = keys.filter((key) => !EXAM_CONTENT_DIMENSIONS.includes(key as ExamContentDimension));
  const missing = EXAM_CONTENT_DIMENSIONS.filter((dimension) => !Object.hasOwn(inventory.scope, dimension));
  if (missing.length > 0 || extras.length > 0) {
    throw new Error(
      `exam inventory: scope must contain exactly ${EXAM_CONTENT_DIMENSIONS.join(", ")}; ` +
      `missing [${missing.join(", ")}], extra [${extras.join(", ")}]`,
    );
  }
  for (const dimension of EXAM_CONTENT_DIMENSIONS) {
    const entry = inventory.scope[dimension];
    if (typeof entry !== "object" || entry === null || Array.isArray(entry)) {
      throw new Error(`exam inventory: scope.${dimension} must be an object`);
    }
    if (entry.status !== "complete" && entry.status !== "partial") {
      throw new Error(`exam inventory: scope.${dimension}.status must be complete or partial`);
    }
    if (typeof entry.source !== "string" || entry.source.trim() === "") {
      throw new Error(`exam inventory: scope.${dimension}.source must name its provenance`);
    }
    if (typeof entry.note !== "string" || entry.note.trim() === "") {
      throw new Error(`exam inventory: scope.${dimension}.note must state the coverage boundary`);
    }
  }
}

export function loadExamInventory(
  language: string,
  level: string,
  root = defaultCurriculumRoot(),
): ExamInventory {
  // Both parameters are interpolated into a filename, and `join` NORMALISES
  // `..` inside the interpolated part rather than rejecting it — so
  // `level = "../../../../etc/shadow"` resolves to `/etc/shadow.json` and the
  // trailing `.json` is no protection at all (`.docker/config.json` holds
  // registry credentials). Today the only callers pass literals, which is
  // exactly when a guard is cheap; the moment this is wired to a `--level`
  // flag, as the A2 work will, it stops being cheap.
  if (!SAFE_INVENTORY_SEGMENT.test(language) || !SAFE_INVENTORY_SEGMENT.test(level)) {
    throw new Error(`exam inventory: refusing unsafe language/level '${language}'/'${level}'`);
  }
  // Lower-cased before the comparison as well as after: `language` is matched
  // against a literal, so `"SPANISH"` would otherwise build
  // `exam-inventory-SPANISH-a1.json` — which resolves on a case-insensitive
  // filesystem and ENOENTs on case-sensitive CI. A gate that depends on the
  // developer's filesystem is not a gate.
  const normalized = language.toLowerCase();
  const code = normalized === "spanish" ? "es" : normalized;
  const directory = resolve(root, "core");
  const file = resolve(directory, `exam-inventory-${code}-${level.toLowerCase()}.json`);
  // Belt and braces: the allowlist above already excludes separators, so this
  // can only fire if that regex is ever loosened. It is here so that loosening
  // it fails loudly rather than silently reopening the hole.
  if (dirname(file) !== directory) {
    throw new Error("exam inventory: resolved path escapes the curriculum root");
  }

  const expectedLevel = CEFR_LEVELS.find(
    (candidate) => candidate.toLowerCase() === level.toLowerCase(),
  ) ?? level;
  const parsed = readExamInventoryOwnersIfPresent(file, {
    expectedLanguage: normalized,
    expectedLevel,
  }) ?? readLedgerFile<unknown>(file);
  if (
    typeof parsed !== "object" ||
    parsed === null ||
    !Array.isArray((parsed as ExamInventory).points) ||
    (parsed as ExamInventory).points.length === 0
  ) {
    // An unchecked cast would defer this to `TypeError: points is not iterable`
    // somewhere downstream, which reads like a crash rather than a refusal.
    throw new Error(`exam inventory: ${file} has no non-empty 'points' array`);
  }
  const inventory = parsed as ExamInventory;
  if (inventory.version !== 1) throw new Error("exam inventory: version must be 1");
  if (
    typeof inventory.language !== "string" ||
    typeof inventory.level !== "string" ||
    inventory.language !== normalized ||
    inventory.level.toLowerCase() !== level.toLowerCase()
  ) {
    throw new Error(
      `exam inventory: requested ${normalized}/${level} but file declares ${String(inventory.language)}/${String(inventory.level)}`,
    );
  }
  for (const [field, value] of [
    ["about", inventory.about],
    ["source", inventory.source],
    ["probeSemantics", inventory.probeSemantics],
  ] as const) {
    if (typeof value !== "string" || value.trim() === "") {
      throw new Error(`exam inventory: ${field} must be a non-empty string`);
    }
  }
  validateInventoryScope(inventory);
  const seen = new Set<string>();
  for (const point of inventory.points) {
    if (
      typeof point !== "object" || point === null ||
      typeof point.id !== "string" || point.id.trim() === "" ||
      typeof point.category !== "string" || point.category.trim() === "" ||
      typeof point.label !== "string" || point.label.trim() === ""
    ) {
      throw new Error("exam inventory: every point must have non-empty id, category, and label strings");
    }
    if (seen.has(point.id)) throw new Error(`exam inventory: duplicate point id '${point.id}'`);
    seen.add(point.id);
    // `__proto__` and friends as a category would pollute the accumulator in
    // `measureExamCoverage`. That function is defended independently with a
    // null-prototype object; this refusal keeps a malformed file from reaching
    // it at all, and names the file rather than leaving a silent NaN behind.
    if (point.category === "__proto__" || point.category === "constructor" || point.category === "prototype") {
      throw new Error(`exam inventory: point '${point.id}' uses a reserved category name`);
    }
    // `covered` is `probe !== null && ...`. A MISSING key is `undefined`, which is
    // not `null`, so the point scores COVERED while demonstrating nothing -- and
    // an inventory with every probe deleted reports 100% and silently suppresses
    // its own work item. The empty-array case was already refused for exactly
    // this reason; `undefined` and a non-array are the same fault in a different
    // shape, so all three are refused together.
    if (!(point.probe === null || (Array.isArray(point.probe) && point.probe.length > 0))) {
      throw new Error(
        `exam inventory: point '${point.id}' has no usable probe; use null to mean "nothing in the corpus covers this"`,
      );
    }
  }
  return inventory;
}

/**
 * Every external exam inventory that exists on disk, by its own declared fields.
 *
 * Deliberately NOT derived from the filename. `loadExamInventory` maps
 * `spanish` to the code `es`, so the file is `exam-inventory-es-a1.json` while
 * the track is `spanish` — and a queue keyed on the filename would therefore
 * report Spanish's A1 inventory as missing and queue somebody to write it again.
 * The file, or a shard-native directory's `_meta.json`, states `language` and
 * `level` itself; that is the answer.
 *
 * A malformed file is SKIPPED rather than thrown on. This function answers
 * "which targets are written down", and one unparseable file should not stop the
 * whole plan from being computed — `loadExamInventory` is still the strict door
 * that anything actually measuring coverage has to come through.
 */
export function listExamInventories(
  root = defaultCurriculumRoot(),
): { language: string; level: string; complete: boolean }[] {
  const directory = resolve(root, "core");
  if (!existsSync(directory)) return [];
  const found: { language: string; level: string; complete: boolean }[] = [];
  const entries = readdirSync(directory, { withFileTypes: true }).sort((a, b) =>
    a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
  );
  for (const entry of entries) {
    const file = entry.name;
    if (!file.startsWith("exam-inventory-")) continue;
    const source = file.endsWith(".json")
      ? resolve(directory, file)
      : file.endsWith(".d")
        ? resolve(directory, file, "_meta.json")
        : undefined;
    if (source === undefined) continue;
    try {
      const parsed = readLedgerFile<Partial<ExamInventory>>(source);
      if (typeof parsed.language === "string" && typeof parsed.level === "string") {
        found.push({
          language: parsed.language,
          level: parsed.level,
          complete: declaredInventoryComplete(parsed),
        });
      }
    } catch (error) {
      // Skipped on purpose — see the note above — but only for the failure the
      // note is about. A symlinked inventory, a `__proto__` key or an `EBUSY`
      // is not "one unparseable file"; absorbing those would drop a target from
      // the plan and queue somebody to write an inventory that already exists.
      if (!(error instanceof LedgerParseError)) throw error;
    }
  }
  return found;
}

/**
 * Everything the glyph gate needs: each book's preamble, its generated files, and
 * the coverage of every vendored font its preamble names.
 *
 * Fonts are read from `_fonts/` and their cmaps decoded here rather than in
 * `glyph-coverage.ts`, so that module stays pure over data and can be tested
 * without a font on disk.
 */
export function loadBookFonts(root = defaultCurriculumRoot()): {
  language: string;
  preamble: string;
  files: { path: string; text: string }[];
  scriptFonts: Record<string, Set<number>>;
}[] {
  const out: ReturnType<typeof loadBookFonts> = [];
  const fontCache = new Map<string, Set<number>>();
  for (const track of sortedEntries(root)) {
    if (!track.isDirectory()) continue;
    const bookDir = resolve(root, track.name, "book");
    const preamblePath = resolve(bookDir, "preamble.tex");
    if (!existsSync(preamblePath)) continue;
    const preamble = readFileSync(preamblePath, "utf8");

    const files: { path: string; text: string }[] = [];
    const walk = (dir: string): void => {
      for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
        const full = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (entry.name.endsWith(".tex") && entry.name !== "preamble.tex") {
          files.push({ path: `${track.name}/book/${full.slice(bookDir.length + 1)}`, text: readFileSync(full, "utf8") });
        }
      }
    };
    walk(bookDir);

    // `Object.create(null)`: a font named `constructor` or `__proto__` in a
    // preamble would otherwise resolve through the prototype chain to a truthy
    // value, sail past the `if (!cover)` unmeasured guard, and throw on
    // `cover.has`. The write side only accepts `.ttf`/`.otf`; the READ side had
    // no such filter, and that asymmetry was the bug.
    const scriptFonts: Record<string, Set<number>> = Object.create(null);
    for (const { file } of scanFontDeclarations(preamble)) {
      const name = file.trim();
      if (!name.endsWith(".ttf") && !name.endsWith(".otf")) continue;
      let cover = fontCache.get(name);
      if (!cover) {
        const path = resolve(root, "_fonts", name.split("/").pop()!);
        // A font that cannot be resolved is left OUT of the map, which
        // `measureGlyphCoverage` treats as unmeasured rather than as clean.
        if (!existsSync(path)) continue;
        cover = readFontCoverage(readFileSync(path));
        // An empty cmap means the font did not parse. Leaving it OUT of the map
        // is genuinely unmeasured; putting it in would report every character in
        // that script as missing. The doc comment above used to promise an
        // assertion here that did not exist.
        if (cover.size === 0) continue;
        fontCache.set(name, cover);
      }
      scriptFonts[name] = cover;
    }
    out.push({ language: track.name, preamble, files, scriptFonts });
  }
  return out;
}

/**
 * Codepoints a TrueType/OpenType font covers, from its `cmap` table.
 *
 * Only formats 4 and 12 are decoded; between them they carry every mapping in
 * the vendored Noto faces. A font whose cmap uses neither yields an EMPTY set,
 * which would report every character missing -- so `loadBookFonts` drops an
 * empty result from the map, leaving that font genuinely unmeasured.
 */
function readFontCoverage(buffer: Buffer): Set<number> {
  const out = new Set<number>();
  // Every offset below is read FROM the buffer and then used to index it, so each
  // one is bounds-checked before use. Node's readUInt*BE throws rather than
  // reading out of bounds, so the risk is availability, not disclosure -- but an
  // unhandled RangeError takes the whole report down, and a font is exactly the
  // kind of file somebody drops in without looking.
  if (buffer.length < 12) return out;
  const numTables = buffer.readUInt16BE(4);
  let cmapOffset = 0;
  for (let i = 0; i < numTables; i += 1) {
    const record = 12 + i * 16;
    if (record + 16 > buffer.length) break;
    if (buffer.toString("ascii", record, record + 4) === "cmap") cmapOffset = buffer.readUInt32BE(record + 8);
  }
  if (cmapOffset === 0 || cmapOffset + 4 > buffer.length) return out;
  const numSub = buffer.readUInt16BE(cmapOffset + 2);
  // A budget on WORK DONE, not on set size. Bounding by `out.size` looks
  // equivalent and is not: format 4 caps at 65,536 codepoints, so a font with
  // thousands of overlapping full-range segments never grows the set past that
  // ceiling and loops for 5.4 seconds anyway. Counting additions instead bounds
  // both branches. 0x110000 is the whole of Unicode; anything past it is a font
  // asking to map more codepoints than exist.
  const BUDGET = 0x110000;
  let work = 0;
  for (let i = 0; i < numSub; i += 1) {
    const sub = cmapOffset + 4 + i * 8;
    if (sub + 8 > buffer.length) break;
    const table = cmapOffset + buffer.readUInt32BE(sub + 4);
    if (table + 4 > buffer.length) continue;
    const format = buffer.readUInt16BE(table);
    if (format === 4) {
      if (table + 16 > buffer.length) continue;
      const segX2 = buffer.readUInt16BE(table + 6);
      const ends = table + 14;
      const starts = ends + segX2 + 2;
      if (starts + segX2 > buffer.length) continue;
      for (let s = 0; s < segX2; s += 2) {
        const end = buffer.readUInt16BE(ends + s);
        const start = buffer.readUInt16BE(starts + s);
        // `start > end` is malformed; without the guard a crafted font can spend
        // 45 seconds on segments that contribute nothing.
        if (start === 0xffff || start > end) continue;
        for (let c = start; c <= end; c += 1) out.add(c);
        work += end - start + 1;
        if (work >= BUDGET) return out;
      }
    } else if (format === 12) {
      if (table + 16 > buffer.length) continue;
      const groups = buffer.readUInt32BE(table + 12);
      for (let g = 0; g < groups; g += 1) {
        const rec = table + 16 + g * 12;
        if (rec + 12 > buffer.length) break;
        const start = buffer.readUInt32BE(rec);
        // UNCLAMPED, this was a hard OOM in a 68-byte file: one group record
        // claiming [0, 0xFFFFFFFF] drives 4.29 BILLION Set.add calls, 548MB RSS
        // and a V8 fatal abort under a constrained heap. Clamping to the real
        // Unicode ceiling costs nothing and removes the whole class.
        const end = Math.min(buffer.readUInt32BE(rec + 4), 0x10ffff);
        if (start > end || start > 0x10ffff) continue;
        for (let c = start; c <= end; c += 1) out.add(c);
        work += end - start + 1;
        if (work >= BUDGET) return out;
      }
    }
  }
  return out;
}

/** The characters verified present in the books' main font. */
export function loadMainFontCharset(root = defaultCurriculumRoot()): Set<string> {
  const parsed = readLedgerFile<{ characters: { char: string }[] }>(
    resolve(root, "core", "main-font-charset.json"),
  );
  if (!Array.isArray(parsed.characters) || parsed.characters.length === 0) {
    throw new Error("main-font-charset.json has no characters; refusing to report a clean glyph gate");
  }
  return new Set(parsed.characters.map((entry) => entry.char));
}
