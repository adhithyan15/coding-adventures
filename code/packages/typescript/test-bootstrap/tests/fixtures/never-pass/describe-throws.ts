/** Every way a `describe` body can throw.  Run by tests/never-pass.test.ts. */
import { describe, it } from "../../../dist/index.js";

const boom = (): never => {
  throw new Error("boom");
};

describe("sync", boom);
describe("async", async () => {
  await null;
  boom();
});
describe("not an Error", () => {
  throw "a string";
});
describe.each([1])("row %d", boom);
describe("after a test was registered", () => {
  it("registered first", () => {});
  boom();
});
describe("healthy", () => {
  describe("nested", boom);
});
