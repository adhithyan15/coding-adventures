import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import {
  BOOK_GENERATION_DIRECTORY,
  BOOK_GENERATION_SECTION_DIRECTORIES,
  bookGenerationOwnerContents,
  type BookGenerationDocument,
} from "../src/book-generation-shards.js";
import { defaultCurriculumRoot } from "../src/loader.js";
import { BOOK_GENERATION_PLAN, unshardContents } from "../src/shard-cli.js";

const root = defaultCurriculumRoot();
const directory = join(root, BOOK_GENERATION_DIRECTORY);
// Prepare the read-only corpus once. Leave the byte comparisons and owner
// counts in the case, with the same budget as the small shard checks.
const reconstructed = bookGenerationOwnerContents(
  JSON.parse(unshardContents(root, BOOK_GENERATION_PLAN)) as BookGenerationDocument,
);
const comparisons = [...reconstructed].map(([name, expected]) => ({
  name,
  expected,
  actual: readFileSync(join(directory, name), "utf8"),
}));
const ownerCount = BOOK_GENERATION_SECTION_DIRECTORIES.reduce(
  (sum, section) =>
    sum + readdirSync(join(directory, section)).filter((name) => name !== ".gitkeep").length,
  1, // _meta.json
);

it("re-serializes each owner file to its own canonical bytes", () => {
  // Compare every owner, including its indentation, key order and final newline.
  // The independent check:books command covers changes to chapter content.
  for (const { name, actual, expected } of comparisons) {
    expect(actual, name).toBe(expected);
  }
  expect(comparisons).toHaveLength(ownerCount);
});
