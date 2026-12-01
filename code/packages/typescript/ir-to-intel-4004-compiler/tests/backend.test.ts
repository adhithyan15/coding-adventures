import { IrOp, IrProgram, imm, lbl, reg } from "@coding-adventures/compiler-ir";
import { describe, expect, it } from "vitest";

import { IrToIntel4004Compiler } from "../src/index.js";

describe("ir-to-intel-4004-compiler", () => {
  it("emits assembly for a small program", () => {
    const program = new IrProgram("_start");
    program.addInstruction({ opcode: IrOp.LABEL, operands: [lbl("_start")], id: -1 });
    program.addInstruction({ opcode: IrOp.LOAD_IMM, operands: [reg(1), imm(5)], id: 1 });
    program.addInstruction({ opcode: IrOp.HALT, operands: [], id: 2 });

    const assembly = new IrToIntel4004Compiler().compile(program);
    expect(assembly).toContain("ORG 0x000");
    expect(assembly).toContain("_start:");
    expect(assembly).toContain("LDM 5");
    expect(assembly).toContain("HLT");
  });

  it("fails validation before codegen", () => {
    const program = new IrProgram("_start");
    program.addInstruction({ opcode: IrOp.LOAD_WORD, operands: [reg(1), reg(2), reg(3)], id: 1 });
    expect(() => new IrToIntel4004Compiler().compile(program)).toThrow(/no_word_ops/);
  });

  function lowered(opcode: IrOp): string[] {
    const program = new IrProgram("_start");
    program.addInstruction({ opcode, operands: [reg(4), reg(2), reg(3)], id: 1 });
    return new IrToIntel4004Compiler()
      .compile(program)
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
  }

  it("clears carry before ADD and SUB (stale carry corrupts the result)", () => {
    expect(lowered(IrOp.ADD).slice(1, 4)).toEqual(["CLC", "LD R2", "ADD R3"]);
    expect(lowered(IrOp.SUB).slice(1, 4)).toEqual(["CLC", "LD R2", "SUB R3"]);
  });

  it("lowers CMP_LT to a 0/1 value, never TCS (which yields 9 or 10)", () => {
    const lines = lowered(IrOp.CMP_LT);
    expect(lines).not.toContain("TCS");
    expect(lines).toContain("CMC");
    expect(lines).toContain("TCC");
  });

  it("lowers CMP_EQ to 1-when-equal using the IAC carry", () => {
    expect(lowered(IrOp.CMP_EQ).slice(-4)).toEqual(["CMA", "IAC", "TCC", "XCH R4"]);
  });

  it("never emits the non-existent AND mnemonic", () => {
    const lines = lowered(IrOp.AND);
    expect(lines.some((line) => /^AND\b/.test(line))).toBe(false);
    expect(lines).toContain("RAL");
    expect(lines).toContain("RAR");
    expect(lines[lines.length - 1]).toBe("XCH R4");
  });
});
