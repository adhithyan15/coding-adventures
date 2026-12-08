/**
 * docs-entries.test.ts — the real `docs` lists of cli-builder.product and
 * forme.product (PF-021): every promised page exists and every named source file
 * is tracked.  (The mechanism itself is tested in docs.test.ts.)
 */

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { gitRepoIo } from "./docs-generators.ts";
import { parseProductModel } from "./model.ts";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../..");

describe("the real docs entries", () => {
  it("render from the repository sources and cover every promised page", () => {
    const models = ["cli-builder", "forme"].map(slug => parseProductModel(JSON.parse(readFileSync(new URL(`./data/${slug}.product`, import.meta.url), "utf8"))));
    expect(models[0]!.docs.map(d => d.slug)).toEqual(["unix-tools", "why-a-json-shaped-cli", "getting-started", "spec-format", "whats-new-in-v1-1", "help-errors-did-you-mean", "used-across-the-repository"]);
    expect(models[1]!.docs.map(d => d.slug)).toEqual(["what-forme-is", "stages-dag-capabilities", "style-and-interactivity-ir", "aot-cli-deploy", "authoring-shell", "gates", "built-with-forme"]);
    // Every file a docs entry names is a tracked repository file.
    const tracked = new Set(gitRepoIo(repoRoot).files());
    for (const model of models) for (const doc of model.docs) for (const part of doc.parts) expect(tracked.has(part.path), part.path).toBe(true);
  });
});
