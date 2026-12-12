/**
 * End-to-end regression tests for four Nib -> Intel 4004 code generation bugs.
 *
 * Two simulators agreeing with each other proves nothing about the compiler,
 * so every expected value below is derived by hand from the *source*
 * semantics of the Nib program (3 == 3 is true, so the then-arm runs), never
 * read back from the simulator.
 *
 * The four bugs, all in `ir-to-intel-4004-compiler`:
 *
 *  1. ADD ran without clearing carry.  The 4004 computes ACC + Rn + carry, so
 *     a carry left by an earlier overflow leaked into the next addition.  SUB
 *     computes ACC + ~Rn + (1 - carry), so it needs carry clear as well.
 *  2. `for` loops never ended: `i < n` used TCS, which yields 9 or 10, never 0.
 *  3. `==` was inverted: 0 when the operands were equal.
 *  4. `&` emitted an `AND` mnemonic the 4004 does not have.
 *
 * Results are read back from registers: v0 is the constant zero, v1 is scratch,
 * and each `let` takes the next register, so the first variable is R2.
 *
 * Operands are named variables on purpose: two *literals* in one expression
 * (`2 +% 3`) hit a separate front-end issue (both land in the same scratch
 * register) that is out of scope here.
 */
import { Intel4004Simulator } from "@coding-adventures/intel4004-simulator";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import { compileSource, decodeHex } from "../src/index.js";

function run(source: string): number[] {
  const { binary } = decodeHex(compileSource(source).hexText);
  const simulator = new Intel4004Simulator();
  simulator.run(binary, 5000);
  expect(simulator.halted, "program did not halt (infinite loop?)").toBe(true);
  return Array.from(simulator.registers);
}

describe("bug 1: stale carry", () => {
  it("wrapping add ignores the carry left by an earlier overflow", () => {
    const regs = run(`
fn main() {
    let x: u4 = 15;
    let y: u4 = 1;
    let a: u4 = x +% y;
    let p: u4 = 2;
    let q: u4 = 3;
    let b: u4 = p +% q;
}`);
    expect(regs[4]).toBe(0); // 15 + 1 wraps to 0
    expect(regs[7]).toBe(5); // not 6
  });

  it("subtraction is a - b regardless of earlier carry", () => {
    const regs = run(`
fn main() {
    let p: u4 = 5;
    let q: u4 = 3;
    let a: u4 = p - q;
    let x: u4 = 15;
    let y: u4 = 1;
    let b: u4 = x +% y;
    let r: u4 = p - q;
}`);
    expect(regs[4]).toBe(2);
    expect(regs[8]).toBe(2);
  });
});

describe("bug 2: for loops terminate", () => {
  it("runs the body exactly n times", () => {
    const regs = run(`
fn main() {
    let n: u4 = 0;
    for i: u4 in 0..5 {
        n = n +% 1;
    }
}`);
    expect(regs[2]).toBe(5);
  });

  it("never runs the body for an empty range", () => {
    const regs = run(`
fn main() {
    let n: u4 = 0;
    for i: u4 in 3..3 {
        n = n +% 1;
    }
}`);
    expect(regs[2]).toBe(0);
  });
});

describe("bug 3: == polarity", () => {
  const cases: Array<[number, number, number]> = [
    [3, 3, 1],
    [3, 4, 2],
    [0, 0, 1],
    [0, 15, 2],
    [15, 15, 1],
    [7, 0, 2],
  ];
  for (const [x, y, expected] of cases) {
    it(`${x} == ${y} takes the ${expected === 1 ? "then" : "else"} arm`, () => {
      const regs = run(`
fn main() {
    let x: u4 = ${x};
    let y: u4 = ${y};
    let r: u4 = 0;
    if x == y {
        r = 1;
    } else {
        r = 2;
    }
}`);
      expect(regs[4]).toBe(expected);
    });
  }
});

describe("bug 4: & assembles and computes bitwise AND", () => {
  it("matches the host & for every u4 pair", () => {
    for (let x = 0; x < 16; x += 1) {
      for (let y = 0; y < 16; y += 1) {
        const regs = run(`
fn main() {
    let x: u4 = ${x};
    let y: u4 = ${y};
    let r: u4 = x & y;
}`);
        expect(regs[4], `${x} & ${y}`).toBe(x & y);
      }
    }
  });
});
