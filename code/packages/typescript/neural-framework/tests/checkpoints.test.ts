/** NN40 supplies data, never executable mutations. The public native loader
 * owns every acceptance decision; valid controls catch an always-reject stub. */
import { readFileSync } from "node:fs";
import { expect, it } from "@coding-adventures/test-bootstrap";
import { DenseNetwork } from "../src/index.js";

const corpus = JSON.parse(readFileSync(new URL(
  "../../../../specs/fixtures/neural-framework-v1/checkpoints.json", import.meta.url,
), "utf8"));

it("pins the shared NN40 corpus inventory", () => {
  expect(Object.keys(corpus).sort()).toEqual(["cases", "contract"]);
  expect(corpus.contract).toBe("NN40");
  expect(corpus.cases).toHaveLength(55);
  expect(new Set(corpus.cases.map((c: any) => c.id)).size).toBe(55);
  expect(corpus.cases.filter((c: any) => c.accept)).toHaveLength(3);
  // Pin the NN43 boundary itself; an arbitrary six extra cases cannot pass.
  for (const id of [
    "null-weight-cell", "null-weight-cell-mixed",
    "null-bias-cell", "null-bias-cell-mixed",
    "null-weight-cell-later-layer", "null-bias-cell-later-layer",
  ]) {
    expect(corpus.cases.find((c: any) => c.id === id)?.accept).toBe(false);
  }
  for (const c of corpus.cases) {
    expect(Object.keys(c).sort()).toEqual(["accept", "checkpoint", "id"]);
    expect(typeof c.id).toBe("string");
    expect(c.id.length).toBeGreaterThan(0);
    expect(typeof c.accept).toBe("boolean");
  }
});

for (const c of corpus.cases) {
  it(`NN40 ${c.id}`, () => {
    if (c.accept) {
      const saved = DenseNetwork.fromCheckpoint(c.checkpoint).toCheckpoint();
      expect(saved).toEqual(c.checkpoint);
      expect(DenseNetwork.fromCheckpoint(saved).toCheckpoint()).toEqual(saved);
    } else {
      expect(() => DenseNetwork.fromCheckpoint(c.checkpoint)).toThrow();
    }
  });
}
