import { loadComparisonSets, loadEquivalents, withEquivalentsPanels } from "./equivalents.js";
import { FIGURE_CONFIG_PATH, resolvedFigureTargets } from "./figure-cli.js";
import { withFilmstripImages } from "./figure-targets.js";
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  writeFileSync,
} from "node:fs";
import {
  dirname,
  join,
  normalize,
  relative as pathRelative,
  resolve,
  sep,
} from "node:path";
import { assertRelativeManifestPath } from "./manifest-path.js";
import { readLedgerFile } from "./shard.js";
import {
  readBookGenerationOwners,
  type BookGenerationDocument,
} from "./book-generation-shards.js";
import { pathToFileURL } from "node:url";
import {
  findPrintedDeliveryCues,
  renderBookAnswerKey,
  renderBookChapter,
  renderBookChapterModalities,
  renderBookGlossary,
  renderBookIndex,
  renderReferenceAppendix,
  type BookAnswerKeyTarget,
  type BookGenerationTarget,
  type BookGlossaryTarget,
  type BookIndexTarget,
  type BookReferenceAppendixTarget,
  type InlineRenderOptions,
} from "./book.js";
import {
  defaultCurriculumRoot,
  loadChapterPolicy,
  loadLanguageRegistry,
  loadLessons,
  loadTrackChapters,
} from "./loader.js";
import type { ParsedLesson } from "./parse.js";
import { summarizeModality } from "./modality.js";
import {
  BACKMATTER_TEX,
  FRONTMATTER_TEX,
  chapterInputsFor,
  renderBookTex,
} from "./book-tex.js";
import type { ChapterCapability } from "./types.js";
import {
  GENERATED_BOOK_HASH_DIR,
  assertGeneratedHashOwnerNames,
  generatedBookHashOwnerContents,
  prepareGeneratedHashOwnerWrite,
  type GeneratedBookHashManifest,
} from "./generated-hash-shards.js";

interface ConfiguredBookGenerationTarget extends Omit<
  BookGenerationTarget,
  "title" | "label"
> {
  /** Named reusable mapping from the config's scriptSets table. */
  scriptSet?: string;
}

interface ConfiguredReferenceAppendixTarget extends BookReferenceAppendixTarget {
  /** Named reusable mapping from the config's scriptSets table. */
  scriptSet?: string;
}

interface ConfiguredBookGlossaryTarget extends BookGlossaryTarget {
  /** Named reusable mapping from the config's scriptSets table. */
  scriptSet?: string;
}

interface ConfiguredBookAnswerKeyTarget extends BookAnswerKeyTarget {
  /** Named reusable mapping from the config's scriptSets table. */
  scriptSet?: string;
}

interface ConfiguredBookIndexTarget extends BookIndexTarget {
  /** Named reusable mapping from the config's scriptSets table. */
  scriptSet?: string;
}

/**
 * A chapter whose `.tex` a human wrote by hand, recorded so its title and label are
 * still checkable — and deliberately NOT generated.
 *
 * Why a second list instead of a `generated: false` flag on `targets[]`?  Because the
 * two options fail in opposite directions.  Everything in `targets[]` is rendered and
 * then *written over* the file at `output` by `--write`; a flag would put hand-authored
 * prose one forgotten `if` away from being overwritten by generated text.  A separate
 * array cannot suffer that: the renderer only sends `config.targets` through
 * `renderBookChapter`, so no handwritten output path can be overwritten. HL-C15 reads
 * this list only to put the chapter number in the book-wide generated modality projection;
 * the authored chapter body remains outside the output map. The safe failure mode is
 * the whole point.
 *
 * These chapters predate the manifest and are mostly schema-v1, so there are no canonical
 * lessons to render them from anyway. Their output path stays here, while `title` and
 * `label` resolve from `chapters.json`, the same authored capability ledger used by the
 * generated chapters. Tests re-read every committed `.tex` file to prove that canonical
 * metadata still agrees with the historical chapter command and label. Note that labels
 * follow three different historical conventions (a bare `ch:greetings` slug, an ISO-code
 * `ch:fa-`/`ch:la-` prefix, and a language-name `ch:persian-` prefix); the ledgers preserve
 * those values because rewriting a `\label` would break existing `\hyperref` references.
 */
interface ConfiguredHandwrittenBookChapter {
  language: string;
  chapter: number;
  output: string;
  /** Canonical schema-v2 lessons visibly inserted into this protected body. */
  embeddedLessonIds?: string[];
  /** Known canonical schema-v2 lessons still absent from this protected body. */
  omittedLessonIds?: string[];
  /** Dependency-linked GitHub issue that owns every `omittedLessonIds` entry. */
  omissionIssue?: number;
}

/** A handwritten declaration resolved against its canonical chapter capability. */
export interface HandwrittenBookChapter extends ConfiguredHandwrittenBookChapter {
  title: string;
  label: string;
}

interface BookGenerationConfig {
  version: 1;
  sourceBaseUrl: string;
  scriptSets?: Record<string, InlineRenderOptions[]>;
  targets: ConfiguredBookGenerationTarget[];
  /** Canonical Markdown references rendered into book back matter. */
  referenceAppendices?: ConfiguredReferenceAppendixTarget[];
  /** Canonical word and phrase lessons rendered into book glossaries. */
  glossaries?: ConfiguredBookGlossaryTarget[];
  /** Executable lesson activities rendered as review questions and answer keys. */
  answerKeys?: ConfiguredBookAnswerKeyTarget[];
  /** Canonical meanings, topic lessons, and chapter capabilities rendered as indexes. */
  indexes?: ConfiguredBookIndexTarget[];
  /** Chapter bodies are never rendered; coordinates feed shared derived book metadata. */
  handwritten?: ConfiguredHandwrittenBookChapter[];
}

export interface BookGenerationLoadOptions {
  /** Migration-fixture compatibility only; production reads stay shard-native. */
  allowLegacyMonolith?: boolean;
}

export const BOOK_HASH_MANIFEST_DIR = GENERATED_BOOK_HASH_DIR;

export function loadBookGenerationConfig(
  root: string,
  options: BookGenerationLoadOptions = {},
): BookGenerationConfig {
  let config: BookGenerationConfig;
  const ownerDirectory = join(root, "core", "book-generation.d");
  let ownerDirectoryPresent = true;
  try {
    lstatSync(ownerDirectory);
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === "ENOENT") {
      ownerDirectoryPresent = false;
    } else {
      throw cause;
    }
  }
  if (ownerDirectoryPresent) {
    config = readBookGenerationOwners(root)
      .document as unknown as BookGenerationConfig;
  } else {
    // Migration/test compatibility only. The fallback is absent-directory-only:
    // a malformed, hostile, or incomplete owner tree must fail at the strict
    // reader above rather than being hidden by an older aggregate.
    if (options.allowLegacyMonolith !== true) {
      throw new Error(`book-generation owner directory '${ownerDirectory}' is missing`);
    }
    config = readLedgerFile<BookGenerationDocument>(
      join(root, "core", "book-generation.json"),
    ) as unknown as BookGenerationConfig;
  }
  for (const [kind, entries] of [
    ["target", config.targets ?? []],
    ["handwritten chapter", config.handwritten ?? []],
  ] as const) {
    for (const entry of entries) {
      if ("title" in entry || "label" in entry) {
        throw new Error(
          `book-generation.json ${kind} ${entry.language} chapter ${entry.chapter} must derive title and label from chapters.json`,
        );
      }
    }
  }
  return config;
}

function chapterCapabilityIndex(root: string): Map<string, ChapterCapability> {
  const index = new Map<string, ChapterCapability>();
  for (const track of loadTrackChapters(root)) {
    for (const chapter of track.chapters) {
      index.set(`${track.language}#${chapter.chapter}`, chapter);
    }
  }
  return index;
}

function requireChapterCapability(
  index: ReadonlyMap<string, ChapterCapability>,
  language: string,
  chapter: number,
): ChapterCapability {
  const capability = index.get(`${language}#${chapter}`);
  if (!capability) {
    throw new Error(
      `${language} chapter ${chapter}: book-generation.json declaration has no chapters.json capability`,
    );
  }
  return capability;
}

function safeOutput(root: string, relative: string): string {
  assertRelativeManifestPath(
    relative,
    `unsafe generated book output '${relative}'`,
  );
  const output = resolve(root, relative);
  const fromRoot = normalize(pathRelative(resolve(root), output)).replaceAll(
    "\\",
    "/",
  );
  if (
    fromRoot === "" ||
    fromRoot === ".." ||
    fromRoot.startsWith("../") ||
    !fromRoot.endsWith(".tex")
  ) {
    throw new Error(`unsafe generated book output '${relative}'`);
  }
  return output;
}

const BOOK_COMPILE_INPUT_SUFFIXES = [
  "/book/book.tex",
  "/book/chapter-modalities.tex",
  "/book/chapters/appendix-glossary.tex",
  "/book/chapters/appendix-answer-key.tex",
  "/book/chapters/appendix-index.tex",
] as const;

function isBookCompileInput(relative: string): boolean {
  return BOOK_COMPILE_INPUT_SUFFIXES.some((suffix) =>
    relative.endsWith(suffix),
  );
}

function isGeneratedBookRoot(relative: string): boolean {
  return relative.endsWith("/book/book.tex");
}

function safeMarkdownSource(root: string, relative: string): string {
  assertRelativeManifestPath(
    relative,
    `unsafe generated book source '${relative}'`,
  );
  const source = resolve(root, relative);
  const fromRoot = normalize(pathRelative(resolve(root), source)).replaceAll(
    "\\",
    "/",
  );
  if (
    fromRoot === "" ||
    fromRoot === ".." ||
    fromRoot.startsWith("../") ||
    !fromRoot.endsWith(".md")
  ) {
    throw new Error(`unsafe generated book source '${relative}'`);
  }
  return source;
}

/**
 * The hand-written chapters, for callers that need to know a chapter's printed title and
 * label without asking the generator to produce one.  Reading this never renders anything.
 */
export function handwrittenBookChapters(
  root = defaultCurriculumRoot(),
  options: BookGenerationLoadOptions = {},
): HandwrittenBookChapter[] {
  const handwritten = loadBookGenerationConfig(root, options).handwritten ?? [];
  const capabilities = chapterCapabilityIndex(root);
  // Nothing here is written today, only read — but `output` is still a path, and the
  // containment rule it has to satisfy is exactly the one `targets[]` already obeys.
  // Checking at the boundary means a later caller that *does* open one of these cannot
  // inherit a traversal hole from a malformed manifest, rather than each caller having
  // to remember the check for itself.
  for (const entry of handwritten) safeOutput(root, entry.output);
  return handwritten.map((entry) => {
    const capability = requireChapterCapability(
      capabilities,
      entry.language,
      entry.chapter,
    );
    return { ...entry, title: capability.title, label: capability.label };
  });
}

/**
 * Read one authored `book.tex` fragment, refusing a symlink.
 *
 * `existsSync` + `readFileSync` both follow symlinks, and `safeOutput` is purely
 * lexical so it cannot see one. A committed
 * `<track>/book/frontmatter.tex -> ~/.npmrc` would have that file's contents
 * copied verbatim into the projected `book.tex` and then into the published
 * PDF. The projection living outside the checkout removes serialization, not
 * the need to contain every authored read.
 */
/**
 * `lstat`, or undefined when the path does not exist.
 *
 * Deliberately NOT `existsSync`: that uses `stat`, so it follows symlinks and
 * reports a dangling one as absent — which silently skips any guard placed
 * behind it. `shard-cli.ts` carries the same helper for the same reason.
 */
function statIfPresent(path: string): ReturnType<typeof lstatSync> | undefined {
  try {
    return lstatSync(path);
  } catch (cause) {
    if ((cause as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw cause;
  }
}

/**
 * Refuse any repository-resident copy of a projected book entrypoint.
 *
 * `lstat` is deliberate: unlike `existsSync`, it sees dangling links and does
 * not follow a real link or junction before deciding that the retired path is
 * present. A returned root is generated only for an isolated compile tree; a
 * file, directory, real link, or dangling link at the tracked path is always a
 * resurrection of the serialization point this boundary removes.
 */
function assertNoTrackedGeneratedBookRoots(
  root: string,
  relatives: Iterable<string>,
): void {
  for (const relative of relatives) {
    if (!isGeneratedBookRoot(relative)) continue;
    const output = safeOutput(root, relative);
    if (statIfPresent(output)) {
      throw new Error(
        `generated book root '${relative}' must remain absent from the curriculum tree`,
      );
    }
  }
}

function repositoryBoundary(root: string): string {
  let current = realpathSync(root);
  while (true) {
    if (statIfPresent(join(current, ".git"))) return current;
    const parent = dirname(current);
    if (parent === current) return realpathSync(root);
    current = parent;
  }
}

function readAuthoredFragment(root: string, path: string): string {
  if (!lstatSync(path).isFile()) {
    throw new Error(`authored book fragment '${path}' is not a regular file`);
  }
  // `lstat` vets only the LAST component. `<track>` and `<track>/book` are still
  // followed, so a committed `spanish/book -> /somewhere/else` is read straight
  // through — and `safeOutput` cannot see it either, being purely lexical.
  // Resolving the whole chain and re-asserting containment is the only check
  // that covers every component at once.
  const real = realpathSync(path);
  const realRoot = realpathSync(root);
  // Compare by PREFIX, not by escape-shape.
  //
  // Inferring "escaped" from a leading `../` is the win32 hole this repo has
  // already fixed three times elsewhere: `path.relative()` cannot express a
  // journey between two roots as `..` steps, so it returns the target unchanged.
  // With root `C:\repo\curriculum`, measured on Node 24:
  //
  //     "D:\\evil.tex"                -> "D:/evil.tex"             NOT rejected
  //     "\\\\server\\share\\evil.tex"  -> "//server/share/evil.tex" NOT rejected
  //     "C:\\Windows\\evil.tex"       -> "../../Windows/evil.tex"   rejected
  //
  // `realpathSync` resolves NTFS junctions, so a committed `frontmatter.tex`
  // pointing at another volume — or at a UNC share, which additionally makes
  // this an outbound SMB fetch to an attacker-named host — would pass and have
  // its contents copied verbatim into the generated `book.tex`. Windows is this
  // repo's primary development platform, so that is the live case.
  if (real !== realRoot && !real.startsWith(realRoot + sep)) {
    throw new Error(
      `authored book fragment '${path}' resolves outside the curriculum root`,
    );
  }
  return readFileSync(real, "utf8");
}

/**
 * Fail closed when schema-v2 curriculum and a protected handwritten chapter diverge.
 *
 * Generated chapters derive their complete lesson inventory from the canonical corpus.
 * Handwritten chapters cannot do that without overwriting authored prose, so their
 * manifest entry must instead partition every schema-v2 lesson into one of two explicit
 * states:
 *
 * - `embeddedLessonIds`: learner-visible in the body, proven by a canonical insertion
 *   marker and lesson label;
 * - `omittedLessonIds`: known migration debt owned by a dependency-linked issue.
 *
 * The partition is exact. A new lesson therefore cannot appear only in narration,
 * hashes, activities, or an answer key while `check:books` stays green.
 */
function assertHandwrittenLessonCoverageFrom(
  root: string,
  config: BookGenerationConfig,
  lessons: ParsedLesson[],
): void {
  const byChapter = new Map<string, ParsedLesson[]>();
  for (const lesson of lessons) {
    if (lesson.frontmatter.schema_version !== "2") continue;
    const chapter = Number(lesson.frontmatter.chapter);
    if (!Number.isInteger(chapter)) continue;
    const key = `${lesson.language}#${chapter}`;
    const entries = byChapter.get(key) ?? [];
    entries.push(lesson);
    byChapter.set(key, entries);
  }

  for (const entry of config.handwritten ?? []) {
    const key = `${entry.language}#${entry.chapter}`;
    const canonical = byChapter.get(key) ?? [];
    const canonicalIds = new Set(
      canonical.map((lesson) => lesson.realization.lessonId),
    );
    const embedded = entry.embeddedLessonIds ?? [];
    const omitted = entry.omittedLessonIds ?? [];
    const declared = [...embedded, ...omitted];

    if (new Set(declared).size !== declared.length) {
      throw new Error(
        `${entry.language} chapter ${entry.chapter}: handwritten lesson declarations contain duplicates`,
      );
    }
    for (const lessonId of declared) {
      if (!canonicalIds.has(lessonId)) {
        throw new Error(
          `${entry.language} chapter ${entry.chapter}: handwritten declaration '${lessonId}' is not a canonical schema-v2 lesson in this chapter`,
        );
      }
    }
    const undeclared = [...canonicalIds].filter(
      (lessonId) => !declared.includes(lessonId),
    );
    if (undeclared.length > 0) {
      throw new Error(
        `${entry.language} chapter ${entry.chapter}: canonical schema-v2 lesson(s) missing from handwritten coverage ledger: ${undeclared.sort().join(", ")}`,
      );
    }
    if (
      omitted.length > 0 &&
      (!Number.isInteger(entry.omissionIssue) || entry.omissionIssue! < 1)
    ) {
      throw new Error(
        `${entry.language} chapter ${entry.chapter}: omitted handwritten lessons require a positive omissionIssue`,
      );
    }
    if (omitted.length === 0 && entry.omissionIssue !== undefined) {
      throw new Error(
        `${entry.language} chapter ${entry.chapter}: omissionIssue is present but omittedLessonIds is empty`,
      );
    }
    if (embedded.length === 0) continue;

    const tex = readAuthoredFragment(root, safeOutput(root, entry.output));
    for (const lessonId of embedded) {
      if (!tex.includes(`% canonical-insertion: ${lessonId}`)) {
        throw new Error(
          `${entry.output}: embedded lesson '${lessonId}' lacks a canonical-insertion marker`,
        );
      }
      if (!tex.includes(`\\label{lesson:${lessonId}}`)) {
        throw new Error(
          `${entry.output}: embedded lesson '${lessonId}' lacks \\label{lesson:${lessonId}}`,
        );
      }
    }
  }
}

/** Public audit entry point used by focused tests and maintenance tooling. */
export function assertHandwrittenLessonCoverage(
  root = defaultCurriculumRoot(),
  options: BookGenerationLoadOptions = {},
): void {
  assertHandwrittenLessonCoverageFrom(
    root,
    loadBookGenerationConfig(root, options),
    loadLessons(root),
  );
}

export function generatedBookOutputs(
  root = defaultCurriculumRoot(),
  options: BookGenerationLoadOptions = {},
): Map<string, string> {
  const capabilities = chapterCapabilityIndex(root);
  const config = loadBookGenerationConfig(root, options);
  if (config.version !== 1 || config.targets.length === 0) {
    throw new Error(
      "book-generation.json must declare version 1 and at least one target",
    );
  }
  // `sourceBaseUrl` names the canonical home of the lesson sources. It is still
  // required, and still validated, because it is the config's statement of
  // where this curriculum lives — but it no longer reaches the book renderer.
  // A printed book is a standalone artefact: a reader holding the PDF cannot
  // follow a link into a Git repository, so the book view resolves nothing
  // against this URL (see `absoluteBookLink` in book.ts). Other consumers of
  // the config keep the field.
  try {
    const parsed = new URL(config.sourceBaseUrl);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:")
      throw new Error();
  } catch {
    throw new Error(
      "book-generation.json must declare an HTTP(S) sourceBaseUrl",
    );
  }
  const authored = loadLessons(root);
  assertHandwrittenLessonCoverageFrom(root, config, authored);
  // HL-C443: the book prints each filmstrip at the top of its lesson's Writing
  // block. Only the book sees these images; narration keeps the authored lesson.
  // A curriculum with no figure config (the fixture roots in the tests, or a
  // track bundle that ships no figures) prints none; the figure CLI itself still
  // requires the file.
  const figureTargets = statIfPresent(join(root, FIGURE_CONFIG_PATH)) === undefined
    ? []
    : resolvedFigureTargets(root, authored);
  // HL41: the family-and-neighbours panel, appended to each lesson's first
  // teaching block. Book-only, like the filmstrips above. A curriculum with no
  // comparison sets (the fixture roots in the tests) prints none and needs no
  // language registry.
  const withFigures = withFilmstripImages(authored, figureTargets);
  const comparisonSets = loadComparisonSets(root);
  let lessons = withFigures;
  if (comparisonSets !== undefined) {
    const registry = loadLanguageRegistry(root);
    lessons = withEquivalentsPanels(
      withFigures,
      loadEquivalents(root, registry.languages.map((language) => language.id)),
      comparisonSets,
      registry,
    );
  }
  const policy = loadChapterPolicy(root);
  const modality = summarizeModality(authored, {
    maxLinearisableTableColumns: policy.maxLinearisableTableColumns,
  });
  // Each chapter renderer still validates and sorts its own lessons. Index the
  // enriched corpus once so each chapter only scans lessons it could render.
  const lessonsByChapter = new Map<string, ParsedLesson[]>();
  for (const lesson of lessons) {
    const key = `${lesson.language}#${lesson.realization.chapter}`;
    const chapterLessons = lessonsByChapter.get(key);
    if (chapterLessons === undefined) lessonsByChapter.set(key, [lesson]);
    else chapterLessons.push(lesson);
  }
  const outputs = new Map<string, string>();
  const manifests = new Map<string, GeneratedBookHashManifest>();
  for (const configuredTarget of config.targets) {
    const { scriptSet, ...plainTarget } = configuredTarget;
    const capability = requireChapterCapability(
      capabilities,
      plainTarget.language,
      plainTarget.chapter,
    );
    let target: BookGenerationTarget = {
      ...plainTarget,
      title: capability.title,
      label: capability.label,
    };
    if (scriptSet !== undefined) {
      if (
        target.inlineScripts !== undefined ||
        target.unicodeScript !== undefined ||
        target.scriptCommand !== undefined
      ) {
        throw new Error(
          `${target.language} chapter ${target.chapter}: scriptSet cannot be combined with inline script options`,
        );
      }
      const inlineScripts = config.scriptSets?.[scriptSet];
      if (!inlineScripts) {
        throw new Error(
          `${target.language} chapter ${target.chapter}: unknown scriptSet '${scriptSet}'`,
        );
      }
      target = { ...target, inlineScripts };
    }
    // HL09 §8: a chapter opens by saying what the reader will be able to do. The
    // capability is looked up rather than authored, so the intro cannot drift from
    // the ledger the gap report measures.
    const chapterLessons = lessonsByChapter.get(`${target.language}#${target.chapter}`) ?? [];
    const generated = renderBookChapter(target, chapterLessons, capability);
    safeOutput(root, target.output);
    outputs.set(target.output, generated.tex);
    let manifest = manifests.get(target.language);
    if (!manifest) {
      manifest = { version: 1, algorithm: "fnv1a64", chapters: [] };
      manifests.set(target.language, manifest);
    }
    manifest.chapters.push({
      language: target.language,
      chapter: target.chapter,
      sourceHash: generated.sourceHash,
      lessonIds: generated.lessonIds,
      tex: target.output,
    });
  }

  // HL-C15: one generated definition file per book projects the same modality model into
  // every numbered chapter, including protected handwritten chapters. Derive the
  // declared set from both config arrays, then fail closed if any declaration lacks a
  // modality rollup rather than printing a reassuring empty sign.
  const declaredByLanguage = new Map<string, Set<number>>();
  for (const entry of [...config.targets, ...(config.handwritten ?? [])]) {
    const chapters = declaredByLanguage.get(entry.language);
    if (chapters) chapters.add(entry.chapter);
    else declaredByLanguage.set(entry.language, new Set([entry.chapter]));
  }
  for (const [language, declared] of [...declaredByLanguage].sort(
    ([left], [right]) => left.localeCompare(right),
  )) {
    const track = modality.tracks.find((entry) => entry.language === language);
    if (!track)
      throw new Error(`${language}: declared book has no modality data`);
    const chapters = [...declared]
      .sort((left, right) => left - right)
      .map((chapter) => {
        const entry = track.chapters.find(
          (candidate) => candidate.chapter === chapter,
        );
        if (!entry)
          throw new Error(`${language} chapter ${chapter}: no modality data`);
        return entry;
      });
    const relative = `${language}/book/chapter-modalities.tex`;
    safeOutput(root, relative);
    outputs.set(relative, renderBookChapterModalities(language, chapters));
  }
  for (const configuredAppendix of config.referenceAppendices ?? []) {
    const { scriptSet, ...plainAppendix } = configuredAppendix;
    let appendix: BookReferenceAppendixTarget = { ...plainAppendix };
    if (scriptSet !== undefined) {
      if (
        appendix.inlineScripts !== undefined ||
        appendix.unicodeScript !== undefined ||
        appendix.scriptCommand !== undefined
      ) {
        throw new Error(
          `${appendix.language} reference appendix: scriptSet cannot be combined with inline script options`,
        );
      }
      const inlineScripts = config.scriptSets?.[scriptSet];
      if (!inlineScripts) {
        throw new Error(
          `${appendix.language} reference appendix: unknown scriptSet '${scriptSet}'`,
        );
      }
      appendix = { ...appendix, inlineScripts };
    }
    const source = safeMarkdownSource(root, appendix.source);
    safeOutput(root, appendix.output);
    if (!existsSync(source))
      throw new Error(`${appendix.source}: reference source is missing`);
    if (outputs.has(appendix.output)) {
      throw new Error(`${appendix.output}: duplicate generated book output`);
    }
    outputs.set(
      appendix.output,
      renderReferenceAppendix(appendix, readFileSync(source, "utf8")),
    );
  }
  for (const configuredGlossary of config.glossaries ?? []) {
    const { scriptSet, ...plainGlossary } = configuredGlossary;
    let glossary: BookGlossaryTarget = { ...plainGlossary };
    if (scriptSet !== undefined) {
      if (
        glossary.inlineScripts !== undefined ||
        glossary.unicodeScript !== undefined ||
        glossary.scriptCommand !== undefined
      ) {
        throw new Error(
          `${glossary.language} glossary: scriptSet cannot be combined with inline script options`,
        );
      }
      const inlineScripts = config.scriptSets?.[scriptSet];
      if (!inlineScripts) {
        throw new Error(
          `${glossary.language} glossary: unknown scriptSet '${scriptSet}'`,
        );
      }
      glossary = { ...glossary, inlineScripts };
    }
    safeOutput(root, glossary.output);
    if (outputs.has(glossary.output)) {
      throw new Error(`${glossary.output}: duplicate generated book output`);
    }
    outputs.set(glossary.output, renderBookGlossary(glossary, lessons));
  }
  for (const configuredAnswerKey of config.answerKeys ?? []) {
    const { scriptSet, ...plainAnswerKey } = configuredAnswerKey;
    let answerKey: BookAnswerKeyTarget = { ...plainAnswerKey };
    if (scriptSet !== undefined) {
      if (
        answerKey.inlineScripts !== undefined ||
        answerKey.unicodeScript !== undefined ||
        answerKey.scriptCommand !== undefined
      ) {
        throw new Error(
          `${answerKey.language} answer key: scriptSet cannot be combined with inline script options`,
        );
      }
      const inlineScripts = config.scriptSets?.[scriptSet];
      if (!inlineScripts) {
        throw new Error(
          `${answerKey.language} answer key: unknown scriptSet '${scriptSet}'`,
        );
      }
      answerKey = { ...answerKey, inlineScripts };
    }
    safeOutput(root, answerKey.output);
    if (outputs.has(answerKey.output)) {
      throw new Error(`${answerKey.output}: duplicate generated book output`);
    }
    outputs.set(answerKey.output, renderBookAnswerKey(answerKey, lessons));
  }
  for (const configuredIndex of config.indexes ?? []) {
    const { scriptSet, ...plainIndex } = configuredIndex;
    let index: BookIndexTarget = { ...plainIndex };
    if (scriptSet !== undefined) {
      if (
        index.inlineScripts !== undefined ||
        index.unicodeScript !== undefined ||
        index.scriptCommand !== undefined
      ) {
        throw new Error(
          `${index.language} index: scriptSet cannot be combined with inline script options`,
        );
      }
      const inlineScripts = config.scriptSets?.[scriptSet];
      if (!inlineScripts) {
        throw new Error(
          `${index.language} index: unknown scriptSet '${scriptSet}'`,
        );
      }
      index = { ...index, inlineScripts };
    }
    safeOutput(root, index.output);
    if (outputs.has(index.output)) {
      throw new Error(`${index.output}: duplicate generated book output`);
    }
    const chapters = [...config.targets, ...(config.handwritten ?? [])]
      .filter((chapter) => chapter.language === index.language)
      .map((chapter) => {
        const capability = requireChapterCapability(
          capabilities,
          chapter.language,
          chapter.chapter,
        );
        return {
          chapter: chapter.chapter,
          title: capability.title,
          label: capability.label,
        };
      });
    outputs.set(index.output, renderBookIndex(index, lessons, chapters));
  }
  for (const [language, manifest] of [...manifests].sort(([left], [right]) =>
    left.localeCompare(right),
  )) {
    manifest.chapters.sort((left, right) => left.chapter - right.chapter);
    for (const [relative, content] of generatedBookHashOwnerContents(
      language,
      manifest,
    )) {
      outputs.set(relative, content);
    }
  }

  // HL21 section 6: `book.tex` is the last hand-maintained link in the
  // lesson -> chapter -> book chain, and the only one that could be forgotten
  // without anything failing. A chapter whose `\input` line is missing simply
  // does not appear in the book, while its `.tex` stays generated, committed and
  // hash-checked. That has already happened once.
  //
  // The authored halves live beside it as `frontmatter.tex` and
  // `backmatter.tex`; only the `\input` list in between is derived, and it is
  // derived from the ledger already in hand.
  let bookLanguages = [
    ...new Set(
      [...config.targets, ...(config.handwritten ?? [])].map(
        (entry) => entry.language,
      ),
    ),
  ].sort();
  if (options.allowLegacyMonolith !== true) {
    const registered = loadLanguageRegistry(root).languages
      .map((entry) => entry.id)
      .sort();
    if (
      bookLanguages.length !== registered.length ||
      bookLanguages.some((language, index) => language !== registered[index])
    ) {
      throw new Error(
        `book-generation languages must exactly match the active registry: projected=[${bookLanguages.join(", ")}], registered=[${registered.join(", ")}]`,
      );
    }
    bookLanguages = registered;
  }
  for (const language of bookLanguages) {
    // Validated BEFORE the `join`, so the check covers the reads below and not
    // only the write. Checking it afterwards via `safeOutput` would still
    // contain the write, but a traversing `language` would reach `existsSync`
    // first, come back false, and `continue` — turning a manifest-integrity
    // violation into a silent no-op, which is the exact failure mode this
    // generator exists to remove.
    if (!/^[a-z][a-z0-9-]*$/.test(language)) {
      throw new Error(
        `unsafe track language '${language}' in book-generation.json`,
      );
    }
    const frontPath = join(root, language, "book", FRONTMATTER_TEX);
    const backPath = join(root, language, "book", BACKMATTER_TEX);
    // The 23-track migration is complete. Missing either authored half must not
    // silently shrink the returned root set and therefore the publication set.
    if (!existsSync(frontPath) || !existsSync(backPath)) {
      // Unit and migration fixtures still exercise pre-split legacy documents.
      if (options.allowLegacyMonolith === true) continue;
      throw new Error(
        `${language}: authored frontmatter.tex and backmatter.tex are required`,
      );
    }
    const relative = `${language}/book/book.tex`;
    safeOutput(root, relative);
    outputs.set(
      relative,
      renderBookTex(
        readAuthoredFragment(root, frontPath),
        chapterInputsFor(config, language),
        readAuthoredFragment(root, backPath),
      ),
    );
  }
  return outputs;
}

/**
 * Materialize the TeX definitions that a book needs only while it is compiling.
 *
 * These used to be committed beside every book. That made every lesson tranche
 * rewrite per-language modality and appendix rollups even though their canonical
 * owners can reproduce them exactly. The compile gate now gives this function a
 * fresh, isolated directory and exposes only the matching track through `TEXINPUTS`.
 *
 * Requiring an existing empty real directory outside the repository is
 * intentional. It keeps this API from becoming a general "write generated
 * files somewhere" escape hatch, and means every descendant directory was
 * created by this invocation rather than supplied as a symlink or junction by
 * repository content.
 */
export function materializeBookCompileInputs(
  outputRoot: string,
  root = defaultCurriculumRoot(),
  options: BookGenerationLoadOptions = {},
): number {
  const rootStat = statIfPresent(outputRoot);
  if (!rootStat || !rootStat.isDirectory() || rootStat.isSymbolicLink()) {
    throw new Error(
      `book compile input root '${outputRoot}' must be an existing real directory`,
    );
  }
  const realOutputRoot = realpathSync(outputRoot);
  const repositoryRoot = repositoryBoundary(root);
  if (
    realOutputRoot === repositoryRoot ||
    realOutputRoot.startsWith(repositoryRoot + sep)
  ) {
    throw new Error(
      `book compile input root '${outputRoot}' must resolve outside the repository`,
    );
  }
  if (readdirSync(realOutputRoot).length !== 0) {
    throw new Error(
      `book compile input root '${outputRoot}' must be empty`,
    );
  }

  const outputs = generatedBookOutputs(root, options);
  assertNoTrackedGeneratedBookRoots(root, outputs.keys());

  let written = 0;
  for (const [relative, content] of outputs) {
    if (!isBookCompileInput(relative)) continue;
    const output = safeOutput(realOutputRoot, relative);
    mkdirSync(dirname(output), { recursive: true });
    const realParent = realpathSync(dirname(output));
    if (
      realParent !== realOutputRoot &&
      !realParent.startsWith(realOutputRoot + sep)
    ) {
      throw new Error(
        `book compile input '${relative}' resolves outside its isolated root`,
      );
    }
    if (statIfPresent(output)) {
      throw new Error(
        `book compile input '${relative}' already exists — refusing to overwrite it`,
      );
    }
    writeFileSync(output, content, "utf8");
    process.stdout.write(`materialized ${relative}\n`);
    written += 1;
  }
  if (written === 0) {
    throw new Error("book compile input generation produced no files");
  }
  return written;
}

export function runBookGeneration(
  args = process.argv.slice(2),
  root = defaultCurriculumRoot(),
  options: BookGenerationLoadOptions = {},
): number {
  const mode = args.length === 1 ? args[0] : undefined;
  const compileInputPrefix = "--materialize-compile-inputs=";
  if (mode?.startsWith(compileInputPrefix)) {
    const outputRoot = mode.slice(compileInputPrefix.length);
    if (outputRoot.length === 0) {
      process.stderr.write(
        "usage: book-cli --materialize-compile-inputs=<empty-directory>\n",
      );
      return 2;
    }
    materializeBookCompileInputs(outputRoot, root, options);
    return 0;
  }
  if (mode !== "--check" && mode !== "--write") {
    process.stderr.write(
      "usage: book-cli (--check | --write | --materialize-compile-inputs=<empty-directory>)\n",
    );
    return 2;
  }
  let mismatch = false;
  const outputs = generatedBookOutputs(root, options);
  if (mode === "--check") {
    try {
      assertNoTrackedGeneratedBookRoots(root, outputs.keys());
      assertGeneratedHashOwnerNames(
        root,
        BOOK_HASH_MANIFEST_DIR,
        outputs.keys(),
      );
    } catch (error) {
      process.stderr.write(
        `${error instanceof Error ? error.message : String(error)}\n`,
      );
      return 1;
    }
  } else {
    assertNoTrackedGeneratedBookRoots(root, outputs.keys());
  }
  for (const [relative, expected] of outputs) {
    // A delivery cue's brackets on a printed page are a defect in the
    // generator, never in the committed file, so this runs in BOTH modes: a
    // `--write` that would commit `{[}YOU SAY: ...{]}` fails just as loudly as
    // a `--check` that finds one. See section 3 of the book voice in book.ts.
    //
    // It runs BEFORE the compile-input skip below. The assembled `book.tex`,
    // `chapter-modalities.tex` and the glossary, answer-key and index
    // appendices are never committed, but they are typeset into the same PDF,
    // so a cue leaking through any of them is the same defect on the same page.
    if (relative.endsWith(".tex")) {
      for (const leak of findPrintedDeliveryCues(expected)) {
        process.stderr.write(
          `${relative}:${leak.line}: prints a raw delivery cue (${leak.opener.trim()}); ` +
            "put it in book voice in bookVoice (book.ts)\n",
        );
        mismatch = true;
      }
    }
    // Compile-only inputs, including the assembled book entrypoint, are
    // projected and validated above, then materialized into an isolated
    // temporary root by the compile gate. They must never be compared with or
    // written into the tracked curriculum tree.
    if (isBookCompileInput(relative)) continue;
    const hashOwner = relative.startsWith(`${BOOK_HASH_MANIFEST_DIR}/`);
    const output = hashOwner
      ? mode === "--write"
        ? prepareGeneratedHashOwnerWrite(root, BOOK_HASH_MANIFEST_DIR, relative)
        : join(root, relative)
      : safeOutput(root, relative);
    if (mode === "--write") {
      mkdirSync(dirname(output), { recursive: true });
      // `writeFileSync` FOLLOWS a symlink, and `safeOutput` is purely lexical so
      // it cannot see one. A committed symlink at any generated chapter or
      // appendix path is an arbitrary-write primitive. Target `~/.bashrc`,
      // `.git/hooks/post-checkout`, or a workflow file and it fires on an
      // ordinary `npm run generate:books`.
      //
      // The read side of this feature already got `lstat` + `realpath`; leaving
      // the write side lexical would be a strange place to stop.
      const existing = statIfPresent(output);
      if (existing && !existing.isFile()) {
        throw new Error(
          `generated output '${relative}' is not a regular file — refusing to write through it`,
        );
      }
      writeFileSync(output, expected, "utf8");
      process.stdout.write(`generated ${relative}\n`);
      continue;
    }
    const actual = existsSync(output)
      ? readFileSync(output, "utf8")
      : undefined;
    if (actual !== expected) {
      process.stderr.write(
        `${relative}: generated output is missing or stale\n`,
      );
      mismatch = true;
    }
  }
  return mismatch ? 1 : 0;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  process.exitCode = runBookGeneration();
}
