import { IrOp, IrProgram, imm, lbl, reg, type IrOperand } from "@coding-adventures/compiler-ir";

type IrOperandList = IrOperand[];
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import { IrValidationError } from "@coding-adventures/intel-4004-ir-validator";
import { CodeGenerator, IrToIntel4004Compiler } from "../src/index.js";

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

  it("lowers CMP_NE as CMP_EQ with the carry negated", () => {
    expect(lowered(IrOp.CMP_NE).slice(1)).toEqual([
      "CLC", "LD R2", "SUB R3", "CMA", "IAC", "CMC", "TCC", "XCH R4",
    ]);
  });

  it("lowers CMP_GT as CMP_LT with swapped operands", () => {
    expect(lowered(IrOp.CMP_GT).slice(1)).toEqual(["CLC", "LD R3", "SUB R2", "CMC", "TCC", "XCH R4"]);
  });
});

/*
 * Fail closed: a backend must never turn semantics into a comment.  Every IR
 * op is either lowered to at least one real instruction or throws.
 */
describe("fail-closed lowering", () => {
  const r = (n: number) => reg(n);
  const lowerable = new Map<IrOp, IrOperandList>([
    [IrOp.LOAD_IMM, [r(2), imm(5)]],
    [IrOp.LOAD_ADDR, [r(2), lbl("tbl")]],
    [IrOp.LOAD_BYTE, [r(2), r(3), r(4)]],
    [IrOp.STORE_BYTE, [r(2), r(3), r(4)]],
    [IrOp.ADD, [r(4), r(2), r(3)]],
    [IrOp.ADD_IMM, [r(2), r(2), imm(1)]],
    [IrOp.SUB, [r(4), r(2), r(3)]],
    [IrOp.AND, [r(4), r(2), r(3)]],
    [IrOp.AND_IMM, [r(2), r(2), imm(6)]],
    [IrOp.CMP_EQ, [r(4), r(2), r(3)]],
    [IrOp.CMP_NE, [r(4), r(2), r(3)]],
    [IrOp.CMP_LT, [r(4), r(2), r(3)]],
    [IrOp.CMP_GT, [r(4), r(2), r(3)]],
    [IrOp.JUMP, [lbl("l")]],
    [IrOp.BRANCH_Z, [r(2), lbl("l")]],
    [IrOp.BRANCH_NZ, [r(2), lbl("l")]],
    [IrOp.CALL, [lbl("f")]],
    [IrOp.RET, []],
    [IrOp.HALT, []],
  ]);
  const structural = new Set([IrOp.LABEL, IrOp.NOP, IrOp.COMMENT]);
  const allOps = Object.values(IrOp).filter((v): v is IrOp => typeof v === "number");

  function generate(opcode: IrOp, operands: IrOperandList): string[] {
    const program = new IrProgram("_start");
    program.addInstruction({ opcode, operands, id: 1 });
    return new CodeGenerator().generate(program).split("\n").map((line) => line.trim());
  }

  const isInstruction = (line: string) =>
    line.length > 0 && !line.startsWith(";") && !line.startsWith("ORG") && !line.endsWith(":");

  for (const op of allOps) {
    if (lowerable.has(op)) {
      it(`${IrOp[op]} lowers to real instructions`, () => {
        expect(generate(op, lowerable.get(op)!).some(isInstruction)).toBe(true);
      });
      it(`${IrOp[op]} with malformed operands throws`, () => {
        if (lowerable.get(op)!.length > 0) {
          expect(() => generate(op, [])).toThrow();
        }
      });
    } else if (!structural.has(op)) {
      it(`${IrOp[op]} has no lowering and throws`, () => {
        expect(() => generate(op, [r(2), r(3), r(4)])).toThrow(IrValidationError);
        try {
          generate(op, [r(2), r(3), r(4)]);
        } catch (error) {
          expect((error as IrValidationError).rule).toBe("unsupported_op");
        }
      });
    }
  }

  it("SYSCALL is an error, not a comment", () => {
    expect(() => generate(IrOp.SYSCALL, [imm(1)])).toThrow(/syscall/i);
  });

  it("AND_IMM with a real mask runs the bit-serial AND", () => {
    const lines = generate(IrOp.AND_IMM, [r(2), r(2), imm(0x1b)]);
    expect(lines).toContain("LDM 11");
    expect(lines).toContain("RAL");
  });

  it("AND_IMM 15 copies when dst differs and is empty when it does not", () => {
    expect(generate(IrOp.AND_IMM, [r(3), r(2), imm(15)]).slice(-3, -1)).toEqual(["LD R2", "XCH R3"]);
    expect(generate(IrOp.AND_IMM, [r(2), r(2), imm(255)]).some(isInstruction)).toBe(false);
  });

  it("codegen.ts has no comment-only fallback paths left", async () => {
    const { readFileSync } = await import("node:fs");
    const source = readFileSync(new URL("../src/codegen.ts", import.meta.url), "utf8");
    const hits = source.match(/return \[`\$\{INDENT\}; [^`]*`\]/g) ?? [];
    // Allowed: the COMMENT op, the provably-empty AND_IMM no-op.
    expect(hits.filter((h) => !h.includes("no-op") && !h.includes("operands[0].name"))).toEqual([]);
  });
});
