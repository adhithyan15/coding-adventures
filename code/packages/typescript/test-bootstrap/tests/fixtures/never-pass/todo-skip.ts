/** `todo` and `skip` tests are never reported as asserted.  Run by tests/never-pass.test.ts. */
import { describe, expect, it, test } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

const check = (): void => expect(1).toBe(1);

it.todo("empty: it.todo", check);
it("empty: todo option", { todo: true }, check);
test("empty: todo reason", { todo: "later" }, check);
it("empty: t.todo()", (t: any) => {
  t.todo();
  check();
});
it("empty: t.skip()", (t: any) => {
  t.skip("why");
  check();
});
it.skip("empty: it.skip", check);
it("empty: skip option", { skip: true }, check);
describe.todo("todo suite", () => {
  it("empty: inside describe.todo", check);
});
describe("todo option suite", { todo: true }, async () => {
  await null;
  it("empty: inside an async todo suite", check);
});
