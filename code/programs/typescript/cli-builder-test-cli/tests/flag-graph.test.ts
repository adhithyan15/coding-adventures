/**
 * flag-graph.test.ts -- the requires graph is built by index, never by id
 * =======================================================================
 *
 * A spec's flag ids need only be non-empty, so they may hold characters the
 * directed-graph library refuses in a node name. These tests pin that such
 * ids still load, cycle-check and validate exactly like ordinary ones, and
 * that an oversized scope is refused as a SpecLimitError, never as a graph
 * library error.
 *
 * Every test here runs under the directed-graph test kit (VER37 section
 * 5.8): `shimTest` runs the body eleven times, and in each run the graph
 * factory hands out a real graph whose UNPROMISED behaviour -- error text,
 * extra error fields, how errors print, the step meter's counts -- is
 * different. The kit's graph reaches cli-builder through the factory
 * parameter of `buildFlagGraph`, `FlagValidator` and `SpecLoader`. If
 * cli-builder ever relied on something the directed-graph contract does not
 * promise, these tests would fail, naming the schedule and seed.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { shimSuite } from "@coding-adventures/directed-graph-test-kit";
import { buildFlagGraph } from "@coding-adventures/cli-builder/src/flag-graph.js";
import { FlagValidator } from "@coding-adventures/cli-builder/src/flag-validator.js";
import { SpecLoader } from "@coding-adventures/cli-builder/src/spec-loader.js";
import { SpecError, SpecLimitError } from "@coding-adventures/cli-builder/src/errors.js";
import type { FlagDef } from "@coding-adventures/cli-builder/src/types.js";

function flag(id: string, requires: string[] = []): FlagDef {
  return {
    id,
    short: undefined,
    long: "x",
    singleDashLong: undefined,
    description: "d",
    type: "boolean",
    required: false,
    default: null,
    enumValues: [],
    conflictsWith: [],
    requires,
    requiredUnless: [],
    repeatable: false,
  };
}

/** Ids the graph library would refuse as node names (control characters,
 * line breaks, a lone surrogate, longer than its default name limit). */
const AWKWARD = ["a\u0000b", "line\nbreak", "\u2028", "\ud800", "x".repeat(2000)];

/** The suite seed: fixed text, since no ver37-seed build step exists yet. */
const shimTest = shimSuite({ seed: "cli-builder-test-cli/flag-graph", test: it });

describe("the requires graph", () => {
  it("is built by the real directed graph unless a factory is given", () => {
    // The production default, outside the kit: a cycle is still a cycle.
    const fg = buildFlagGraph([flag("a", ["b"]), flag("b", ["a"])]);
    expect(fg.graph.hasCycle()).toBe(true);
    expect([...fg.graph.transitiveClosure("f0")]).toEqual(["f1"]);
  });

  shimTest("indexes flags in order; the first flag with an id owns it", (kit) => {
    const fg = buildFlagGraph([flag("b", ["a", "missing"]), flag("a"), flag("b", ["b"])], undefined, kit.graph);
    expect(fg.nodeOf("b")).toBe("f0");
    expect(fg.nodeOf("a")).toBe("f1");
    expect(fg.nodeOf("missing")).toBe(undefined);
    expect(fg.idOf("f1")).toBe("a");
    expect(fg.edgeCount).toBe(2); // b -> a, and b -> b; "missing" adds none
    expect(fg.graph.size).toBe(2);
  });

  shimTest("refuses a scope too big for the graph as a SpecLimitError", (kit) => {
    const flags = [flag("a", ["b"]), flag("b", ["a"])];
    expect(() => buildFlagGraph(flags, { maxNodes: 1, maxEdges: 10 }, kit.graph)).toThrow(SpecLimitError);
    expect(() => buildFlagGraph(flags, { maxNodes: 10, maxEdges: 1 }, kit.graph)).toThrow(SpecLimitError);
    expect(buildFlagGraph(flags, { maxNodes: 2, maxEdges: 2 }, kit.graph).edgeCount).toBe(2);
  });

  shimTest("validates requirements between awkward ids, in declaration order", (kit) => {
    const [p, q, r] = AWKWARD;
    const validator = new FlagValidator([flag(p, [q]), flag(q, [r]), flag(r)], [], kit.graph);
    const errors = validator.validate({ [p]: true }, ["tool"]);
    expect(errors.map((e) => e.errorType)).toEqual(["missing_dependency_flag", "missing_dependency_flag"]);
    expect(validator.validate({ [p]: true, [q]: true, [r]: true }, ["tool"])).toEqual([]);
  });

  shimTest("ignores a present id that is not in the scope", (kit) => {
    const validator = new FlagValidator([flag("a", ["b"]), flag("b")], [], kit.graph);
    expect(validator.validate({ ghost: true }, ["tool"])).toEqual([]);
  });

  shimTest("loads a spec whose ids are longer than a graph node name may be", (kit) => {
    // The loader refuses control characters in any spec string, but a caller
    // may raise maxNameBytes past the graph's 1024-byte name limit.
    const a = "a".repeat(2000);
    const b = "b".repeat(2000);
    const spec = (requiresBack: boolean) => ({
      cli_builder_spec_version: "1.0",
      name: "tool",
      description: "d",
      flags: [
        { id: a, long: "one", description: "d", type: "boolean", requires: [b] },
        { id: b, long: "two", description: "d", type: "boolean", requires: requiresBack ? [a] : [] },
      ],
    });
    const limits = { maxNameBytes: 4096, maxStringBytes: 4096 };
    let edges = -1;
    const loaded = new SpecLoader("(test)", { limits, onGraphEdges: (n) => { edges = n; }, graphFactory: kit.graph })
      .loadFromObject(spec(false));
    expect(loaded.flags.map((f) => f.id.length)).toEqual([2000, 2000]);
    expect(edges).toBe(1);
    expect(() => new SpecLoader("(test)", { limits, graphFactory: kit.graph }).loadFromObject(spec(true))).toThrow(SpecError);
  });
});

describe("the graph factory is the caller's own option", () => {
  it("an inherited graphFactory is ignored, so a polluted prototype cannot choose the graph", () => {
    const cyclic = {
      cli_builder_spec_version: "1.0",
      name: "tool",
      description: "d",
      flags: [
        { id: "a", long: "one", description: "d", type: "boolean", requires: ["b"] },
        { id: "b", long: "two", description: "d", type: "boolean", requires: ["a"] },
      ],
    };
    // A factory whose graph never reports a cycle, offered only by
    // inheritance (an object with its own prototype, so nothing global is
    // changed).
    const blind = () => ({ addNode() {}, addEdge() {}, hasCycle: () => false, transitiveClosure: () => new Set(), size: 0 });
    const inherited = Object.create({ graphFactory: blind }) as object;
    expect(() => new SpecLoader("(test)", inherited).loadFromObject(cyclic)).toThrow(SpecError);
    const notAFunction = { graphFactory: 1 } as object;
    expect(() => new SpecLoader("(test)", notAFunction).loadFromObject(cyclic)).toThrow(SpecError);
  });
});
