/**
 * conformance.test.ts -- the kit changes nothing the contract promises
 * ====================================================================
 *
 * VER37 section 5.7: a double (here, the shim) that breaks a promise is
 * `VER37_DOUBLE_NONCONFORMANT`. Under EVERY schedule, a shimmed graph is
 * driven through property-generated operation sequences beside a real one,
 * and the two must agree on every result, every refusal's code, code name
 * and class, and the whole state after every step (tests/support/
 * scenarios.ts).
 *
 * The negative control: a sabotaged kit that swaps every refusal for a
 * CycleError must be caught by the same comparison.
 */

import { describe, it, expect, assertProperty, SplitMix64 } from "@coding-adventures/test-bootstrap";
import {
  Graph,
  InvalidLimitError,
  InvalidOptionError,
  LabeledDirectedGraph,
  NodeNotFoundError,
  toAsciiTable,
  toDot,
} from "@coding-adventures/directed-graph";
import { shimSuite } from "../src/index.js";
import { createKit, forwardOptions } from "../src/kit.js";
import { shatteringDimensions } from "../src/dimensions.js";
import { schedulesFor } from "../src/seeds.js";
import { compareRun, scenarioGen } from "./support/scenarios.js";
import { codeChangingDimensions } from "../fixtures/negative/code-changing-dimensions.js";
import { inertDimensions } from "../fixtures/negative/inert-dimensions.js";

const shimTest = shimSuite({ seed: "directed-graph-test-kit/conformance", test: it });

describe("conformance under every schedule", () => {
  shimTest("a shimmed graph answers exactly what the real graph answers", (kit) => {
    assertProperty(
      scenarioGen(30),
      (scenario) => {
        const problems = compareRun(kit, scenario);
        if (problems.length > 0) throw new Error(problems.join("; "));
        return true;
      },
      { numTests: 150, seed: 0x5eedn, revealCounterexamples: true },
    );
  });

  shimTest("reads each option once, as the real graph does", (kit) => {
    const reads = (box: Record<string, number>) => ({
      get allowSelfLoops() { box.allowSelfLoops = (box.allowSelfLoops ?? 0) + 1; return true; },
      get limits() { box.limits = (box.limits ?? 0) + 1; return { maxNodes: 5 }; },
      get meter() { box.meter = (box.meter ?? 0) + 1; return () => {}; },
      get maxOutputBytes() { box.maxOutputBytes = (box.maxOutputBytes ?? 0) + 1; return 1000; },
    });
    const plain: Record<string, number> = {};
    const shim: Record<string, number> = {};
    const real = new Graph(reads(plain));
    const shimmed = kit.graph(reads(shim));
    expect(shim).toEqual(plain);
    new LabeledDirectedGraph(reads(plain));
    kit.labeledGraph(reads(shim));
    expect(shim).toEqual(plain);
    real.addEdge("a", "a");
    shimmed.addEdge("a", "a");
    expect(kit.toAsciiTable(shimmed, reads(shim))).toBe(toAsciiTable(real, reads(plain)));
    expect(shim).toEqual(plain);
  });

  shimTest("passes a throwing options getter through as the real graph's refusal", (kit) => {
    const hostile = { get limits(): never { throw new Error("caller's own failure"); } };
    expect(() => new Graph(hostile)).toThrow(InvalidLimitError);
    expect(() => kit.graph(hostile)).toThrow(InvalidLimitError);
    expect(() => kit.toAsciiTable(kit.graph(), { get meter(): never { throw new Error("x"); } })).toThrow(InvalidOptionError);
  });

  shimTest("renders real graphs and kit graphs alike, and refuses strangers", (kit) => {
    const real = new Graph();
    real.addEdge("b", "a");
    const shimmed = kit.graph();
    shimmed.addEdge("b", "a");
    expect(kit.toDot(real)).toBe(toDot(real));
    expect(kit.toDot(shimmed)).toBe(toDot(real));
    expect(() => kit.toMermaid({} as never)).toThrow(InvalidOptionError);
  });

  shimTest("hands out wrappers, never the real classes", (kit) => {
    const labeled = kit.labeledGraph();
    labeled.addEdge("s", "t", "go");
    const under = labeled.underlying();
    expect(under instanceof Graph).toBe(false);
    expect(labeled instanceof LabeledDirectedGraph).toBe(false);
    expect(under.edges()).toEqual([["s", "t"]]);
    expect(() => under.removeNode("zz")).toThrow(NodeNotFoundError);
    expect(Object.isFrozen(under)).toBe(true);
  });
});

describe("conformance negative controls", () => {
  /** How many of 60 generated scenarios a kit built with `dims` gets wrong. */
  const failures = (dims: Parameters<typeof createKit>[1]): number => {
    const [schedule] = schedulesFor("negative control", 0n, 0);
    const kit = createKit(schedule, dims);
    const gen = scenarioGen(20);
    const rng = new SplitMix64(99n);
    let failed = 0;
    for (let i = 0; i < 60; i++) if (compareRun(kit, gen.sample(rng)).length > 0) failed += 1;
    return failed;
  };

  it("a kit that changes an error's code or class fails conformance", () => {
    expect(failures(codeChangingDimensions)).toBeGreaterThan(0);
  });

  it("the real kit and the inert kit both conform on the same scenarios", () => {
    const [schedule] = schedulesFor("negative control", 0n, 0);
    expect(failures(shatteringDimensions(schedule))).toBe(0);
    expect(failures(inertDimensions)).toBe(0);
  });
});

describe("the options stand-in", () => {
  it("answers every question about the caller's options from the caller's object", () => {
    const [schedule] = schedulesFor("stand-in", 0n, 0);
    const proto = { inherited: 1 };
    const given = Object.assign(Object.create(proto) as object, { limits: { maxNodes: 2 }, meter: 5 });
    const stand = forwardOptions(given, shatteringDimensions(schedule)) as Record<string, unknown>;
    expect("limits" in stand).toBe(true);
    expect("inherited" in stand).toBe(true);
    expect(Object.hasOwn(stand, "inherited")).toBe(false);
    expect(Reflect.ownKeys(stand)).toEqual(["limits", "meter"]);
    expect(Object.getPrototypeOf(stand)).toBe(proto);
    expect(stand.limits).toBe((given as { limits: unknown }).limits);
    expect(stand.meter).toBe(5); // not a function: passed on as it is
    expect(forwardOptions(7, inertDimensions)).toBe(7);
  });
});
