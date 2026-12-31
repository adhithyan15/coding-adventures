import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import {
  attachCurriculumLessonMemberships,
  type AuthoredLanguageCurriculum,
} from "../src/curriculum-membership.js";
import {
  readCurriculumMembershipOwners,
  readCurriculumMembershipOwnersBatchAsync,
} from "../src/curriculum-membership-shards.js";
import {
  defaultCurriculumRoot,
  loadAuthoredLanguageCurricula,
  loadLanguageCurricula,
  loadLanguageCurriculaAsync,
  loadTrackLanguageCurriculum,
} from "../src/loader.js";

const roots: string[] = [];
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

function canCreateDirectoryLinks(): boolean {
  const root = mkdtempSync(join(tmpdir(), "hl-curriculum-owner-link-probe-"));
  try {
    const link = join(root, "link");
    symlinkSync(join(root, "missing"), link, process.platform === "win32" ? "junction" : "dir");
    return lstatSync(link).isSymbolicLink();
  } catch {
    return false;
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const directoryLinksAvailable = canCreateDirectoryLinks();

function fixture(): string {
  const root = mkdtempSync(join(tmpdir(), "hl-curriculum-membership-"));
  roots.push(root);
  mkdirSync(join(root, "toy", "lessons"), { recursive: true });
  mkdirSync(join(root, "toy", "curriculum-membership.d"), { recursive: true });
  writeFileSync(join(root, "toy", "lessons", "TOY-L1.md"), "---\nid: TOY-L1\n---\n");
  writeFileSync(
    join(root, "toy", "curriculum-membership.d", "_meta.json"),
    `${JSON.stringify({ version: 1, language: "toy" }, null, 2)}\n`,
  );
  return root;
}

function authored(): AuthoredLanguageCurriculum {
  return {
    version: 1,
    language: "toy",
    path: [
      {
        id: "TOY-PATH-1",
        spine_node: "SPINE-1",
        before: [],
        inline: ["TOY-EXT-1"],
        after: [],
      },
    ],
    spine: {
      "SPINE-1": { segments: ["TOY-PATH-1"], omits: [], relocates: {} },
    },
    extensions: [
      {
        id: "TOY-EXT-1",
        stage: "A1",
        kind: "required",
        category: "grammar",
        canDo: "I can test the direct owner.",
        prerequisites: [],
      },
    ],
  };
}

const realRoot = defaultCurriculumRoot();
const realTracks = readdirSync(realRoot, { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && (
    existsSync(join(realRoot, entry.name, "curriculum.json")) ||
    existsSync(join(realRoot, entry.name, "curriculum.d"))
  ))
  .map((entry) => entry.name)
  .sort();

// Both corpus assertions inspect the same committed authored shards. Share
// that read-only fixture while keeping each track's repeated owner assembly
// and the planted malformed-owner cases on their existing paths.
const authoredRealCurricula = loadAuthoredLanguageCurricula(realRoot);

describe("direct curriculum lesson owners", () => {
  // The canonical membership shards are already direct owners in git. A
  // tracked hash of their assembled graph is derived state, and every lesson
  // addition in one track used to rewrite that track's single aggregate pin.
  // Prove the useful property directly instead: repeated assembly is stable,
  // every loaded lesson is uniquely owned, and the loader's fail-closed checks
  // below remain the authority for malformed ownership.
  it("covers every real authored track", () => {
    expect(realTracks.length).toBeGreaterThan(0);
    expect(authoredRealCurricula.map((track) => track.language))
      .toEqual(realTracks);
  });

  for (const language of realTracks) {
    it(`${language}: assembles deterministically from unique direct owners`, () => {
      const first = loadTrackLanguageCurriculum(language, realRoot);
      const second = loadTrackLanguageCurriculum(language, realRoot);
      expect(first).toBeDefined();
      expect(second).toEqual(first);
      const lessons = first!.path.flatMap((path) => path.lessons);
      expect(new Set(lessons).size, `${language}: duplicate lesson owner`)
        .toBe(lessons.length);
    });
  }

  it("does not reintroduce mutable whole-track digest snapshots", () => {
    const retired = fileURLToPath(new URL("./curriculum-digests/", import.meta.url));
    expect(existsSync(retired)).toBe(false);
  });

  it("keeps the canonical curriculum shards free of derived lesson arrays", () => {
    for (const curriculum of authoredRealCurricula) {
      expect(curriculum.path.every((path) => !Object.hasOwn(path, "lessons"))).toBe(true);
      expect(curriculum.extensions.every((extension) => !Object.hasOwn(extension, "lessons"))).toBe(true);
    }
  });

  it("requires one canonical owner for every lesson filename", () => {
    const root = fixture();
    expect(() => readCurriculumMembershipOwners(root, "toy")).toThrow(
      /missing: TOY-L1\.json/,
    );
    writeFileSync(
      join(root, "toy", "curriculum-membership.d", "TOY-L1.json"),
      `${JSON.stringify({
        id: "TOY-L1",
        pathSegment: "TOY-PATH-1",
        pathOrder: 0,
        extensions: [{ id: "TOY-EXT-1", order: 0 }],
      }, null, 2)}\n`,
    );
    expect(readCurriculumMembershipOwners(root, "toy").owners).toHaveLength(1);
  });

  it("keeps bounded anchored reads in parity and observes subsequent edits", async () => {
    const root = fixture();
    const path = join(root, "toy", "curriculum-membership.d", "TOY-L1.json");
    const owner = {
      id: "TOY-L1", pathSegment: "TOY-PATH-1", pathOrder: 0, extensions: [],
    };
    await expect(readCurriculumMembershipOwnersBatchAsync(root, ["toy"]))
      .rejects.toThrow(/anchored curriculum owner batch failed/);
    writeFileSync(path, `${JSON.stringify(owner, null, 2)}\n`);
    const first = (await readCurriculumMembershipOwnersBatchAsync(root, ["toy"])).get("toy");
    expect(first).toEqual(readCurriculumMembershipOwners(root, "toy"));
    writeFileSync(join(root, "toy", "curriculum.json"),
      `${JSON.stringify(authored(), null, 2)}\n`);
    expect(await loadLanguageCurriculaAsync(root)).toEqual(loadLanguageCurricula(root));
    writeFileSync(path, `${JSON.stringify({ ...owner, pathOrder: 1 }, null, 2)}\n`);
    expect((await readCurriculumMembershipOwnersBatchAsync(root, ["toy"]))
      .get("toy")?.owners[0]?.pathOrder).toBe(1);
    writeFileSync(path, JSON.stringify(owner));
    await expect(readCurriculumMembershipOwnersBatchAsync(root, ["toy"]))
      .rejects.toThrow(/not canonical/);
    writeFileSync(path, `${JSON.stringify(owner, null, 2)}\n`);
    writeFileSync(join(root, "toy", "curriculum-membership.d", "extra.json"), "{}\n");
    await expect(readCurriculumMembershipOwnersBatchAsync(root, ["toy"]))
      .rejects.toThrow(/anchored curriculum owner batch failed/);
  });

  it.skipIf(!directoryLinksAvailable)("refuses a redirected owner directory", async () => {
    const root = fixture();
    const ownerDirectory = join(root, "toy", "curriculum-membership.d");
    const outside = mkdtempSync(join(tmpdir(), "hl-curriculum-owner-outside-"));
    roots.push(outside);
    rmSync(ownerDirectory, { recursive: true });
    symlinkSync(outside, ownerDirectory, process.platform === "win32" ? "junction" : "dir");
    try {
      await expect(readCurriculumMembershipOwnersBatchAsync(root, ["toy"]))
        .rejects.toThrow(/anchored curriculum owner batch failed/);
    } finally {
      rmSync(ownerDirectory);
    }
  });

  it("rejects a shard directory beside a direct owner before reading it", () => {
    const root = fixture();
    writeFileSync(
      join(root, "toy", "curriculum-membership.d", "TOY-L1.json"),
      `${JSON.stringify({
        id: "TOY-L1",
        pathSegment: "TOY-PATH-1",
        pathOrder: 0,
        extensions: [],
      }, null, 2)}\n`,
    );
    mkdirSync(join(root, "toy", "curriculum-membership.d", "TOY-L1.d"));
    expect(() => readCurriculumMembershipOwners(root, "toy")).toThrow(
      /must be a real direct-child regular file/,
    );
  });

  it("rejects aggregate lesson-array resurrection", () => {
    const input = authored();
    (input.path[0] as unknown as { lessons: string[] }).lessons = ["TOY-L1"];
    expect(() => attachCurriculumLessonMemberships(input, [])).toThrow(
      /must not store derived 'lessons'/,
    );
  });

  it("rejects gaps in per-path order", () => {
    expect(() =>
      attachCurriculumLessonMemberships(authored(), [
        { id: "TOY-L1", pathSegment: "TOY-PATH-1", pathOrder: 1, extensions: [] },
      ]),
    ).toThrow(/expected 0/);
  });

  it("rejects extension membership outside the lesson's path", () => {
    const input = authored();
    input.path[0]!.inline = [];
    expect(() =>
      attachCurriculumLessonMemberships(input, [
        {
          id: "TOY-L1",
          pathSegment: "TOY-PATH-1",
          pathOrder: 0,
          extensions: [{ id: "TOY-EXT-1", order: 0 }],
        },
      ]),
    ).toThrow(/is not attached to path segment/);
  });
});
