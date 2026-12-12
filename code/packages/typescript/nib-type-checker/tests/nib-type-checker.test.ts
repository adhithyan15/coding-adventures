import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import { parseNib } from "@coding-adventures/nib-parser";

import { checkNib, NibType } from "../src/index.js";

function findAnnotatedTypes(node: unknown, result: string[] = []): string[] {
  if (!node || typeof node !== "object") {
    return result;
  }

  const candidate = node as { _nibType?: NibType; children?: unknown[] };
  if (candidate._nibType) {
    result.push(candidate._nibType);
  }

  for (const child of candidate.children ?? []) {
    findAnnotatedTypes(child, result);
  }

  return result;
}

describe("nib-type-checker", () => {
  it("accepts a small well-typed Nib program", () => {
    const ast = parseNib("fn add(a: u4, b: u4) -> u4 { return a +% b; }");
    const result = checkNib(ast);

    expect(result.ok).toBe(true);
    expect(findAnnotatedTypes(result.typedAst)).toContain("u4");
  });

  it("infers types through additive expressions now that shift_expr sits between add_expr and mul_expr", () => {
    // Regression for #11257, which inserted a new `shift_expr` precedence
    // level into the grammar (add_expr → shift_expr → mul_expr → ...) to
    // support `<<`/`>>`. Before `shift_expr` was recognised as an expression
    // rule, an enclosing add_expr filtered its shift_expr operand out and
    // inferred no type, so *any* additive expression — even `a + b` —
    // annotated nothing.
    const ast = parseNib("fn add(a: u4, b: u4) -> u4 { return a + b; }");
    const result = checkNib(ast);

    expect(result.ok).toBe(true);
    expect(findAnnotatedTypes(result.typedAst)).toContain("u4");
  });

  it("infers types through multiplicative (mul_expr) operators", () => {
    // Regression for the precedence cascade add_expr → mul_expr → bitwise_expr:
    // before `mul_expr` was recognised as an expression rule, an enclosing
    // add_expr filtered its mul_expr operands out and inferred no type, so a
    // body like `a * b` annotated nothing.
    const ast = parseNib("fn mul(a: u4, b: u4) -> u4 { return a * b; }");
    const result = checkNib(ast);

    expect(result.ok).toBe(true);
    expect(findAnnotatedTypes(result.typedAst)).toContain("u4");
  });

  it("rejects mismatched operands of a multiplicative operator", () => {
    const ast = parseNib("fn main() { let x: u4 = 1; let y: bool = true; let z: u4 = x * y; }");
    const result = checkNib(ast);

    expect(result.ok).toBe(false);
    expect(result.errors.some((error) => error.message.includes("same type"))).toBe(true);
  });

  it("rejects mismatched let bindings", () => {
    const ast = parseNib("fn main() { let flag: bool = 1; }");
    const result = checkNib(ast);

    expect(result.ok).toBe(false);
    expect(result.errors[0]?.message).toContain("bool");
  });

  it("rejects non-bool if conditions", () => {
    const ast = parseNib("fn main() { if 1 { } }");
    const result = checkNib(ast);

    expect(result.ok).toBe(false);
    expect(result.errors.some((error) => error.message.includes("condition"))).toBe(true);
  });

  it("rejects bad function call argument types", () => {
    const ast = parseNib("fn f(x: u4) { } fn main() { f(true); }");
    const result = checkNib(ast);

    expect(result.ok).toBe(false);
    expect(result.errors.some((error) => error.message.includes("Argument 1"))).toBe(true);
  });

  it("checks const/static declarations, for loops, assignments, returns, and compound operators", () => {
    const ast = parseNib(`
      const LIMIT: u4 = 5;
      static counter: u4 = 0;
      fn helper(a: u4, b: u4) -> u4 {
        let sum: u4 = a & b;
        let cmp: bool = (a == b) || (a < b) && !(a == 0);
        if cmp {
          sum = sum +% 1;
        } else {
          sum = ~sum;
        }
        for i: u4 in 0..LIMIT {
          sum = sum +% i;
        }
        return sum;
      }
      fn main() {
        let out: u4 = helper(1, 2);
      }
    `);
    const result = checkNib(ast);
    expect(result.ok).toBe(true);
  });

  it("reports errors across assignments, returns, for bounds, operators, and calls", () => {
    const badAssign = checkNib(parseNib("fn main() { missing = 1; let x: u4 = 1; let y: bool = true; x = y; }"));
    expect(badAssign.ok).toBe(false);
    expect(badAssign.errors.some((e) => e.message.includes("not defined"))).toBe(true);
    expect(badAssign.errors.some((e) => e.message.includes("Cannot assign"))).toBe(true);

    const badReturn = checkNib(parseNib("fn f() -> u4 { return true; }"));
    expect(badReturn.ok).toBe(false);
    expect(badReturn.errors.some((e) => e.message.includes("Return type mismatch"))).toBe(true);

    const badFor = checkNib(parseNib("fn main() { for i: u4 in true..false { } }"));
    expect(badFor.ok).toBe(false);
    expect(badFor.errors.some((e) => e.message.includes("For-loop bounds"))).toBe(true);

    const badOps = checkNib(parseNib(`
      fn main() {
        let a: u4 = 1;
        let b: bool = true;
        let c: bool = a && b;
        let d: bool = a == b;
        let e: u4 = a & b;
        let f: bool = !a;
      }
    `));
    expect(badOps.ok).toBe(false);
    expect(badOps.errors.some((e) => e.message.includes("Logical operators"))).toBe(true);
    expect(badOps.errors.some((e) => e.message.includes("Comparison operands"))).toBe(true);
    expect(badOps.errors.some((e) => e.message.includes("Bitwise operands"))).toBe(true);
    expect(badOps.errors.some((e) => e.message.includes("Logical NOT"))).toBe(true);

    const badBcd = checkNib(parseNib("fn f(a: bcd, b: bcd) -> bcd { return a + b; }"));
    expect(badBcd.ok).toBe(false);
    expect(badBcd.errors.some((e) => e.message.includes("BCD operands"))).toBe(true);

    const badCalls = checkNib(parseNib(`
      fn g(x: u4) -> u4 { return x; }
      fn main() {
        unknownFn(1);
        g(1, 2);
        let x: u4 = g;
        let y: u4 = undef;
      }
    `));
    expect(badCalls.ok).toBe(false);
    expect(badCalls.errors.some((e) => e.message.includes("is not defined"))).toBe(true);
    expect(badCalls.errors.some((e) => e.message.includes("argument(s)"))).toBe(true);
    expect(badCalls.errors.some((e) => e.message.includes("is a function"))).toBe(true);
  });
});
