/**
 * negative-controls.test.ts -- a consumer that relies on the unpromised fails
 * ===========================================================================
 *
 * The point of the kit, shown on purpose-written consumer tests. Each body
 * below is an ordinary test a consumer might write. Those that lean on
 * something the contract leaves open -- an error's text, how it prints, its
 * own keys, the meter's exact counts, the graph's class -- must FAIL when
 * registered with `shimTest`. The one that asserts only on promises must
 * PASS under every schedule.
 *
 * Each relying body also PASSES against the plain package (an inert kit),
 * which shows it is a fair test that only the kit's shattering breaks.
 *
 *     consumer asserts on            plain package   under the kit
 *     ----------------------------   -------------   -------------------------
 *     error.message                  passes          fails (schedule 0)
 *     String(error)                  passes          fails
 *     JSON.stringify(error)          passes          fails
 *     Object.keys(error)             passes          fails
 *     the meter's total units        passes          fails (schedule 2, inflated)
 *     the number of meter calls      passes          fails (schedule 1, split)
 *     codes, classes, results        passes          passes, all 11 schedules
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  DirectedGraphError,
  Graph,
  NodeNotFoundError,
  OutputLimitExceededError,
} from "@coding-adventures/directed-graph";
import { ShimFailure, shimSuite, type Kit } from "../src/index.js";
import { createKit } from "../src/kit.js";
import { schedulesFor } from "../src/seeds.js";
import { inertDimensions } from "../fixtures/negative/inert-dimensions.js";
import { outcome, recorder } from "./support/recorder.js";

/** What `f` threw. */
function caught(f: () => unknown): Error {
  try {
    f();
  } catch (error) {
    return error as Error;
  }
  throw new Error("expected a refusal");
}

/** The refusal of removing a node that is not there. */
const refusal = (kit: Kit): Error => caught(() => kit.graph().removeNode("missing"));
/** The same refusal from the plain package, for expected values. */
const plainRefusal = (): Error => caught(() => new Graph().removeNode("missing"));

/** The meter calls of sorting and searching a small chain. */
function meterCalls(build: (meter: (units: number) => void) => Pick<Graph, "addEdge" | "topologicalSort" | "transitiveClosure">): number[] {
  const calls: number[] = [];
  const g = build((units) => { calls.push(units); });
  g.addEdge("a", "b");
  g.addEdge("b", "c");
  g.topologicalSort();
  g.transitiveClosure("a");
  return calls;
}
const plainCalls = (): number[] => meterCalls((meter) => new Graph({ meter }));
const kitCalls = (kit: Kit): number[] => meterCalls((meter) => kit.graph({ meter }));
const sum = (xs: number[]): number => xs.reduce((a, b) => a + b, 0);

/** Consumer bodies that rely on something unpromised, by what they rely on. */
const RELYING: Record<string, (kit: Kit) => void> = {
  "error.message": (kit) => expect(refusal(kit).message).toBe(plainRefusal().message),
  "String(error)": (kit) => expect(String(refusal(kit))).toBe(String(plainRefusal())),
  "JSON.stringify(error)": (kit) => expect(JSON.stringify(refusal(kit))).toBe(JSON.stringify(plainRefusal())),
  "own keys of an error": (kit) => expect(Object.keys(refusal(kit))).toEqual(Object.keys(plainRefusal())),
  "the meter's total units": (kit) => expect(sum(kitCalls(kit))).toBe(sum(plainCalls())),
  "the number of meter calls": (kit) => expect(kitCalls(kit).length).toBe(plainCalls().length),
};

/** The schedule each reliance is caught in: message, display and keys at
 * once; the total only once units are inflated; the count once split. */
const FIRST_FAILING: Record<string, number> = {
  "error.message": 0,
  "String(error)": 0,
  "JSON.stringify(error)": 0,
  "own keys of an error": 0,
  "the meter's total units": 2,
  "the number of meter calls": 1,
};

/** A consumer that asserts on promises only. */
function promisesOnly(kit: Kit): void {
  const g = kit.graph();
  g.addEdge("compile", "link");
  g.addEdge("assemble", "link");
  g.addEdge("link", "package");
  expect(g.topologicalSort()).toEqual(["assemble", "compile", "link", "package"]);
  expect([...g.transitiveDependents("link")]).toEqual(["assemble", "compile"]);
  const e = caught(() => g.removeNode("missing")) as DirectedGraphError;
  expect(e).toBeInstanceOf(NodeNotFoundError);
  expect(e.code).toBe("DG-008");
  expect(e.codeName).toBe("NODE_NOT_FOUND");
  expect(() => kit.toDot(g, { maxOutputBytes: 10 })).toThrow(OutputLimitExceededError);
  expect(kit.toMermaid(g).split("\n")[0]).toBe("graph LR");
  let units = 0;
  kit.graph({ meter: (n) => { units += n; } }).topologicalSort();
  expect(units >= 0).toBe(true);
}

describe("negative controls: relying on the unpromised fails under the kit", () => {
  const r = recorder();
  const shimTest = shimSuite({ seed: "negative controls", test: r.test });
  for (const [what, body] of Object.entries(RELYING)) shimTest(what, body);
  shimTest("promises only", promisesOnly);

  for (const what of Object.keys(RELYING)) {
    it(`a test relying on ${what} fails, at schedule ${FIRST_FAILING[what]}`, async () => {
      const result = await outcome(r.body(what));
      expect(result).toBeInstanceOf(ShimFailure);
      expect((result as ShimFailure).schedule.index).toBe(FIRST_FAILING[what]);
    });

    it(`the same test passes against the plain package (${what})`, () => {
      for (const schedule of schedulesFor(what, 0n, 3)) RELYING[what](createKit(schedule, inertDimensions));
    });
  }

  it("a test relying on the graph's class fails, even with shattering off", async () => {
    const shimClass = recorder();
    shimSuite({ seed: 1, test: shimClass.test })("class", (kit) => {
      expect(kit.graph() instanceof Graph).toBe(true);
    });
    expect(await outcome(shimClass.body("class"))).toBeInstanceOf(ShimFailure);
  });

  it("a test asserting only on promises passes under every schedule", async () => {
    expect(await outcome(r.body("promises only"))).toBe("passed");
  });
});
