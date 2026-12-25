import assert from "node:assert/strict";
import { describe, test as it } from "node:test";
import { six } from "@coding-adventures/pilot-helper";
import { sign, total } from "../src/leaf.js";

describe("leaf", () => {
  it("knows the sign", () => {
    assert.deepEqual([sign(5), sign(-5), sign(0)], [1, -1, 0]);
  });

  it("adds a list", () => {
    assert.equal(total([1, 2, 3]), six());
  });
});
