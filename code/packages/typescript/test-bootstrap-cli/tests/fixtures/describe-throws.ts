/**
 * Negative control (the #22723 class): the suite body throws before it defines
 * a test, as a missing fixture would.  node:test alone exits 0 for this.
 */
import { describe } from "@coding-adventures/test-bootstrap";

describe("missing fixture", () => {
  JSON.parse("{ broken");
});
