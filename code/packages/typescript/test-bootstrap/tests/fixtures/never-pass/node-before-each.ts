/** A hook imported from node:test is not wrapped by the harness.  Run by tests/never-pass.test.ts. */
import { beforeEach } from "node:test";
import { describe, expect, it } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

describe("hooked", () => {
  beforeEach(() => expect(1).toBe(1));
  it("empty: under a node:test hook", () => {});
});
