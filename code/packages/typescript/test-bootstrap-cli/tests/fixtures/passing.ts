/** A test file that passes.  Run by tests/e2e.test.ts through the real CLI. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

describe("passing", () => {
  it("adds", () => {
    expect(1 + 1).toBe(2);
  });
});
