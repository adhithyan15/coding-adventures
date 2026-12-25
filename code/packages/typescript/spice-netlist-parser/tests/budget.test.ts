/**
 * Resource exhaustion from short decks (CWE-400, CWE-770, CWE-835). Every deck
 * here is a few lines, or one repeated line, and must be refused before the
 * work it asks for is started.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { parseNetlist, runNetlist, runNetlistJson } from "../src/index.js";

const circuit = "* budget\nV1 in 0 DC 1 AC 1\nR1 in 0 1k\n";
const deck = (...lines: string[]) => `${circuit}${lines.join("\n")}\n.end\n`;
const lines = (count: number, line: (index: number) => string) =>
  Array.from({ length: count }, (_value, index) => line(index));

/** `X` lines using one subcircuit of `parts` resistors. */
const expanded = (parts: number, uses: number, node = "0") =>
  deck(
    ".subckt big a",
    ...lines(parts, (i) => `R${i} a ${node} 1k`),
    ".ends",
    ...lines(uses, (i) => `X${i} in big`),
    ".op",
  );

describe("CWE-835: .step must terminate", () => {
  it("CWE-835: refuses a start, stop or increment that is not finite", () => {
    for (const card of ["0 1 1e999", "0 1e999 1", "1e999 0 1"]) {
      expect(() => parseNetlist(deck(`.step param x ${card}`))).toThrow("must be finite");
    }
  });

  it("CWE-835: keeps the stop value that rounding leaves a hair short", () => {
    const parsed = parseNetlist(deck(".step param x 0 0.3 0.1"));
    expect(parsed.stepCards[0]!.values).toHaveLength(4);
  });

  it("CWE-835: refuses frequencies where a sweep cannot advance", () => {
    for (const card of [
      ".ac dec 10 4.9e-324 1",
      ".ac dec 1 1e299 1.7976931348623157e308",
      ".noise v(in) V1 dec 10 4.9e-324 1",
    ]) {
      expect(() => parseNetlist(deck(card))).toThrow("frequenc");
    }
    // start == stop with a huge count gives a ratio of exactly 1.
    expect(() => parseNetlist(deck(".ac dec 1e300 1 1"))).toThrow("point count exceeds");
  });
});

describe("CWE-770: limits apply to the whole deck", () => {
  const over = "total analysis point count of the deck exceeds";

  it("CWE-770: step runs multiply analysis points", () => {
    const hostile = deck(".param p 1", ".step param p 1 10000 1", ".dc V1 0 999999 1");
    expect(() => runNetlist(hostile)).toThrow(over);
    expect(() => runNetlistJson(hostile)).toThrow(over);
  });

  it("CWE-770: many analysis cards add up", () => {
    expect(() => runNetlist(deck(...lines(40, () => ".dc V1 0 999999 1")))).toThrow(over);
  });

  it("CWE-770: temperatures multiply analysis points", () => {
    expect(() => runNetlist(deck(".temp 25 50 75", ".dc V1 0 50000 1"))).toThrow(over);
  });

  it("CWE-770: a stepped parameter that grows a sweep is costed before any run", () => {
    const hostile = deck(".param s 1", ".step param s list 1 999999 999999", ".dc V1 0 {s} 1");
    expect(() => runNetlist(hostile)).toThrow(over);
  });

  it("CWE-400: an analysis line hidden in .control is refused before it runs", () => {
    const hostile = deck(".op", ".control", ...lines(40, () => ".dc V1 0 999999 1"), ".endc");
    expect(() => runNetlistJson(hostile)).toThrow("did not match the parser analysis plan");
  });

  it("CWE-770: points are limited harder on a large circuit", () => {
    const hostile = deck(...lines(1000, (i) => `R${i + 2} in 0 1k`), ".dc V1 0 10000 1");
    expect(() => runNetlist(hostile)).toThrow("analysis points times elements exceeds");
  });

  it("CWE-770: elements are limited over all runs and temperatures", () => {
    const hostile = deck(
      ...lines(2000, (i) => `R${i + 2} in 0 1k`),
      ".param p 1",
      ".step param p 1 10000 1",
    );
    expect(() => runNetlist(hostile)).toThrow("total element count over all runs exceeds");
  });

  it("CWE-770: a deck inside the budget still runs", () => {
    const results = runNetlist(deck(".param p 1", ".step param p 1 3 1", ".dc V1 0 1 1"));
    expect(results).toHaveLength(3);
  });
});

describe("CWE-770: parsing does not allocate past the limits", () => {
  it("CWE-770: .step cards are refused as their product passes the limit", () => {
    const cards = lines(40000, (i) => `.step param p${i} 1 10000 1`);
    expect(() => parseNetlist(deck(...cards))).toThrow(".step run count exceeds");
  });

  it("CWE-770: single-value .step cards are limited in number", () => {
    const cards = lines(40000, (i) => `.step param p${i} list 1`);
    expect(() => parseNetlist(deck(...cards))).toThrow(".step card count exceeds");
  });

  it("CWE-770: .noise frequencies are counted across cards", () => {
    const card = ".noise v(in) V1 lin 600000 1 2";
    expect(() => parseNetlist(deck(card, card))).toThrow(".noise point count exceeds");
  });

  it("CWE-776: expanded elements are limited, not only instances", () => {
    expect(() => parseNetlist(expanded(1000, 101))).toThrow("circuit element count exceeds");
  });

  it("CWE-776: the text expansion produces is limited", () => {
    const hostile = expanded(10, 200, "n".repeat(30000));
    expect(() => parseNetlist(hostile)).toThrow("expanded subcircuit text exceeds");
  });

  it("CWE-770: octave sweeps are counted per octave", () => {
    // 100,000 per octave over three decades is 996,578 points; over six it is
    // 1,993,157, which a per-decade estimate would call 600,000.
    expect(parseNetlist(deck(".ac oct 100000 1 1k")).analyses).toHaveLength(1);
    expect(() => parseNetlist(deck(".ac oct 100000 1 1meg"))).toThrow(".ac point count exceeds");
  });
});
