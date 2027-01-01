// properties.test.ts — REPO01 1b's property and fuzz tests for doc-shard.
//
// The example tests elsewhere pin specific behaviour. These pin INVARIANTS
// over thousands of generated inputs, each built from a printed seed so a
// failure can be replayed exactly (see `generators.ts`).
//
//   | property                                   | why it matters                                   |
//   |--------------------------------------------|--------------------------------------------------|
//   | every generated file name is safe          | a heading is the only input that reaches a path  |
//   | names in one set never collide, any case   | macOS and Windows fold case; two shards, one file |
//   | shard then join is the identity            | sharding must never lose or reorder a byte       |
//   | each shard holds exactly one entry         | `--check` counts on it                           |
//   | the splitter refuses only in one way       | fuzzed text must not crash the parser            |
//   | the real CLI path round-trips, in scope    | the file port is touched only where granted      |

import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { afterAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DOC_META_SHARD,
  type DocShardPlan,
  type DocSplitAt,
  docShardContents,
  docShardFilename,
  docSlug,
  headingDigest,
  isValidDocShardName,
  joinDocShards,
  splitDocument,
} from "../src/doc-shard.js";
import { nodeDocShardFiles as files } from "../src/node-files.js";
import { shardDocument, unshardDocContents } from "../src/operations.js";
import { type GeneratedShape, Rng, arbitraryText, generatedDocument, headingText } from "./generators.js";
import { recordingFiles, tempRoot } from "./support.js";

/** Windows device names, which are refused as a file's stem on every Windows file system. */
const WINDOWS_DEVICES = /^(CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³])$/i;

/** The longest file name any supported file system allows, in UTF-8 bytes. */
const NAME_MAX = 255;

/** Every way a document can be split, with both orders. */
const PLANS: readonly DocShardPlan[] = [
  { path: "x/DOC.md", headingLevel: 2, newestFirst: true },
  { path: "x/DOC.md", headingLevel: 2, newestFirst: false },
  { path: "x/DOC.md", headingLevel: 3, newestFirst: true },
  { path: "x/DOC.md", headingLevel: 2, newestFirst: true, entryShape: "bullet" },
  { path: "x/DOC.md", headingLevel: 2, newestFirst: false, entryShape: "table-row" },
];

/** The splitter's shape for a plan, as the generator names it. */
function shapeOf(plan: DocShardPlan): GeneratedShape {
  return plan.entryShape === "bullet" ? "bullet" : plan.entryShape === "table-row" ? "table-row" : plan.headingLevel;
}

/** The splitter's own name for a plan's shape. */
function splitAt(plan: DocShardPlan): DocSplitAt {
  return shapeOf(plan);
}

/** The one refusal a document with no entries may produce. */
const NO_ENTRIES = /no (level-[23] headings|top-level bullets|numbered table rows) to shard on/;

/**
 * Every problem with one shard file name, as a list of reasons. Empty when the
 * name is safe. A list rather than a boolean so a failure says what was wrong.
 */
function nameProblems(name: string): string[] {
  const problems: string[] = [];
  if (!isValidDocShardName(name)) problems.push("not a valid rank-slug-digest name");
  if (!/^[\x21-\x7e]+$/.test(name)) problems.push("not printable ASCII");
  if (/[/\\:*?"<>|\0]/.test(name)) problems.push("contains a path or reserved character");
  if (name.includes("..")) problems.push("contains '..'");
  if (/[. ]$/.test(name)) problems.push("ends in a dot or space");
  if (WINDOWS_DEVICES.test(name.split(".")[0])) problems.push("its stem is a Windows device name");
  if (Buffer.byteLength(name, "utf8") > NAME_MAX) problems.push("longer than 255 bytes");
  return problems;
}

/** Run `check` for `count` seeds, reporting the first failing seed. */
function forSeeds(count: number, check: (rng: Rng, seed: number) => void): void {
  for (let seed = 1; seed <= count; seed += 1) {
    try {
      check(new Rng(seed), seed);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      throw new Error(`seed ${seed}: ${message}`);
    }
  }
}

describe("file names generated from headings", () => {
  it("are always safe, for 20,000 hostile and arbitrary headings", () => {
    forSeeds(20_000, (rng, seed) => {
      const heading = seed % 2 === 0 ? headingText(rng) : arbitraryText(rng, 200);
      const rank = (1 + rng.below(9_999)) * 10;
      const name = docShardFilename(rank, docSlug(heading), headingDigest(heading));
      expect(nameProblems(name)).toEqual([]);
      // Bounded by construction: rank 5 + slug 60 + digest 8 + separators and `.md` 5.
      expect(name.length).toBeLessThanOrEqual(78);
      // Deterministic: the same heading always names the same file.
      expect(docShardFilename(rank, docSlug(heading), headingDigest(heading))).toBe(name);
    });
  });

  it("refuses a rank that would need a sixth digit instead of mis-sorting", () => {
    expect(() => docShardFilename(100_000, "A", "00000000")).toThrow(/does not fit 5 digits/);
    expect(docShardFilename(99_990, "A", "00000000")).toBe("99990-A-00000000.md");
  });

  it("negative control: the safety check rejects each kind of unsafe name", () => {
    // A check that accepts everything would pass the property above vacuously.
    expect(nameProblems("00010-OK-0123abcd.md")).toEqual([]);
    expect(nameProblems("../00010-A-0123abcd.md").length).toBeGreaterThan(0);
    expect(nameProblems("00010-A/B-0123abcd.md").length).toBeGreaterThan(0);
    expect(nameProblems("CON.md")).toContain("its stem is a Windows device name");
    expect(nameProblems("00010-A-0123abcd.md.")).toContain("ends in a dot or space");
    expect(nameProblems("00010-\u00c9-0123abcd.md")).toContain("not printable ASCII");
    expect(nameProblems(`00010-${"A".repeat(300)}-0123abcd.md`)).toContain("longer than 255 bytes");
  });
});

describe("generated documents", () => {
  for (const plan of PLANS) {
    const label = `${String(shapeOf(plan))}, ${plan.newestFirst ? "newest first" : "oldest first"}`;

    it(`round-trip byte for byte through shard and join (${label}, 2,000 documents)`, () => {
      let sharded = 0;
      forSeeds(2_000, (rng) => {
        const text = generatedDocument(rng, shapeOf(plan));
        let shards: Map<string, string>;
        try {
          shards = docShardContents(text, plan);
        } catch (cause) {
          // The only refusal: a document with no entry of this shape at all.
          expect(cause instanceof Error ? cause.message : String(cause)).toMatch(NO_ENTRIES);
          expect(splitDocument(text, splitAt(plan)).sections).toEqual([]);
          return;
        }
        sharded += 1;
        expect(joinDocShards(shards, plan)).toBe(text);

        const lowered = new Set<string>();
        for (const [name, body] of shards) {
          expect(name === DOC_META_SHARD ? [] : nameProblems(name)).toEqual([]);
          // No two names in one set may collide on a case-insensitive file system.
          expect(lowered.has(name.toLowerCase())).toBe(false);
          lowered.add(name.toLowerCase());
          if (name === DOC_META_SHARD) continue;
          // Each shard re-splits into exactly one entry and no preamble, which is
          // what `--check`'s "one entry per shard" count relies on.
          const again = splitDocument(body, splitAt(plan));
          expect(again.preamble).toBe("");
          expect(again.sections.length).toBe(1);
        }
      });
      // The generator must actually produce shardable documents most of the
      // time, or this property would pass on refusals alone.
      expect(sharded).toBeGreaterThan(1_000);
    });
  }
});

describe("fuzzing the splitter with arbitrary text", () => {
  for (const plan of PLANS) {
    it(`never crashes, and refuses only a document with no entries (${String(shapeOf(plan))}, 3,000 inputs)`, () => {
      forSeeds(3_000, (rng) => {
        const text = arbitraryText(rng, 400);
        const split = splitDocument(text, splitAt(plan));
        // The splitter's own invariant, checked from outside.
        expect(split.preamble + split.sections.map((section) => section.text).join("")).toBe(text);
        let shards: Map<string, string>;
        try {
          shards = docShardContents(text, plan);
        } catch (cause) {
          expect(cause instanceof Error ? cause.message : String(cause)).toMatch(NO_ENTRIES);
          return;
        }
        expect(joinDocShards(shards, plan)).toBe(text);
      });
    });
  }
});

describe("the real file path, through the injected port", () => {
  const roots: Array<() => void> = [];
  afterAll(() => {
    for (const cleanup of roots) cleanup();
  });

  it("shards and renders generated documents byte for byte, touching only the granted files", () => {
    const plan: DocShardPlan = { path: "notes/HISTORY.md", headingLevel: 2, newestFirst: true };
    let checked = 0;
    forSeeds(60, (rng) => {
      // A file holds UTF-8, which cannot carry a lone surrogate, so the bytes a
      // generated document can actually have on disk are its well-formed form.
      // (The first run of this property compared against the raw string and
      // "failed" on a surrogate the disk had already replaced.)
      const text = generatedDocument(rng, 2).toWellFormed();
      try {
        docShardContents(text, plan);
      } catch {
        return; // no entries; covered above
      }
      const { root, cleanup } = tempRoot("doc-shard-prop-");
      roots.push(cleanup);
      const document = join(root, ...plan.path.split("/"));
      mkdirSync(dirname(document), { recursive: true });
      writeFileSync(document, text);

      const { files: recorder, calls } = recordingFiles(files);
      shardDocument(recorder, root, plan);
      expect(unshardDocContents(recorder, root, plan)).toBe(text);

      const real = files.realpath(dirname(document));
      const granted = [join(real, "HISTORY.md"), join(real, "HISTORY.d")];
      for (const call of calls) {
        const inside =
          granted.some((prefix) => call.path === prefix || call.path.startsWith(`${prefix}/`) || call.path.startsWith(`${prefix}\\`)) ||
          (call.operation === "realpath" && (call.path === root || call.path === dirname(document)));
        expect(inside ? "" : `${call.operation} ${call.path}`).toBe("");
      }
      checked += 1;
    });
    expect(checked).toBeGreaterThan(30);
  });
});

describe("bytes that are not text", () => {
  const roots: Array<() => void> = [];
  afterAll(() => {
    for (const cleanup of roots) cleanup();
  });
  const plan: DocShardPlan = { path: "notes/HISTORY.md", headingLevel: 2, newestFirst: true };

  /** A throwaway root holding `bytes` as the plan's document. */
  function rootWith(bytes: Uint8Array): { root: string; document: string } {
    const { root, cleanup } = tempRoot("doc-shard-bytes-");
    roots.push(cleanup);
    const document = join(root, ...plan.path.split("/"));
    mkdirSync(dirname(document), { recursive: true });
    writeFileSync(document, bytes);
    return { root, document };
  }

  it("refuses a document that is not valid UTF-8 instead of changing its bytes (negative control)", () => {
    // `## caf\xe9` in Latin-1: one byte that UTF-8 cannot decode. A lenient
    // read would shard it as U+FFFD and `--check` would then pass.
    const { root, document } = rootWith(Uint8Array.from([...Buffer.from("# T\n\n## caf"), 0xe9, 0x0a]));
    expect(() => shardDocument(files, root, plan)).toThrow(/is not valid UTF-8/);
    expect(readdirSync(dirname(document))).toEqual(["HISTORY.md"]); // nothing written
  });

  it("refuses a shard that is not valid UTF-8 when rendering (negative control)", () => {
    const { root, document } = rootWith(Buffer.from("# T\n\n## one\n"));
    shardDocument(files, root, plan);
    const directory = join(dirname(document), "HISTORY.d");
    const shard = readdirSync(directory).find((name) => name !== "_meta.md")!;
    writeFileSync(join(directory, shard), Uint8Array.from([...Buffer.from("## one\n"), 0xc3, 0x28, 0x0a]));
    expect(() => unshardDocContents(files, root, plan)).toThrow(/is not valid UTF-8/);
  });

  it("keeps a leading byte order mark through shard and render", () => {
    const bytes = Buffer.from("\ufeff# T\n\n## one\nbody\n", "utf8");
    const { root, document } = rootWith(bytes);
    shardDocument(files, root, plan);
    writeFileSync(document, "");
    expect(Buffer.from(unshardDocContents(files, root, plan), "utf8").equals(bytes)).toBe(true);
    expect(readFileSync(join(dirname(document), "HISTORY.d", "_meta.md"))[0]).toBe(0xef);
  });
});
