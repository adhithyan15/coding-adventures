/** Callback-style tests, hostile names and replaced context methods.  Run by tests/never-pass.test.ts. */
import { expect, it } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

it("asserts: callback assertion before done", (_t: unknown, done: () => void) => {
  expect(1).toBe(1);
  done();
});
it("empty: callback throws before done", (_t: unknown, _done: () => void) => {
  throw new Error("no assertion was made");
});
it("asserts: replaces t.diagnostic and t.name", (t: any) => {
  t.diagnostic = () => {};
  Object.defineProperty(t, "fullName", { value: "someone else" });
  expect(1).toBe(1);
});
it("asserts: odd # name \\ \u2028 and \u2029 end", () => expect(1).toBe(1));
