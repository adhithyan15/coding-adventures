import { expect, it } from "@coding-adventures/test-bootstrap";
import { DUCTUS } from "../../../src/strokes";
import { ductusFor } from "../../../src/ductusview";

const LETTER = DUCTUS["ய"];

it("owns U-BAF view evidence for ய", () => {
  expect(ductusFor("ய")).toBe(LETTER);
});
