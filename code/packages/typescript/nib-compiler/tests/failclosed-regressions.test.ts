/**
 * End-to-end regressions: expression temporaries and fail-closed code generation.
 *
 * Two classes of silent miscompilation remained after the carry / compare / AND
 * fixes (see codegen-regressions.test.ts):
 *
 *  1. Scratch-register reuse.  Every literal and operator result lands in v1,
 *     so `2 +% 3` loaded both literals into v1 and computed 3 + 3 = 6.  The
 *     same clobbering hit `(a +% 1) +% 2` and `~(a +% 1)`.  Parenthesised
 *     sub-expressions were also dropped entirely (the `(` token was compiled
 *     as a leaf).
 *  2. Fail-open back end.  `!=`, `>` and AND_IMM with an unhandled mask became
 *     assembly *comments*; `<=` / `>=` were lowered to the strict comparison.
 *
 * Every expected value is derived by hand from the source semantics, never
 * read back from the simulator.  v0 is zero, v1 is scratch, and each `let`
 * takes the next register (first variable R2).
 */
import { IrOp, IrProgram, imm, reg } from "@coding-adventures/compiler-ir";
import { assemble } from "@coding-adventures/intel-4004-assembler";
import { IrToIntel4004Compiler } from "@coding-adventures/ir-to-intel-4004-compiler";
import { Intel4004Simulator } from "@coding-adventures/intel4004-simulator";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import { compileSource, decodeHex } from "../src/index.js";

function runBinary(binary: Uint8Array): number[] {
  const simulator = new Intel4004Simulator();
  simulator.run(binary, 5000);
  expect(simulator.halted, "program did not halt").toBe(true);
  return Array.from(simulator.registers);
}

function run(source: string): number[] {
  return runBinary(decodeHex(compileSource(source).hexText).binary);
}

describe("two scratch-resident operands", () => {
  const cases: Array<[string, number]> = [
    ["2 +% 3", 5],
    ["7 +% 8", 15],
    ["9 +% 9", 2],
    ["1 +% 2 +% 3", 6],
    ["(1 +% 2) +% (3 +% 4)", 10],
    ["5 - 2", 3],
    ["9 - 4 - 2", 3],
    ["(6 +% 5) - (1 +% 1)", 9],
  ];
  for (const [expr, expected] of cases) {
    it(`${expr} == ${expected}`, () => {
      expect(run(`fn main() { let r: u4 = ${expr}; }`)[2]).toBe(expected);
    });
  }

  it("nested expressions mixing variables and literals", () => {
    const regs = run(`
fn main() {
    let a: u4 = 4;
    let r: u4 = (a +% 1) +% 2;
    let s: u4 = (a +% 1) +% (a +% 2);
}`);
    expect(regs[3]).toBe(7);
    expect(regs[4]).toBe(11);
  });

  it("~ of a scratch result does not load its mask over the operand", () => {
    expect(run("fn main() { let a: u4 = 4; let r: u4 = ~(a +% 1); }")[3]).toBe(10);
  });

  it("literal comparisons and logic", () => {
    const regs = run(`
fn main() {
    let a: bool = 1 < 2;
    let b: bool = 2 < 1;
    let c: bool = (1 < 2) && (3 > 2);
    let d: bool = (2 < 1) || (3 > 2);
}`);
    expect(regs.slice(2, 6)).toEqual([1, 0, 1, 1]);
  });
});

const oracle: Record<string, (x: number, y: number) => boolean> = {
  "!=": (x, y) => x !== y,
  ">": (x, y) => x > y,
  "<=": (x, y) => x <= y,
  ">=": (x, y) => x >= y,
};

function cmpProgram(x: number, y: number, op: string): string {
  return `
fn main() {
    let x: u4 = ${x};
    let y: u4 = ${y};
    let r: u4 = 0;
    if x ${op} y {
        r = 1;
    } else {
        r = 2;
    }
}`;
}

describe("!=, >, <=, >= over all 256 u4 pairs", () => {
  for (const op of Object.keys(oracle)) {
    it(`x ${op} y`, () => {
      for (let x = 0; x < 16; x += 1) {
        for (let y = 0; y < 16; y += 1) {
          const regs = run(cmpProgram(x, y, op));
          expect(regs[4], `${x} ${op} ${y}`).toBe(oracle[op](x, y) ? 1 : 2);
        }
      }
    });
  }
});

describe("AND_IMM with an arbitrary mask", () => {
  function andImm(value: number, mask: number): number {
    const program = new IrProgram("_start");
    program.addInstruction({ opcode: IrOp.LOAD_IMM, operands: [reg(2), imm(value)], id: 1 });
    program.addInstruction({ opcode: IrOp.AND_IMM, operands: [reg(3), reg(2), imm(mask)], id: 2 });
    program.addInstruction({ opcode: IrOp.HALT, operands: [], id: 3 });
    const binary = assemble(new IrToIntel4004Compiler().compile(program));
    return runBinary(binary)[3];
  }
  for (const mask of [0, 1, 6, 9, 15, 0x1b, 255]) {
    it(`mask ${mask}`, () => {
      for (let value = 0; value < 16; value += 1) {
        expect(andImm(value, mask), `${value} & ${mask}`).toBe(value & mask & 0xf);
      }
    });
  }
});

describe("unsupported constructs are compile-time errors", () => {
  it("saturating add is rejected", () => {
    expect(() => compileSource("fn main() { let a: u4 = 15; let r: u4 = a +? 1; }")).toThrow(/saturating/);
  });
});
