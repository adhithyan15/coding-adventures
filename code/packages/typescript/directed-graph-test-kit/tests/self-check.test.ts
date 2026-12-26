/**
 * self-check.test.ts -- the kit shatters, and covers the whole API
 * ================================================================
 *
 * VER37 section 5.7. Conformance (conformance.test.ts) shows the kit keeps
 * every promise; this file shows it is not merely inert:
 *
 *   1. SHATTER COVERAGE. Across the schedules of a few tests, every
 *      unspecified dimension takes at least two different values.
 *   2. The negative control: the same check, run on a kit whose shattering
 *      is turned off (fixtures/negative/inert-dimensions.ts), names every
 *      dimension. A coverage check that cannot fail would prove nothing.
 *   3. DRIFT. The wrappers define every public member of the real classes,
 *      and nothing more, so a method added to `Graph` cannot slip past the
 *      kit unwrapped (the type `GraphPort` catches it at compile time too).
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { Graph, LabeledDirectedGraph } from "@coding-adventures/directed-graph";
import { createKit, type Kit } from "../src/kit.js";
import { shatteringDimensions, type Dimensions } from "../src/dimensions.js";
import { WRAPPER_PROTOTYPES } from "../src/graphs.js";
import { schedulesFor, normaliseSeed } from "../src/seeds.js";
import { observe, shatterCoverageProblems } from "./support/shatter-coverage.js";
import { inertDimensions } from "../fixtures/negative/inert-dimensions.js";

/** The kits of every schedule of three tests, built with `dims`. */
function kits(dims: (schedule: Parameters<typeof shatteringDimensions>[0]) => Dimensions): Kit[] {
  const seed = normaliseSeed("self-check");
  return ["first", "second", "third"].flatMap((name) =>
    schedulesFor(name, seed, 3).map((schedule) => createKit(schedule, dims(schedule))),
  );
}

const DIMENSIONS = [
  "message", "stack", "extra string key", "extra symbol key", "toString", "toJSON",
  "toPrimitive", "inspect", "meter", "table meter",
];

describe("shatter coverage", () => {
  it("observes every unspecified dimension", () => {
    expect(Object.keys(observe(kits(shatteringDimensions)[0]))).toEqual(DIMENSIONS);
  });

  it("every unspecified dimension takes at least two values across schedules", () => {
    expect(shatterCoverageProblems(kits(shatteringDimensions))).toEqual([]);
  });

  it("each schedule replays exactly: the same schedule observes the same values", () => {
    const [a] = kits(shatteringDimensions);
    const [b] = kits(shatteringDimensions);
    expect(observe(b)).toEqual(observe(a));
  });

  it("a kit with shattering turned off fails on every dimension", () => {
    expect(shatterCoverageProblems(kits(() => inertDimensions))).toEqual(
      DIMENSIONS.map((d) => `VER37_SHATTER_COVERAGE: ${d}`),
    );
  });
});

/**
 * Members TypeScript marks `private`. They are on the prototype at run time
 * but no consumer may call them, so the wrappers do not forward them. A new
 * name here needs a reason; a new PUBLIC member of `Graph` also fails to
 * compile, because the wrappers implement `GraphPort` (every `keyof Graph`).
 */
const PRIVATE = new Set([
  "checkName", "checkValue", "checkProperties", "propertyGrowth", "insertNode", "setWeight", "reach", "metered",
  "_labelSet",
]);

/** Every public member name of a class: its prototype's own keys. */
function members(proto: object): string[] {
  return Object.getOwnPropertyNames(proto).filter((k) => k !== "constructor" && !PRIVATE.has(k)).sort();
}

describe("the wrappers cover the whole public API", () => {
  it("of Graph", () => {
    expect(members(WRAPPER_PROTOTYPES.graph)).toEqual(members(Graph.prototype));
  });

  it("of LabeledDirectedGraph", () => {
    expect(members(WRAPPER_PROTOTYPES.labeled)).toEqual(members(LabeledDirectedGraph.prototype));
  });

  it("are frozen, prototypes and instances alike", () => {
    const kit = kits(shatteringDimensions)[0];
    expect(Object.isFrozen(WRAPPER_PROTOTYPES.graph)).toBe(true);
    expect(Object.isFrozen(WRAPPER_PROTOTYPES.labeled)).toBe(true);
    expect(Object.isFrozen(kit.graph())).toBe(true);
    expect(Object.isFrozen(kit.labeledGraph())).toBe(true);
    expect(Object.isFrozen(kit)).toBe(true);
  });
});
