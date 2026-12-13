#!/usr/bin/env node
// NN54's package-local Warrant model check. Run after building warrant-compiler:
// npm --prefix code/packages/typescript/warrant-compiler ci --ignore-scripts
// npm --prefix code/packages/typescript/warrant-compiler run build
// node code/scripts/validate_torch_embedding_warrant.mjs

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";
import { executeWarrantModule, parseWarrant } from "../packages/typescript/warrant-compiler/dist/index.js";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const warrantPath = path.join(repoRoot, "code/packages/python/ml-framework-torch/ml_framework_torch.warrant");
const source = await readFile(warrantPath, "utf8");
const module = parseWarrant(source);

function inRange(row) {
  return row >= 0n && row < 4n;
}

function independentHost({ lastWriteWins = false, shiftDestination = false } = {}) {
  return {
    lookup(row, w0, w1, w2, w3) {
      if (!inRange(row)) return { err: "EmbeddingError.INVALID_INDEX" };
      const tuple = [w0, w1, w2, w3];
      return { ok: tuple[Number(row)] };
    },
    scatter(row, i0, i1, i2, g0, g1, g2) {
      const ids = [i0, i1, i2];
      const grads = [g0, g1, g2];
      if (!inRange(row) || ids.some((id) => !inRange(id))) {
        return { err: "EmbeddingError.INVALID_INDEX" };
      }
      let sum = 0n;
      for (let k = 0; k < ids.length; k++) {
        const matches = shiftDestination ? ids[k] === row + 1n : ids[k] === row;
        if (matches) {
          if (lastWriteWins) sum = grads[k];
          else sum += grads[k];
        }
      }
      return { ok: sum };
    },
  };
}

function run(hostOps) {
  return executeWarrantModule(module, hostOps, { claimSamples: 128, seed: 0x4e4e3534n });
}

function resultsByName(results) {
  return new Map(results.map((result) => [result.name, result]));
}

const expectedNames = [
  "lookup_row_two",
  "lookup_rejects_negative_row",
  "scatter_adds_repeated_row",
  "scatter_returns_zero_for_unselected_row",
  "scatter_rejects_invalid_index",
  "lookup_matches_model",
  "scatter_matches_model",
];
const goodResults = run(independentHost());
assert.equal(goodResults.length, expectedNames.length, "missing or extra Warrant results");
const goodByName = resultsByName(goodResults);
assert.deepEqual([...goodByName.keys()], expectedNames, "Warrant result identities differ from NN54");
for (const name of expectedNames) {
  const result = goodByName.get(name);
  assert.ok(result, `missing result ${name}`);
  assert.equal(result.passed, true, `${name} did not pass: ${JSON.stringify(result.verdict)}`);
}
for (const claim of ["lookup_matches_model", "scatter_matches_model"]) {
  assert.equal(goodByName.get(claim).kind, "claim", `${claim} was not executed as a PROPERTY claim`);
}

const lastWriteResults = resultsByName(run(independentHost({ lastWriteWins: true })));
assert.equal(lastWriteResults.get("scatter_adds_repeated_row").passed, false,
  "last-write-wins mutant escaped the repeated-index example");
assert.equal(lastWriteResults.get("scatter_matches_model").passed, false,
  "last-write-wins mutant escaped the scatter property claim");

const wrongRowResults = resultsByName(run(independentHost({ shiftDestination: true })));
assert.equal(wrongRowResults.get("scatter_adds_repeated_row").passed, false,
  "wrong-row mutant escaped the repeated-index example");
assert.equal(wrongRowResults.get("scatter_matches_model").passed, false,
  "wrong-row mutant escaped the scatter property claim");

console.log(`NN54 evaluator checks passed: ${expectedNames.length} results, 2 seeded PROPERTY claims (128 samples each), and 2 detected mutants.`);
console.log("Scope: Warrant parse + evaluator only; no typecheck, SAT, fuzz, or Python source equivalence.");
