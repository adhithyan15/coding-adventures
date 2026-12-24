/** A module-level fixture that asserts, awaited from a hook.  Run by tests/never-pass.test.ts. */
import { before, describe, expect, it } from "../../../dist/index.js";
// The witness: proves that markers are being emitted at all, so that "no marker"
// elsewhere in this file means something.
it("asserts: witness", () => expect(1).toBe(1));

const fixture = (async () => {
  await null;
  expect(1).toBe(1);
})();
fixture.catch(() => {}); // the hook below reports it

describe("shared", () => {
  before(() => fixture);
  it("empty: uses the fixture", () => {});
});
