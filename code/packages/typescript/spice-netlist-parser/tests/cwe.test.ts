/**
 * Hostile decks, by CWE class.
 *
 * A netlist is data from somewhere else. Each test below is a small deck that
 * tries to make the parser hang, exhaust memory or overflow the stack, and the
 * expected answer is always a prompt, ordinary NetlistParseError.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { NetlistParseError, parseNetlist, runNetlist } from "../src/index.js";

const BASE = "V1 in 0 DC 1\nR1 in 0 1k\n";
const refuses = (deck: string, words: string) => {
  expect(() => parseNetlist(deck)).toThrow(NetlistParseError);
  expect(() => parseNetlist(deck)).toThrow(words);
};

describe("CWE-400 and CWE-835: a short card cannot ask for unlimited work", () => {
  for (const [card, words] of [
    [".dc V1 0 1 1p", ".dc point count exceeds"],
    [".dc V1 0 1 1m V1 0 1 1m", ".dc point count exceeds"],
    [".dc V1 1e17 2e17 1", ".dc step is too small"],
    [".dc V1 100000000000000000 100000000000000064 1", ".dc step is too small"],
    [".tran 1p 1", ".tran point count exceeds"],
    [".tran 1n 1e999", ".tran point count exceeds"],
    [".ac dec 1000000000 1 10", ".ac point count exceeds"],
    [".ac dec 10 1 1e999", ".ac point count exceeds"],
    [".noise v(in) V1 lin 1000000000 1 10", ".noise point count exceeds"],
    [".noise v(in) V1 dec 10 1 1e999", ".noise point count exceeds"],
  ] as const) {
    it(`CWE-400: refuses ${card}`, () => refuses(`${BASE}${card}\n`, words));
  }

  it("CWE-770: refuses a .step sweep with too many values", () => {
    refuses(`${BASE}.step param x 0 1 1p\n.op\n`, ".step value count exceeds");
    refuses(`${BASE}.step param x 1e17 100000000000000064 1\n.op\n`, ".step param increment is too small");
  });

  it("CWE-770: refuses .step cards that multiply into too many runs", () => {
    const deck = `${BASE}.step param a 1 200 1\n.step param b 1 200 1\n.op\n`;
    expect(() => runNetlist(deck)).toThrow(".step run count exceeds");
  });

  it("CWE-400: still runs ordinary sweeps", () => {
    expect(runNetlist(`${BASE}.dc V1 0 1 0.5\n.step param x 1 2 1\n`)).toHaveLength(2);
  });
});

describe("CWE-776 and CWE-674: subcircuit expansion", () => {
  /** s0 holds `copies` of s1, which holds `copies` of s2, and so on. */
  const tower = (levels: number, copies: number, leaf: string) => {
    let deck = "";
    for (let i = 0; i < levels; i += 1) {
      deck += `.subckt s${i} a\n`;
      for (let c = 0; c < copies; c += 1) deck += `X${c} a s${i + 1}\n`;
      deck += ".ends\n";
    }
    return `${deck}.subckt s${levels} a\n${leaf}.ends\nX0 1 s0\n`;
  };

  it("CWE-776: refuses a tower that would expand to 2^30 parts", () => {
    refuses(tower(30, 2, "R1 a 0 1\n"), "subcircuit instance count exceeds");
  });

  it("CWE-776: refuses the same tower when it expands to no parts at all", () => {
    refuses(tower(30, 2, ""), "subcircuit instance count exceeds");
  });

  it("CWE-674: refuses nesting deeper than 100", () => {
    refuses(tower(5000, 1, "R1 a 0 1\n"), "subcircuit nesting depth exceeds");
  });

  it("CWE-674: refuses a subcircuit that contains itself", () => {
    refuses(".subckt s a\nX1 a s\n.ends\nX0 1 s\n", "recursive subcircuit expansion");
  });
});

describe("CWE-1333: regular expressions stay linear", () => {
  it("CWE-1333: rejects a 200,000 character .model body promptly", () => {
    const started = performance.now();
    refuses(`.model m D (${"a".repeat(200_000)})\n`, "invalid .model parameter syntax");
    // Quadratic backtracking took minutes here; the bound is deliberately loose.
    expect(performance.now() - started).toBeLessThan(10_000);
  });
});

describe("CWE-20 and CWE-1321: malformed input and reserved names", () => {
  it("CWE-20: refuses unbalanced parentheses however many there are", () => {
    refuses(`V1 in 0 ${"(".repeat(100_000)}\n`, "unclosed parenthesis");
  });

  it("CWE-1321: does not find a subcircuit on Object.prototype", () => {
    for (const name of ["toString", "constructor", "__proto__"]) {
      refuses(`X1 in ${name}\n`, "unknown subcircuit");
    }
  });
});
