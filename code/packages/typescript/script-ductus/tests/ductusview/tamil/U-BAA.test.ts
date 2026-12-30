import { expect, it } from "@coding-adventures/test-bootstrap";
import { DUCTUS } from "../../../src/strokes";
import { ductusFor } from "../../../src/ductusview";

const LETTER = DUCTUS["ப"];

it("owns U-BAA view evidence for ப", () => {
  expect(ductusFor("ப")).toBe(LETTER);
});
