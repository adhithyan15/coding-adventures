/** Assertions made by subtests and subtest hooks are not the parent body's own.  Run by tests/never-pass.test.ts. */
import { expect, it } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

type T = any; // node's TestContext; this file is only type-stripped

it("empty: parent of a hooked subtest", async (t: T) => {
  t.beforeEach(() => expect(1).toBe(1));
  await t.test("child", () => {});
});
it("empty: hook attached through the prototype", async (t: T) => {
  Object.getPrototypeOf(t).beforeEach.call(t, async () => {
    await null;
    expect(1).toBe(1);
  });
  await t.test("child", () => {});
});
it("empty: parent of an asserting subtest", async (t: T) => {
  await t.test("child", async () => {
    await null;
    expect(1).toBe(1);
  });
});
it("asserts: itself as well as in a subtest", async (t: T) => {
  await t.test("child", () => {});
  expect(1).toBe(1);
});
