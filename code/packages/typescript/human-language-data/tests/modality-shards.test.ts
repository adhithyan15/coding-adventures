import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as anchored from "../src/modality-owner-read.js";
import * as ledger from "../src/shard.js";
import {
  assertModalityManifestLanguages,
  modalityOwnerContents,
  readModalityManifestOwners,
  readModalityManifestOwnersAsync,
  readModalityManifestOwnersWithSourcesAsync,
} from "../src/modality-shards.js";
import {
  buildModalityManifest,
  type ModalityManifest,
} from "../src/modality-manifest.js";
import { parseLesson, type ParsedLesson } from "../src/parse.js";

const roots: string[] = [];

function lesson(options: {
  id: string;
  language: string;
  sequence?: number;
  modality?: string;
  body?: string;
}): ParsedLesson {
  return parseLesson(
    `---
schema_version: 2
id: ${options.id}
chapter: 1
sequence: ${options.sequence ?? 10}
type: word
headword: hello
gloss: hello
concept_tag: GREETING-HELLO
${options.modality === undefined ? "" : `modality: ${options.modality}`}
---

# ${options.id}

${options.body ?? "Say hello out loud."}
`,
    options.language,
  );
}

function manifest(): ModalityManifest {
  return buildModalityManifest([
    lesson({ id: "ES-C01-hola", language: "spanish", sequence: 10 }),
    lesson({ id: "ES-C01-adios", language: "spanish", sequence: 20 }),
    lesson({
      id: "TA-C01-vanakkam",
      language: "tamil",
      sequence: 10,
      modality: "sight",
    }),
  ]);
}

function temporaryRoot(): string {
  const root = mkdtempSync(join(tmpdir(), "hl-modality-shards-"));
  roots.push(root);
  mkdirSync(join(root, "core", "lesson-modality"), { recursive: true });
  return root;
}

function writeOwners(root: string, value: ModalityManifest = manifest()): void {
  for (const [relative, contents] of modalityOwnerContents(value)) {
    const path = join(root, "core", "lesson-modality", relative);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, contents, "utf8");
  }
}

function expectedIds(
  value: ModalityManifest = manifest(),
): ReadonlyMap<string, readonly string[]> {
  const byLanguage = new Map<string, string[]>();
  for (const entry of value.lessons) {
    const ids = byLanguage.get(entry.language);
    if (ids) ids.push(entry.id);
    else byLanguage.set(entry.language, [entry.id]);
  }
  for (const ids of byLanguage.values()) ids.sort();
  return byLanguage;
}

function readOwners(root: string, value: ModalityManifest = manifest()): ModalityManifest {
  const ids = expectedIds(value);
  return readModalityManifestOwners(root, {
    expectedLanguages: [...ids.keys()].sort(),
    expectedLessonIds: ids,
    expectedNarrationLessonIds: ids,
  });
}

function readOwnersAsync(
  root: string,
  value: ModalityManifest = manifest(),
): Promise<ModalityManifest> {
  const ids = expectedIds(value);
  return readModalityManifestOwnersAsync(root, {
    expectedLanguages: [...ids.keys()].sort(),
    expectedLessonIds: ids,
    expectedNarrationLessonIds: ids,
  });
}

function owner(root: string, language: string, name: string): string {
  return join(root, "core", "lesson-modality", `${language}.d`, name);
}

afterEach(() => {
  vi.restoreAllMocks();
  for (const root of roots.splice(0)) {
    rmSync(root, { recursive: true, force: true });
  }
});

describe("modality direct owners", () => {
  it("matches the synchronous two-track fold and rejects edited owner bytes", async () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);
    expect(await readOwnersAsync(root, value)).toEqual(readOwners(root, value));
    const ids = expectedIds(value);
    const { manifest: readBack, sourceTexts } = await readModalityManifestOwnersWithSourcesAsync(
      root,
      {
        expectedLanguages: [...ids.keys()].sort(),
        expectedLessonIds: ids,
        expectedNarrationLessonIds: ids,
      },
    );
    expect(readBack).toEqual(value);
    expect(sourceTexts).toEqual(new Map(
      [...modalityOwnerContents(value)].map(([name, text]) => [`core/lesson-modality/${name}`, text]),
    ));

    const path = owner(root, "spanish", "ES-C01-hola.json");
    writeFileSync(path, JSON.stringify(JSON.parse(readFileSync(path, "utf8"))), "utf8");
    await expect(readOwnersAsync(root, value)).rejects.toThrow(/canonical/i);

    writeFileSync(path, "AWS_SECRET_ACCESS_KEY=hunter2\n", "utf8");
    await expect(readOwnersAsync(root, value)).rejects.toThrow(/malformed JSON/);

    writeOwners(root, value);
    const original = readFileSync(path, "utf8");
    writeFileSync(path, original.replace("{\n", '{\n  "__proto__": {},\n'), "utf8");
    await expect(readOwnersAsync(root, value)).rejects.toThrow(/__proto__|dangerous/i);
  });

  it("validates an available track while the next guarded read is pending", async () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);
    let release: () => void = () => {};
    const later = new Promise<void>((resolve) => { release = resolve; });
    const read = vi.spyOn(anchored, "readAnchoredModalityTrack").mockImplementation(
      (directory, language, names) => {
        const load = () => new Map(names.map((name) =>
          [name, readFileSync(owner(directory, language, name), "utf8")]));
        return language === "spanish" ? Promise.resolve(load()) : later.then(load);
      },
    );
    const parse = vi.spyOn(ledger, "parseLedgerText");
    const pending = readOwnersAsync(root, value);
    try {
      await new Promise<void>((resolve) => setImmediate(resolve));
      expect(read).toHaveBeenCalledTimes(2);
      expect(parse).toHaveBeenCalledWith(expect.any(String), owner(root, "spanish", "_meta.json"));
      expect(parse).not.toHaveBeenCalledWith(expect.any(String), owner(root, "tamil", "_meta.json"));
    } finally {
      release();
      await expect(pending).resolves.toEqual(value);
    }
  });

  it("drains a later guarded read before reporting an earlier failure", async () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);
    let release: () => void = () => {};
    const later = new Promise<Map<string, string>>((resolve) => {
      release = () => resolve(new Map());
    });
    vi.spyOn(anchored, "readAnchoredModalityTrack").mockImplementation(
      (_directory, language) => language === "spanish"
        ? Promise.reject(new Error("first guarded read failed"))
        : later,
    );
    const pending = readOwnersAsync(root, value);
    let settled = false;
    const completion = pending.then(() => { settled = true; }, () => { settled = true; });
    try {
      await new Promise<void>((resolve) => setImmediate(resolve));
      expect(settled).toBe(false);
    } finally {
      release();
      await expect(pending).rejects.toThrow("first guarded read failed");
      await completion;
    }
  });

  it("drains a started track when a later request cannot be prepared", async () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);
    const sourceIds = expectedIds(value);
    const get = sourceIds.get.bind(sourceIds);
    let started = false;
    vi.spyOn(sourceIds, "get").mockImplementation((language) => {
      if (language === "tamil" && started) throw new Error("later track lookup failed");
      return get(language);
    });
    let release: () => void = () => {};
    const read = vi.spyOn(anchored, "readAnchoredModalityTrack").mockImplementation(
      (directory, language, names) => {
        started = true;
        return new Promise((resolve) => {
          release = () => resolve(new Map(names.map((name) =>
            [name, readFileSync(owner(directory, language, name), "utf8")])));
        });
      },
    );
    const pending = readModalityManifestOwnersAsync(root, {
      expectedLanguages: ["spanish", "tamil"],
      expectedLessonIds: sourceIds,
      expectedNarrationLessonIds: expectedIds(value),
    });
    let settled = false;
    const completion = pending.then(() => { settled = true; }, () => { settled = true; });
    try {
      await new Promise<void>((resolve) => setImmediate(resolve));
      expect(read).toHaveBeenCalledTimes(1);
      expect(settled).toBe(false);
    } finally {
      release();
      await expect(pending).rejects.toThrow("later track lookup failed");
      await completion;
    }
  });

  it("checks source and narration identity sets before async owner reads", async () => {
    const root = temporaryRoot();
    writeOwners(root);
    writeFileSync(owner(root, "spanish", "_meta.json"), "not json\n", "utf8");
    const sourceIds = expectedIds();
    const narrationIds = new Map(sourceIds);
    narrationIds.set("spanish", ["ES-C01-hola"]);
    await expect(readModalityManifestOwnersAsync(root, {
      expectedLanguages: ["spanish", "tamil"],
      expectedLessonIds: sourceIds,
      expectedNarrationLessonIds: narrationIds,
    })).rejects.toThrow(/narration.*ES-C01-adios|ES-C01-adios.*narration/i);
  });

  it("folds direct lesson owners into the exact public aggregate", () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);

    expect([...modalityOwnerContents(value).keys()]).toEqual([
      "spanish.d/_meta.json",
      "spanish.d/ES-C01-hola.json",
      "spanish.d/ES-C01-adios.json",
      "tamil.d/_meta.json",
      "tamil.d/TA-C01-vanakkam.json",
    ]);
    expect(readOwners(root, value)).toEqual(value);
    expect(() =>
      assertModalityManifestLanguages(value, ["spanish", "tamil"]),
    ).not.toThrow();
    expect(() =>
      assertModalityManifestLanguages(value, ["spanish", "tamil", "urdu"]),
    ).toThrow(/missing.*urdu|urdu.*missing/i);
  });

  it("checks a corpus-sized identity set without scanning it once per member", () => {
    // No 60,000 files are needed to test this pure set contract. The old
    // sorted-array `includes` loop was quadratic and could consume a full
    // corpus test budget before any direct-owner file was opened.
    const languages = Array.from(
      { length: 60_000 },
      (_, index) => `track-${String(index).padStart(5, "0")}`,
    );
    const value = manifest();
    const exemplar = value.tracks[0]!;
    value.tracks = languages.map((language) => ({ ...exemplar, language }));
    expect(() => assertModalityManifestLanguages(value, languages)).not.toThrow();

    // Diagnostics still sort their missing and extra identities, rather than
    // inheriting whichever insertion order the caller happened to provide.
    const expected = [...languages.slice(0, -2), "track-z", "track-y"];
    expect(() => assertModalityManifestLanguages(value, expected)).toThrow(
      /missing: track-y, track-z; extra: track-59998, track-59999/,
    );
  });

  it("checks the exact language set before opening owner bytes", () => {
    const root = temporaryRoot();
    writeOwners(root);
    writeFileSync(owner(root, "spanish", "_meta.json"), "not json\n", "utf8");
    rmSync(join(root, "core", "lesson-modality", "tamil.d"), {
      recursive: true,
      force: true,
    });

    expect(() => readOwners(root)).toThrow(/missing.*tamil|tamil.*missing/i);
  });

  it("rejects an extra language owner", () => {
    const root = temporaryRoot();
    writeOwners(root);
    mkdirSync(join(root, "core", "lesson-modality", "ghost.d"));

    expect(() => readOwners(root)).toThrow(/extra.*ghost|ghost.*extra|unexpected.*ghost/i);
  });

  it("detects clean deletion and extra lesson owners from source identities", () => {
    const root = temporaryRoot();
    writeOwners(root);
    rmSync(owner(root, "spanish", "ES-C01-adios.json"));

    expect(() => readOwners(root)).toThrow(
      /missing.*ES-C01-adios|ES-C01-adios.*missing/i,
    );

    writeFileSync(owner(root, "spanish", "ES-C01-ghost.json"), "{}\n", "utf8");
    const sourceIds = new Map(expectedIds());
    sourceIds.set("spanish", ["ES-C01-hola"]);
    expect(() =>
      readModalityManifestOwners(root, {
        expectedLanguages: ["spanish", "tamil"],
        expectedLessonIds: sourceIds,
      }),
    ).toThrow(/extra.*ES-C01-ghost|ES-C01-ghost.*extra/i);
  });

  it("independently detects a lesson missing from narration identities", () => {
    const root = temporaryRoot();
    writeOwners(root);
    const sourceIds = expectedIds();
    const narrationIds = new Map(sourceIds);
    narrationIds.set("spanish", ["ES-C01-hola"]);

    expect(() =>
      readModalityManifestOwners(root, {
        expectedLanguages: ["spanish", "tamil"],
        expectedLessonIds: sourceIds,
        expectedNarrationLessonIds: narrationIds,
      }),
    ).toThrow(/narration.*ES-C01-adios|ES-C01-adios.*narration/i);
  });

  it("binds language directories, metadata, filenames, and lesson records", () => {
    const root = temporaryRoot();
    writeOwners(root);

    const lessonPath = owner(root, "spanish", "ES-C01-hola.json");
    const lessonOwner = JSON.parse(readFileSync(lessonPath, "utf8"));
    lessonOwner.lesson.id = "ES-C01-adios";
    writeFileSync(lessonPath, `${JSON.stringify(lessonOwner, null, 2)}\n`, "utf8");
    expect(() => readOwners(root)).toThrow(/ES-C01-hola.*ES-C01-adios|filename.*lesson/i);

    writeOwners(root);
    const wrongLanguage = JSON.parse(readFileSync(lessonPath, "utf8"));
    wrongLanguage.lesson.language = "tamil";
    writeFileSync(lessonPath, `${JSON.stringify(wrongLanguage, null, 2)}\n`, "utf8");
    expect(() => readOwners(root)).toThrow(/spanish.*tamil|language/i);

    writeOwners(root);
    const metaPath = owner(root, "spanish", "_meta.json");
    const meta = JSON.parse(readFileSync(metaPath, "utf8"));
    meta.language = "tamil";
    writeFileSync(metaPath, `${JSON.stringify(meta, null, 2)}\n`, "utf8");
    expect(() => readOwners(root)).toThrow(/spanish.*tamil|metadata.*language/i);
  });

  it("rejects noncanonical owner bytes", () => {
    const root = temporaryRoot();
    writeOwners(root);
    const path = owner(root, "spanish", "ES-C01-hola.json");
    writeFileSync(path, JSON.stringify(JSON.parse(readFileSync(path, "utf8"))), "utf8");

    expect(() => readOwners(root)).toThrow(/canonical/i);
  });

  it("rejects nesting, non-regular owners, and reserved names", () => {
    const nested = temporaryRoot();
    writeOwners(nested);
    mkdirSync(owner(nested, "spanish", "nested"));
    expect(() => readOwners(nested)).toThrow(/direct|nested|unexpected|regular/i);

    const nonregular = temporaryRoot();
    writeOwners(nonregular);
    const nonregularOwner = owner(nonregular, "spanish", "ES-C01-hola.json");
    rmSync(nonregularOwner);
    mkdirSync(nonregularOwner);
    expect(() => readOwners(nonregular)).toThrow(/regular|direct/i);

    const reserved = temporaryRoot();
    writeOwners(reserved);
    writeFileSync(owner(reserved, "spanish", "con.json"), "{}\n", "utf8");
    expect(() => readOwners(reserved)).toThrow(/reserved|unexpected|unsafe|extra/i);
  });

  it("rejects a symlinked modality owner", (ctx) => {
    const linked = temporaryRoot();
    writeOwners(linked);
    const linkedOwner = owner(linked, "spanish", "ES-C01-hola.json");
    rmSync(linkedOwner);
    try {
      symlinkSync(owner(linked, "spanish", "ES-C01-adios.json"), linkedOwner, "file");
    } catch (error) {
      if (process.platform !== "win32" || (error as NodeJS.ErrnoException).code !== "EPERM") throw error;
      ctx.skip();
      return;
    }
    expect(() => readOwners(linked)).toThrow(/symbolic link|regular|direct/i);
  });

  it("rejects case-fold collisions and dangerous identities", () => {
    const colliding = manifest();
    colliding.lessons[0]!.id = "ES-C01-Hola";
    colliding.lessons[1]!.id = "es-c01-hola";
    expect(() => modalityOwnerContents(colliding)).toThrow(/case|collision/i);

    const dangerous = manifest();
    dangerous.lessons[0]!.id = "__proto__";
    expect(() => modalityOwnerContents(dangerous)).toThrow(
      /__proto__|dangerous|unsafe|reserved/i,
    );
  });

  it("refuses to drop lessons or findings that do not belong to a track owner", () => {
    const orphanLesson = manifest();
    orphanLesson.lessons[0]!.language = "urdu";
    expect(() => modalityOwnerContents(orphanLesson)).toThrow(/lesson languages|urdu/i);

    const wrongFindingOwner = manifest();
    wrongFindingOwner.findings.push({
      code: "modality-unknown-value",
      lessonId: "ES-C01-hola",
      language: "tamil",
      message: "belongs to the wrong track",
    });
    expect(() => modalityOwnerContents(wrongFindingOwner)).toThrow(/does not belong/i);
  });

  it("rejects a case-fold duplicate owned by a different language", () => {
    const root = temporaryRoot();
    writeOwners(root);
    const original = owner(root, "tamil", "TA-C01-vanakkam.json");
    const parsed = JSON.parse(readFileSync(original, "utf8"));
    parsed.lesson.id = "es-c01-HOLA";
    for (const finding of parsed.findings) finding.lessonId = "es-c01-HOLA";
    rmSync(original);
    writeFileSync(
      owner(root, "tamil", "es-c01-HOLA.json"),
      `${JSON.stringify(parsed, null, 2)}\n`,
      "utf8",
    );
    const ids = new Map<string, readonly string[]>([
      ["spanish", ["ES-C01-adios", "ES-C01-hola"]],
      ["tamil", ["es-c01-HOLA"]],
    ]);

    expect(() =>
      readModalityManifestOwners(root, {
        expectedLanguages: ["spanish", "tamil"],
        expectedLessonIds: ids,
        expectedNarrationLessonIds: ids,
      }),
    ).toThrow(/case|collision|duplicate/i);
  });

  it("rejects dangerous keys in owner JSON", () => {
    const root = temporaryRoot();
    writeOwners(root);
    const path = owner(root, "spanish", "ES-C01-hola.json");
    const text = readFileSync(path, "utf8");
    writeFileSync(path, text.replace("{\n", '{\n  "__proto__": {},\n'), "utf8");

    expect(() => readOwners(root)).toThrow(/__proto__|dangerous/i);
  });

  it("rejects duplicate finding identities in otherwise canonical owner JSON", () => {
    const root = temporaryRoot();
    writeOwners(root);
    const path = owner(root, "spanish", "ES-C01-hola.json");
    const parsed = JSON.parse(readFileSync(path, "utf8"));
    const finding = {
      code: "modality-unknown-value",
      lessonId: "ES-C01-hola",
      language: "spanish",
      message: "duplicate gate identity",
    };
    parsed.findings = [finding, finding];
    writeFileSync(path, `${JSON.stringify(parsed, null, 2)}\n`, "utf8");

    expect(() => readOwners(root)).toThrow(/repeats identity|duplicate/i);
  });

  it("rejects resurrected per-language aggregates", () => {
    const root = temporaryRoot();
    const value = manifest();
    writeOwners(root, value);
    writeFileSync(
      join(root, "core", "lesson-modality", "spanish.json"),
      `${JSON.stringify(value, null, 2)}\n`,
      "utf8",
    );

    expect(() => readOwners(root, value)).toThrow(/aggregate|monolith|resurrected/i);
  });
});

describe("modality owner conflict surface", () => {
  it("changes exactly one owner when exactly one lesson changes", () => {
    const before = buildModalityManifest([
      lesson({ id: "ES-C01-hola", language: "spanish" }),
      lesson({ id: "TA-C01-vanakkam", language: "tamil" }),
    ]);
    const after = buildModalityManifest([
      lesson({
        id: "ES-C01-hola",
        language: "spanish",
        body: "Say hello twice out loud.",
      }),
      lesson({ id: "TA-C01-vanakkam", language: "tamil" }),
    ]);
    const beforeOwners = modalityOwnerContents(before);
    const afterOwners = modalityOwnerContents(after);

    expect([...beforeOwners.keys()]).toEqual([...afterOwners.keys()]);
    expect(
      [...beforeOwners.keys()].filter(
        (path) => beforeOwners.get(path) !== afterOwners.get(path),
      ),
    ).toEqual(["spanish.d/ES-C01-hola.json"]);
  });
});
