/** Negative control: a test file that must make the CLI fail. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

describe("failing", () => {
  it("adds wrongly", () => {
    expect(1 + 1).toBe(3);
  });
});
