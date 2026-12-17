import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { expectMatchObject } from "./match-object.js";
import { excelCasAdapter } from "../src/adapters/excel-cas.js";
import { createSpreadsheet, Workbook } from "../src/index.js";
import { parseA1, printA1 } from "../src/address.js";
import { EMPTY, num, text, type CellValue } from "../src/cell-value.js";
import type { CellResolver } from "../src/adapter.js";

/** A resolver backed by a plain {A1: value} map, for adapter-only tests. */
function mapResolver(cells: Record<string, CellValue>): CellResolver {
  return (addr) => cells[printA1(addr)] ?? EMPTY;
}

describe("excelCasAdapter.isFormula", () => {
  it("recognizes a leading = as a formula", () => {
    expect(excelCasAdapter.isFormula("=A1")).toBe(true);
    expect(excelCasAdapter.isFormula("42")).toBe(false);
    expect(excelCasAdapter.isFormula("hello")).toBe(false);
  });
});

describe("excelCasAdapter.dependencies", () => {
  it("extracts single cell refs", () => {
    const deps = excelCasAdapter.dependencies("=A1+B2").map(printA1);
    expect(deps.sort()).toEqual(["A1", "B2"]);
  });

  it("expands a range into its cells", () => {
    const deps = excelCasAdapter.dependencies("=SUM(B1:B5)").map(printA1);
    expect(deps).toEqual(["B1", "B2", "B3", "B4", "B5"]);
  });

  it("handles multi-range and mixed args", () => {
    const deps = excelCasAdapter.dependencies("=SUM(A1:A2,C1)").map(printA1);
    expect(deps.sort()).toEqual(["A1", "A2", "C1"]);
  });

  it("returns [] for an unparseable formula rather than throwing", () => {
    expect(excelCasAdapter.dependencies("=((")).toEqual([]);
  });
});

describe("excelCasAdapter.evaluate — arithmetic & precedence", () => {
  const cells = {
    A1: num(2),
    A2: num(4),
    A3: num(6),
    B2: num(3),
  };
  const resolve = mapResolver(cells);
  const ev = (f: string) => excelCasAdapter.evaluate(f, resolve);

  it("respects * over + precedence (=A1+B2*3 → 2 + 3*3 = 11)", () => {
    expectMatchObject(ev("=A1+B2*3"), { kind: "number", value: 11 });
  });

  it("honours parentheses (=(A1+B2)*3 → 15)", () => {
    expectMatchObject(ev("=(A1+B2)*3"), { value: 15 });
  });

  it("evaluates exponentiation right-associatively (=2^3^2 → 512)", () => {
    expectMatchObject(ev("=2^3^2"), { value: 512 });
  });

  it("handles subtraction and unary minus", () => {
    expectMatchObject(ev("=A2-A1"), { value: 2 });
    expectMatchObject(ev("=-A1"), { value: -2 });
  });

  it("handles floats (=1.5+2 → 3.5)", () => {
    expectMatchObject(ev("=1.5+2"), { value: 3.5 });
  });

  it("handles exact rational division (=10/4 → 2.5)", () => {
    expectMatchObject(ev("=10/4"), { value: 2.5 });
  });

  it("postfix percent (=A1% → 0.02)", () => {
    expectMatchObject(ev("=A1%"), { value: 0.02 });
  });

  it("text concatenation with & ", () => {
    const r = mapResolver({ A1: text("foo") });
    expectMatchObject(excelCasAdapter.evaluate('=A1&"bar"', r), {
      kind: "text",
      value: "foobar",
    });
  });

  it("comparison yields a boolean", () => {
    expectMatchObject(ev("=A1<A2"), { kind: "boolean", value: true });
    expectMatchObject(ev("=A1=A2"), { kind: "boolean", value: false });
  });
});

describe("excelCasAdapter.evaluate — functions", () => {
  const cells = { A1: num(1), A2: num(2), A3: num(3), B1: num(10), B5: num(50) };
  const resolve = mapResolver(cells);
  const ev = (f: string) => excelCasAdapter.evaluate(f, resolve);

  it("SUM over a range", () => {
    expectMatchObject(ev("=SUM(A1:A3)"), { value: 6 });
  });

  it("AVERAGE over a range", () => {
    expectMatchObject(ev("=AVERAGE(A1:A3)"), { value: 2 });
  });

  it("MIN / MAX / COUNT", () => {
    expectMatchObject(ev("=MIN(A1:A3)"), { value: 1 });
    expectMatchObject(ev("=MAX(A1:A3)"), { value: 3 });
    expectMatchObject(ev("=COUNT(A1:A3)"), { value: 3 });
  });

  it("SUM with mixed cell + literal args", () => {
    expectMatchObject(ev("=SUM(A1,B1,5)"), { value: 16 });
  });

  it("nested arithmetic on a function (=SUM(A1:A3)/2 → 3)", () => {
    expectMatchObject(ev("=SUM(A1:A3)/2"), { value: 3 });
  });

  it("AVERAGE over an empty range is #DIV/0!", () => {
    const r = mapResolver({});
    expectMatchObject(excelCasAdapter.evaluate("=AVERAGE(Z1:Z3)", r), { code: "#DIV/0!" });
  });

  it("skips empty cells inside a range (blank ≠ zero for AVERAGE)", () => {
    // A1=1, A3=3, A2 blank → AVERAGE = (1+3)/2 = 2, not (1+0+3)/3
    const r = mapResolver({ A1: num(1), A3: num(3) });
    expectMatchObject(excelCasAdapter.evaluate("=AVERAGE(A1:A3)", r), { value: 2 });
    expectMatchObject(excelCasAdapter.evaluate("=COUNT(A1:A3)", r), { value: 2 });
  });

  it("unknown function → #NAME?", () => {
    expectMatchObject(ev("=BOGUS(A1)"), { code: "#NAME?" });
  });
});

describe("excelCasAdapter.evaluate — errors & edge cases", () => {
  const resolve = mapResolver({ A1: num(5) });

  it("division by zero → #DIV/0!", () => {
    expectMatchObject(excelCasAdapter.evaluate("=1/0", resolve), { code: "#DIV/0!" });
    expectMatchObject(excelCasAdapter.evaluate("=A1/0", resolve), { code: "#DIV/0!" });
  });

  it("empty cell coerces to 0 in arithmetic", () => {
    expectMatchObject(excelCasAdapter.evaluate("=Z9+5", resolve), { value: 5 });
  });

  it("a bare number literal formula", () => {
    expectMatchObject(excelCasAdapter.evaluate("=42", resolve), { value: 42 });
  });

  it("a bare string literal formula", () => {
    expectMatchObject(excelCasAdapter.evaluate('="hi"', resolve), {
      kind: "text",
      value: "hi",
    });
  });

  it("TRUE/FALSE keywords", () => {
    expectMatchObject(excelCasAdapter.evaluate("=TRUE", resolve), { value: true });
    expectMatchObject(excelCasAdapter.evaluate("=FALSE", resolve), { value: false });
  });

  it("non-numeric text where a number is needed → #VALUE!", () => {
    const r = mapResolver({ A1: text("abc") });
    expectMatchObject(excelCasAdapter.evaluate("=A1+1", r), { code: "#VALUE!" });
  });

  it("an unparseable formula → #NAME?", () => {
    expectMatchObject(excelCasAdapter.evaluate("=((", resolve), { code: "#NAME?" });
  });
});

describe("excelCasAdapter.evaluate — more coverage", () => {
  const cells = { A1: num(2), A2: num(4), A3: num(6), B1: num(10) };
  const resolve = mapResolver(cells);
  const ev = (f: string) => excelCasAdapter.evaluate(f, resolve);

  it("PRODUCT multiplies a range", () => {
    expectMatchObject(ev("=PRODUCT(A1:A3)"), { value: 48 }); // 2*4*6
  });

  it("MIN/MAX of an all-empty range return 0", () => {
    const r = mapResolver({});
    expectMatchObject(excelCasAdapter.evaluate("=MIN(Z1:Z3)", r), { value: 0 });
    expectMatchObject(excelCasAdapter.evaluate("=MAX(Z1:Z3)", r), { value: 0 });
    expectMatchObject(excelCasAdapter.evaluate("=COUNT(Z1:Z3)", r), { value: 0 });
  });

  it("percent inside a larger expression", () => {
    expectMatchObject(ev("=A1+10%"), { value: 2.1 }); // 2 + 0.1
  });

  it("float-heavy arithmetic forces the float evaluator", () => {
    expectMatchObject(ev("=1.5*2.5+0.5"), { value: 4.25 });
    expectMatchObject(ev("=2.0^0.5"), { value: Math.SQRT2 });
  });

  it("unary plus is a no-op", () => {
    expectMatchObject(ev("=+A1"), { value: 2 });
  });

  it("textual comparison when operands aren't both numbers", () => {
    const r = mapResolver({ A1: text("apple"), A2: text("banana") });
    expectMatchObject(excelCasAdapter.evaluate("=A1<A2", r), { value: true });
    expectMatchObject(excelCasAdapter.evaluate("=A1>=A2", r), { value: false });
    expectMatchObject(excelCasAdapter.evaluate("=A1<>A2", r), { value: true });
  });

  it("concatenation propagates an error operand", () => {
    expectMatchObject(ev('=(1/0)&"x"'), { code: "#DIV/0!" });
  });

  it("comparison propagates an error operand", () => {
    expectMatchObject(ev("=(1/0)>1"), { code: "#DIV/0!" });
  });

  it("an error inside a SUM range propagates", () => {
    const r = mapResolver({ A1: num(1), A2: { kind: "error", code: "#NA" } });
    expectMatchObject(excelCasAdapter.evaluate("=SUM(A1:A2)", r), { code: "#NA" });
  });

  it("a single-cell reference used as a scalar resolves the cell", () => {
    expectMatchObject(ev("=A1"), { value: 2 });
  });

  it("a multi-cell range used as a scalar is #VALUE!", () => {
    expectMatchObject(ev("=A1:A3"), { code: "#VALUE!" });
  });

  it("error operand short-circuits arithmetic", () => {
    expectMatchObject(ev("=(1/0)+A1"), { code: "#DIV/0!" });
  });

  it("nested function in arithmetic", () => {
    expectMatchObject(ev("=SUM(A1:A2)+MAX(A1:A3)"), { value: 12 }); // 6 + 6
  });
});

describe("end-to-end through the Workbook (default adapter)", () => {
  it("sums a column and updates on edit", () => {
    const wb = createSpreadsheet();
    wb.setCell("A1", "1");
    wb.setCell("A2", "2");
    wb.setCell("A3", "3");
    wb.setCell("A4", "4");
    wb.setCell("A5", "5");
    wb.setCell("A6", "=SUM(A1:A5)");
    expectMatchObject(wb.getValue("A6"), { value: 15 });

    wb.setCell("A1", "11"); // change an input
    expectMatchObject(wb.getValue("A6"), { value: 25 });
  });

  it("chains formulas and recalcs the whole chain", () => {
    const wb = createSpreadsheet();
    wb.setCell("A1", "10");
    wb.setCell("B1", "=A1*2"); // 20
    wb.setCell("C1", "=B1+5"); // 25
    expectMatchObject(wb.getValue("C1"), { value: 25 });
    wb.setCell("A1", "100");
    expectMatchObject(wb.getValue("B1"), { value: 200 });
    expectMatchObject(wb.getValue("C1"), { value: 205 });
  });

  it("detects a circular reference end-to-end", () => {
    const wb = createSpreadsheet();
    wb.setCell("A1", "=B1");
    wb.setCell("B1", "=A1");
    expectMatchObject(wb.getValue("A1"), { code: "#CIRC!" });
    expectMatchObject(wb.getValue("B1"), { code: "#CIRC!" });
  });

  it("can be constructed explicitly with the exported adapter", () => {
    const wb = new Workbook({ adapter: excelCasAdapter });
    wb.setCell("A1", "=2+3");
    expectMatchObject(wb.getValue("A1"), { value: 5 });
  });
});
