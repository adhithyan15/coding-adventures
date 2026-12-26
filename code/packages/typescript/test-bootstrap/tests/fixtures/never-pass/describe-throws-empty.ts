/**
 * A suite whose body throws before registering any test, as a missing fixture
 * would.  Run by tests/never-pass.test.ts.
 */
import { describe } from "../../../dist/index.js";

describe("missing fixture", () => {
  JSON.parse("{ broken");
});
