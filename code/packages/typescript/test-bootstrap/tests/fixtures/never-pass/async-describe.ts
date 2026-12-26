/** An assertion after `await` in a `describe` body.  Run by tests/never-pass.test.ts. */
import { describe, expect, it } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

describe("late", async () => {
  it("empty: child of an asserting describe", () => {});
  await null;
  expect(1).toBe(1);
});
