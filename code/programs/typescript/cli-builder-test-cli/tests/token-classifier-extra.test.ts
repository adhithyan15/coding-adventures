/**
 * token-classifier-extra.test.ts — Additional coverage for TokenClassifier.
 *
 * The existing token-classifier.test.ts covers the main token types. This file
 * targets the rest: stacks of short flags (with a value-taking flag first,
 * last, in the middle, or followed by an unknown character), duplicate flag
 * declarations (first one wins in each map), and tokens with an embedded "=".
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { TokenClassifier } from "@coding-adventures/cli-builder/src/token-classifier.js";
import type { FlagDef } from "@coding-adventures/cli-builder/src/types.js";

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

function makeFlag(
  id: string,
  opts: Partial<FlagDef> & { type?: string } = {},
): FlagDef {
  return {
    id,
    short: opts.short,
    long: opts.long,
    singleDashLong: opts.singleDashLong,
    description: id,
    type: (opts.type ?? "boolean") as FlagDef["type"],
    required: false,
    default: null,
    enumValues: [],
    conflictsWith: [],
    requires: [],
    requiredUnless: [],
    repeatable: false,
  };
}

/** Flags: x=boolean, y=boolean, n=integer (non-boolean), o=string (non-boolean) */
const MIXED_FLAGS: FlagDef[] = [
  makeFlag("flag-x", { short: "x" }),          // boolean
  makeFlag("flag-y", { short: "y" }),          // boolean
  makeFlag("flag-z", { short: "z" }),          // boolean
  makeFlag("flag-n", { short: "n", type: "integer" }),  // non-boolean
  makeFlag("flag-o", { short: "o", type: "string" }),   // non-boolean
];

// ---------------------------------------------------------------------------
// _classifyStack: non-boolean as last char (no preceding booleans)
// ---------------------------------------------------------------------------

describe("TokenClassifier — _classifyStack: non-boolean last char only", () => {
  it("-n alone → SHORT_FLAG (non-boolean, value follows)", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    // -n: firstFlag is non-boolean, remainder is empty → SHORT_FLAG
    const result = c.classify("-n");
    expect(result.type).toBe("SHORT_FLAG");
    if (result.type === "SHORT_FLAG") {
      expect(result.char).toBe("n");
    }
  });

  it("-o alone → SHORT_FLAG (non-boolean, value follows)", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-o");
    expect(result.type).toBe("SHORT_FLAG");
    if (result.type === "SHORT_FLAG") {
      expect(result.char).toBe("o");
    }
  });
});

// ---------------------------------------------------------------------------
// _classifyStack: stacking boolean + non-boolean at end
// ---------------------------------------------------------------------------

describe("TokenClassifier — _classifyStack: boolean prefix + non-boolean at end", () => {
  it("-xn: x=boolean, n=non-boolean last → STACKED_FLAGS([x, n])", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-xn");
    // x is boolean, n is non-boolean at the end; _tryStack should handle this
    expect(result.type).toBe("STACKED_FLAGS");
    if (result.type === "STACKED_FLAGS") {
      expect(result.chars).toContain("x");
      expect(result.chars).toContain("n");
    }
  });

  it("-yn: y=boolean, n=non-boolean last → STACKED_FLAGS([y, n])", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-yn");
    expect(result.type).toBe("STACKED_FLAGS");
    if (result.type === "STACKED_FLAGS") {
      expect(result.chars).toContain("y");
      expect(result.chars).toContain("n");
    }
  });

  it("-xyz: all booleans → STACKED_FLAGS([x, y, z])", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-xyz");
    expect(result.type).toBe("STACKED_FLAGS");
    if (result.type === "STACKED_FLAGS") {
      expect(result.chars).toEqual(["x", "y", "z"]);
    }
  });
});

// ---------------------------------------------------------------------------
// _classifyStack: non-boolean NOT as last char (inline value case)
// ---------------------------------------------------------------------------

describe("TokenClassifier — _classifyStack: non-boolean not last char", () => {
  it("-n20: n=non-boolean, '20' is inline value → SHORT_FLAG_WITH_VALUE", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-n20");
    // firstFlag=n is non-boolean, remainder="20" is non-empty → SHORT_FLAG_WITH_VALUE
    expect(result.type).toBe("SHORT_FLAG_WITH_VALUE");
    if (result.type === "SHORT_FLAG_WITH_VALUE") {
      expect(result.char).toBe("n");
      expect(result.value).toBe("20");
    }
  });

  it("-ofoo: o=non-boolean, 'foo' is inline value → SHORT_FLAG_WITH_VALUE", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-ofoo");
    expect(result.type).toBe("SHORT_FLAG_WITH_VALUE");
    if (result.type === "SHORT_FLAG_WITH_VALUE") {
      expect(result.char).toBe("o");
      expect(result.value).toBe("foo");
    }
  });

  it("-xnVALUE: x is boolean, so n takes the rest of the token", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    expect(c.classify("-xnVALUE")).toEqual({
      type: "STACKED_FLAGS",
      chars: ["x", "n"],
      value: "VALUE",
    });
  });
});

// ---------------------------------------------------------------------------
// An unknown char after a boolean
// ---------------------------------------------------------------------------

describe("TokenClassifier — unknown char in a stack", () => {
  it("-xQ: x=boolean, Q=unknown → the whole token is UNKNOWN_FLAG", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-xQ");
    expect(result.type).toBe("UNKNOWN_FLAG");
    if (result.type === "UNKNOWN_FLAG") {
      expect(result.raw).toBe("-xQ");
    }
  });

  it("-yQ: y=boolean, Q=unknown → UNKNOWN_FLAG", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    const result = c.classify("-yQ");
    expect(result.type).toBe("UNKNOWN_FLAG");
  });
});

// ---------------------------------------------------------------------------
// Duplicate flag declarations: first wins
// ---------------------------------------------------------------------------

describe("TokenClassifier — duplicate flag declarations: first wins", () => {
  it("second flag with same short char is ignored in lookupByShort", () => {
    const flags: FlagDef[] = [
      makeFlag("first", { short: "v" }),
      makeFlag("second", { short: "v" }),
    ];
    const c = new TokenClassifier(flags);
    const found = c.lookupByShort("v");
    expect(found?.id).toBe("first");
  });

  it("second flag with same long name is ignored in lookupByLong", () => {
    const flags: FlagDef[] = [
      makeFlag("first", { long: "verbose" }),
      makeFlag("second", { long: "verbose" }),
    ];
    const c = new TokenClassifier(flags);
    const found = c.lookupByLong("verbose");
    expect(found?.id).toBe("first");
  });

  it("second flag with same singleDashLong name is ignored in lookupBySingleDashLong", () => {
    const flags: FlagDef[] = [
      makeFlag("first", { singleDashLong: "classpath" }),
      makeFlag("second", { singleDashLong: "classpath" }),
    ];
    const c = new TokenClassifier(flags);
    const found = c.lookupBySingleDashLong("classpath");
    expect(found?.id).toBe("first");
  });
});

// ---------------------------------------------------------------------------
// Empty flag list edge cases
// ---------------------------------------------------------------------------

describe("TokenClassifier — empty flag list", () => {
  it("any single-dash token is UNKNOWN_FLAG when no flags defined", () => {
    const c = new TokenClassifier([]);
    expect(c.classify("-v").type).toBe("UNKNOWN_FLAG");
    expect(c.classify("-verbose").type).toBe("UNKNOWN_FLAG");
  });

  it("long flags are still classified as LONG_FLAG even with no flags defined", () => {
    const c = new TokenClassifier([]);
    expect(c.classify("--verbose")).toEqual({ type: "LONG_FLAG", name: "verbose" });
  });

  it("positionals work with no flags defined", () => {
    const c = new TokenClassifier([]);
    expect(c.classify("hello")).toEqual({ type: "POSITIONAL", value: "hello" });
  });
});

// ---------------------------------------------------------------------------
// LONG_FLAG_WITH_VALUE with empty name
// ---------------------------------------------------------------------------

describe("TokenClassifier — LONG_FLAG_WITH_VALUE edge cases", () => {
  it("'--=value' → LONG_FLAG_WITH_VALUE with empty name and value 'value'", () => {
    const c = new TokenClassifier([]);
    const result = c.classify("--=value");
    // rest = "=value", eqIdx = 0
    // name = rest.slice(0, 0) = "", value = rest.slice(1) = "value"
    expect(result.type).toBe("LONG_FLAG_WITH_VALUE");
    if (result.type === "LONG_FLAG_WITH_VALUE") {
      expect(result.name).toBe("");
      expect(result.value).toBe("value");
    }
  });

  it("'--name=' → LONG_FLAG_WITH_VALUE with empty value", () => {
    const c = new TokenClassifier([]);
    const result = c.classify("--name=");
    expect(result.type).toBe("LONG_FLAG_WITH_VALUE");
    if (result.type === "LONG_FLAG_WITH_VALUE") {
      expect(result.name).toBe("name");
      expect(result.value).toBe("");
    }
  });
});

// ---------------------------------------------------------------------------
// SHORT_FLAG with boolean flag and non-empty remainder that fails _tryStack
// and falls to _classifyStack
// ---------------------------------------------------------------------------

describe("TokenClassifier — short boolean flag with failing remainder", () => {
  it("-xQZW: x=boolean, Q=unknown → _tryStack fails → _classifyStack → UNKNOWN_FLAG", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    // x is boolean, remainder="QZW" is all unknown
    // _tryStack: Q is unknown → returns null
    // _classifyStack("xQZW"): x is boolean (ok), Q is unknown → UNKNOWN_FLAG
    const result = c.classify("-xQZW");
    expect(result.type).toBe("UNKNOWN_FLAG");
  });
});

// ---------------------------------------------------------------------------
// Booleans, then a flag that takes a value, then the value
// ---------------------------------------------------------------------------

describe("TokenClassifier — booleans, then a value flag and its value", () => {
  it("-xynabc: the value is what follows n", () => {
    const c = new TokenClassifier(MIXED_FLAGS);
    expect(c.classify("-xynabc")).toEqual({
      type: "STACKED_FLAGS",
      chars: ["x", "y", "n"],
      value: "abc",
    });
  });
});
