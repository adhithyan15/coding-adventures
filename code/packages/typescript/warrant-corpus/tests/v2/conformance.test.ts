import assert from "node:assert/strict";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { runConformance } from "../../src/v2/conformance.ts";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
const FIXTURE = join(REPO, "code/specs/fixtures/warrant-corpus-conformance-v1");

test("the run-derived shared kit executes all inherited v1 and applicable v2 cases", () => {
  const result = runConformance(FIXTURE, ["ir.core", "ir.fixed", "ir.tuple"]);
  assert.equal(result.cases, 2_089);
  assert.equal(result.sha256, "01d9bb5d9054a8682763adcbcee2e9980d9f57870fa2233c2b84ed9424c3c4f2");
  assert.deepEqual(result.run, {
    containment: 141, json: 231, "label-digest": 13, tagged: 76,
    "v2-arith": 129, "v2-binding": 176, "v2-chunk": 97, "v2-domain": 219,
    "v2-fault": 113, "v2-ir": 717, "v2-value": 177,
  });
  assert.equal(result.v2.failed, 0);
  assert.equal(result.v2.skipped, 0);
  assert.equal(result.v2.unrunnable, 0);
});
