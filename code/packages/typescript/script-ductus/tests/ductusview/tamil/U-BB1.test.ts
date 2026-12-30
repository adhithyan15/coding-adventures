import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { DUCTUS, penPathD } from "../../../src/strokes";
import {
  ductusFor,
  ductusFilmstrip,
  ductusSteps,
} from "../../../src/ductusview";
import { tamilOutline } from "../../support/font-fixtures";
import { byTag } from "../../support/svg-tree";

const RRA = DUCTUS["ற"];
const rraOutline = tamilOutline("ற");

it("owns U-BB1 view evidence for ற", () => {
  expect(ductusFor("ற")).toBe(RRA);
});

describe("ற — a real cited one-stroke 5-movement filmstrip", () => {
  const steps = ductusSteps(RRA);
  const strip = ductusFilmstrip(RRA, rraOutline);

  it("never lifts the pen between movements", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual(
      Array(5).fill(false),
    );
    expect(steps.map((step) => step.strokeIndex)).toEqual(Array(5).fill(0));
  });

  it("reports 5 movements in one unbroken stroke", () => {
    expect(strip.frames).toHaveLength(5);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 5 movements");
  });

  it("draws the whole letter as the one pen path in the last frame", () => {
    const last = strip.frames.at(-1)!;
    const done = byTag(last, "path").filter(
      (node) => node.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (node) => node.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(0);
    expect(pen.attrs.d).toBe(penPathD(RRA.strokes[0], 1));
  });
});
